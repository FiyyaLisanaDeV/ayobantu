//! Pure-Rust parser & anti-spoofing matcher for Indonesian QRIS Merchant notifications.
//!
//! Ported server-side from `FiyyaLisanaDeV/GO-PoS/apps/web/src/services/qris/qrisNotificationMatcher.ts`
//! (`experimental`). Used by `POST /api/v1/webhooks/qris` (`merchant_relay` format) to:
//! - Whitelist only 7 official Indonesian QRIS merchant Android packages.
//! - Reject non-payment notifications (promos, payouts/withdrawals, refunds, failures, OTPs).
//! - Require explicit positive payment-received keywords.
//! - Extract integer Rupiah (`Rupiah(i64)`) strictly within Bank Indonesia QRIS limits (`1..=10_000_000`).

use ayobantu_domain::Rupiah;
use serde::{Deserialize, Serialize};

use crate::emvco::{QRIS_MAX_AMOUNT_IDR, QRIS_MIN_AMOUNT_IDR};

/// Metadata aplikasi merchant QRIS resmi Indonesia yang masuk whitelist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct MerchantQrisAppInfo {
    pub package_name: &'static str,
    pub label: &'static str,
    pub default_enabled: bool,
}

/// Whitelist 7 aplikasi merchant QRIS resmi Indonesia (anti-spoofing).
pub const MERCHANT_QRIS_APPS: &[MerchantQrisAppInfo] = &[
    MerchantQrisAppInfo {
        package_name: "com.gojek.gopaymerchant",
        label: "GoPay Merchant (QRIS)",
        default_enabled: true,
    },
    MerchantQrisAppInfo {
        package_name: "com.gojek.resto",
        label: "GoFood Merchant (ex-GoBiz)",
        default_enabled: true,
    },
    MerchantQrisAppInfo {
        package_name: "com.shopeepay.merchant.id",
        label: "Shopee Partner / Merchant",
        default_enabled: true,
    },
    MerchantQrisAppInfo {
        package_name: "id.bmri.livinmerchant",
        label: "Livin' Merchant (Mandiri)",
        default_enabled: true,
    },
    MerchantQrisAppInfo {
        package_name: "id.co.bri.merchant",
        label: "BRImerchant",
        default_enabled: true,
    },
    MerchantQrisAppInfo {
        package_name: "id.dana",
        label: "DANA / DANA Bisnis",
        default_enabled: true,
    },
    MerchantQrisAppInfo {
        package_name: "com.bca.merchant",
        label: "Merchant BCA",
        default_enabled: true,
    },
];

/// Kata kunci negatif yang wajib ditolak (bukan pembayaran masuk).
pub const NEGATIVE_KEYWORDS: &[&str] = &[
    "gagal",
    "failed",
    "batal",
    "dibatalkan",
    "cancelled",
    "canceled",
    "expired",
    "kadaluarsa",
    "kedaluwarsa",
    "promo",
    "cashback",
    "voucher",
    "diskon promo",
    "pencairan",
    "penarikan",
    "tarik dana",
    "tarik saldo",
    "withdraw",
    "payout",
    "settlement dicairkan",
    "refund",
    "pengembalian dana",
    "otp",
    "kode verifikasi",
    "pinjaman",
];

/// Kata kunci positif yang menandakan konfirmasi pembayaran QRIS masuk.
pub const POSITIVE_KEYWORDS: &[&str] = &[
    "diterima",
    "terima pembayaran",
    "menerima pembayaran",
    "menerima rp",
    "masuk",
    "pembayaran berhasil",
    "transaksi berhasil",
    "berhasil diterima",
    "pembayaran qris",
    "pembayaran sebesar",
    "received",
    "payment received",
    "paid",
    "sukses",
];

/// Payload mentah notifikasi Android yang dikirim oleh APK internal `ayobantu-relay`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawMerchantNotification {
    pub id: String,
    pub package_name: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub big_text: Option<String>,
    #[serde(default)]
    pub sub_text: Option<String>,
    /// Unix timestamp dalam milidetik (`StatusBarNotification.postTime`).
    #[serde(alias = "post_time")]
    pub post_time_ms: i64,
}

/// Hasil parsing & validasi anti-spoofing notifikasi merchant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedMerchantNotification {
    pub raw: RawMerchantNotification,
    pub app_label: String,
    pub combined_text: String,
    pub is_whitelisted: bool,
    pub is_payment_received: bool,
    pub reject_reason: Option<String>,
    pub amount: Option<Rupiah>,
}

/// Mengembalikan label manusiawi untuk package merchant QRIS, atau `package_name` bila tak dikenal.
pub fn get_merchant_app_label(package_name: &str) -> &str {
    MERCHANT_QRIS_APPS
        .iter()
        .find(|app| app.package_name == package_name)
        .map_or(package_name, |app| app.label)
}

/// Memeriksa apakah `package_name` termasuk dalam 7 aplikasi merchant QRIS resmi Indonesia.
pub fn is_official_merchant_package(package_name: &str) -> bool {
    MERCHANT_QRIS_APPS
        .iter()
        .any(|app| app.package_name == package_name)
}

/// Mengekstrak nominal Rupiah integer dari teks notifikasi Indonesia.
///
/// Mendukung: `Rp60.137`, `Rp 60.137`, `Rp. 60.137`, `Rp 60.137,00`, `Rp60,137.00`,
/// `IDR 1.250.000`, `Rp30137`. Mengembalikan `None` bila tidak ditemukan atau berada di luar
/// batas QRIS BI (`Rp1..=Rp10.000.000`).
pub fn extract_rupiah_amount_from_text(text: &str) -> Option<Rupiah> {
    if text.is_empty() {
        return None;
    }

    let bytes = text.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        // Pastikan prefix mata uang tidak menempel di tengah huruf alfabet (mis. "corp 100").
        let prev_is_alpha = i > 0 && bytes.get(i - 1).is_some_and(|b| b.is_ascii_alphabetic());

        if !prev_is_alpha && let Some(prefix_len) = match_currency_prefix(bytes, i) {
            let mut cursor = i + prefix_len;
            while let Some(&b) = bytes.get(cursor) {
                if b.is_ascii_whitespace() {
                    cursor += 1;
                } else {
                    break;
                }
            }

            if let Some(rest) = bytes.get(cursor..)
                && let Some(amount) = parse_rupiah_digits(rest)
                && (QRIS_MIN_AMOUNT_IDR..=QRIS_MAX_AMOUNT_IDR).contains(&amount)
            {
                return Some(Rupiah(amount));
            }
        }

        i += 1;
    }

    None
}

/// Mencocokkan prefix `rp`, `rp.`, atau `idr` secara case-insensitive.
fn match_currency_prefix(bytes: &[u8], start: usize) -> Option<usize> {
    let slice = bytes.get(start..)?;
    if slice.len() >= 2
        && slice.first().is_some_and(|b| b.eq_ignore_ascii_case(&b'r'))
        && slice.get(1).is_some_and(|b| b.eq_ignore_ascii_case(&b'p'))
    {
        if slice.get(2) == Some(&b'.') {
            return Some(3);
        }
        return Some(2);
    }
    if slice.len() >= 3
        && slice.first().is_some_and(|b| b.eq_ignore_ascii_case(&b'i'))
        && slice.get(1).is_some_and(|b| b.eq_ignore_ascii_case(&b'd'))
        && slice.get(2).is_some_and(|b| b.eq_ignore_ascii_case(&b'r'))
    {
        return Some(3);
    }
    None
}

/// Mem-parse angka setelah prefix `Rp`/`IDR`:
/// - Prioritas 1: ribuan berpemisah (`[0-9]{1,3}(?:[.,][0-9]{3})+`) + opsional desimal 2 digit (`[.,][0-9]{2}`).
/// - Prioritas 2: digit polos (`[0-9]{1,8}`) + opsional desimal 2 digit (`[.,][0-9]{2}`).
///
/// Menolak jika masih ada digit langsung di belakangnya atau ekor pemisah angka tidak valid.
fn parse_rupiah_digits(bytes: &[u8]) -> Option<i64> {
    if let Some(val) = parse_grouped_thousands(bytes) {
        return Some(val);
    }
    parse_plain_digits(bytes)
}

fn parse_grouped_thousands(bytes: &[u8]) -> Option<i64> {
    let mut lead_len = 0usize;
    while lead_len < 3 && bytes.get(lead_len).is_some_and(u8::is_ascii_digit) {
        lead_len += 1;
    }
    if lead_len == 0 {
        return None;
    }

    // Jika digit ke-4 langsung adalah angka, bukan grup ribuan 1..3 digit.
    if bytes.get(lead_len).is_some_and(u8::is_ascii_digit) {
        return None;
    }

    let mut digits = String::with_capacity(12);
    for &b in bytes.get(..lead_len)? {
        digits.push(char::from(b));
    }

    let mut pos = lead_len;
    let mut groups = 0usize;
    while let Some(&sep) = bytes.get(pos) {
        if sep != b'.' && sep != b',' {
            break;
        }
        let g = bytes.get(pos + 1..pos + 4);
        let Some(group_bytes) = g else {
            break;
        };
        if !group_bytes.iter().all(u8::is_ascii_digit) {
            break;
        }
        // Jangan konsumsi sebagai grup ribuan jika diikuti digit ke-4 langsung (mis. `.1234`).
        if bytes.get(pos + 4).is_some_and(u8::is_ascii_digit) {
            return None;
        }
        for &b in group_bytes {
            digits.push(char::from(b));
        }
        pos += 4;
        groups += 1;
    }

    if groups == 0 {
        return None;
    }

    pos = consume_optional_two_digit_decimal(bytes, pos)?;
    validate_number_boundary(bytes, pos)?;
    digits.parse::<i64>().ok()
}

fn parse_plain_digits(bytes: &[u8]) -> Option<i64> {
    let mut len = 0usize;
    while len < 8 && bytes.get(len).is_some_and(u8::is_ascii_digit) {
        len += 1;
    }
    if len == 0 {
        return None;
    }
    // Lebih dari 8 digit langsung -> di luar batas QRIS / bukan nominal valid.
    if bytes.get(len).is_some_and(u8::is_ascii_digit) {
        return None;
    }

    let mut digits = String::with_capacity(len);
    for &b in bytes.get(..len)? {
        digits.push(char::from(b));
    }

    let pos = consume_optional_two_digit_decimal(bytes, len)?;
    validate_number_boundary(bytes, pos)?;
    digits.parse::<i64>().ok()
}

/// Mengonsumsi akhiran desimal opsional `,00` atau `.00` (tepat 2 digit dan tidak diikuti digit ke-3).
fn consume_optional_two_digit_decimal(bytes: &[u8], pos: usize) -> Option<usize> {
    let Some(&sep) = bytes.get(pos) else {
        return Some(pos);
    };
    if sep != b'.' && sep != b',' {
        return Some(pos);
    }

    // Jika pemisah diikuti digit, hanya izinkan tepat 2 digit desimal (bukan 1 atau >=3 digit).
    if let Some(&first_after) = bytes.get(pos + 1)
        && first_after.is_ascii_digit()
    {
        let second_is_digit = bytes.get(pos + 2).is_some_and(u8::is_ascii_digit);
        let third_is_digit = bytes.get(pos + 3).is_some_and(u8::is_ascii_digit);
        if second_is_digit && !third_is_digit {
            return Some(pos + 3);
        }
        return None;
    }

    // Pemisah adalah tanda baca akhir kalimat (mis. "Rp50.000.").
    Some(pos)
}

fn validate_number_boundary(bytes: &[u8], pos: usize) -> Option<()> {
    if bytes.get(pos).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    Some(())
}

/// Mem-parse dan memvalidasi notifikasi merchant Android secara ketat (whitelist + filter kata + nominal).
pub fn parse_merchant_payment_notification(
    raw: RawMerchantNotification,
) -> ParsedMerchantNotification {
    let app_label = get_merchant_app_label(&raw.package_name).to_string();
    let is_whitelisted = is_official_merchant_package(&raw.package_name);

    let body = raw
        .big_text
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&raw.text);

    let mut unique_parts: Vec<&str> = Vec::with_capacity(3);
    for candidate in [
        raw.title.trim(),
        body.trim(),
        raw.sub_text.as_deref().map_or("", str::trim),
    ] {
        if !candidate.is_empty() && !unique_parts.contains(&candidate) {
            unique_parts.push(candidate);
        }
    }
    let combined_text = unique_parts.join(" — ");
    let lower = combined_text.to_lowercase();

    if !is_whitelisted {
        return ParsedMerchantNotification {
            raw,
            app_label,
            combined_text,
            is_whitelisted: false,
            is_payment_received: false,
            reject_reason: Some("Aplikasi tidak ada di whitelist merchant QRIS resmi".into()),
            amount: None,
        };
    }

    if let Some(hit_negative) = NEGATIVE_KEYWORDS.iter().find(|kw| lower.contains(**kw)) {
        return ParsedMerchantNotification {
            raw,
            app_label,
            amount: extract_rupiah_amount_from_text(&combined_text),
            combined_text,
            is_whitelisted: true,
            is_payment_received: false,
            reject_reason: Some(format!(
                "Diabaikan (kata kunci non-pembayaran: \"{hit_negative}\")"
            )),
        };
    }

    let Some(amount) = extract_rupiah_amount_from_text(&combined_text) else {
        return ParsedMerchantNotification {
            raw,
            app_label,
            combined_text,
            is_whitelisted: true,
            is_payment_received: false,
            reject_reason: Some("Nominal Rupiah tidak ditemukan pada notifikasi".into()),
            amount: None,
        };
    };

    let has_positive = POSITIVE_KEYWORDS.iter().any(|kw| lower.contains(*kw));
    if !has_positive {
        return ParsedMerchantNotification {
            raw,
            app_label,
            combined_text,
            is_whitelisted: true,
            is_payment_received: false,
            reject_reason: Some("Bukan notifikasi konfirmasi pembayaran masuk".into()),
            amount: Some(amount),
        };
    }

    ParsedMerchantNotification {
        raw,
        app_label,
        combined_text,
        is_whitelisted: true,
        is_payment_received: true,
        reject_reason: None,
        amount: Some(amount),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notif(pkg: &str, title: &str, text: &str) -> RawMerchantNotification {
        RawMerchantNotification {
            id: format!("notif:{pkg}:1"),
            package_name: pkg.into(),
            title: title.into(),
            text: text.into(),
            big_text: None,
            sub_text: None,
            post_time_ms: 1_767_300_000_000,
        }
    }

    #[test]
    fn whitelists_all_seven_official_indonesian_merchant_apps() {
        assert_eq!(MERCHANT_QRIS_APPS.len(), 7);
        for app in MERCHANT_QRIS_APPS {
            assert!(is_official_merchant_package(app.package_name));
            let parsed = parse_merchant_payment_notification(notif(
                app.package_name,
                "Pembayaran QRIS diterima",
                "Kamu menerima pembayaran sebesar Rp60.137 lewat QRIS.",
            ));
            assert!(
                parsed.is_whitelisted,
                "app {} must be whitelisted",
                app.label
            );
            assert!(
                parsed.is_payment_received,
                "app {} should match valid payment",
                app.label
            );
            assert_eq!(parsed.amount, Some(Rupiah(60_137)));
            assert_eq!(parsed.app_label, app.label);
        }
    }

    #[test]
    fn rejects_spoofed_or_non_whitelisted_apps() {
        for spoof_pkg in ["com.whatsapp", "com.android.mms", "com.fake.gopaymerchant"] {
            assert!(!is_official_merchant_package(spoof_pkg));
            let parsed = parse_merchant_payment_notification(notif(
                spoof_pkg,
                "Pembayaran QRIS diterima",
                "Kamu menerima pembayaran sebesar Rp60.137 lewat QRIS.",
            ));
            assert!(!parsed.is_whitelisted);
            assert!(!parsed.is_payment_received);
            assert_eq!(parsed.amount, None);
            assert!(parsed.reject_reason.is_some());
        }
    }

    #[test]
    fn rejects_negative_keywords_even_from_whitelisted_app() {
        let cases = [
            (
                "Promo Cashback!",
                "Dapatkan cashback Rp50.000 diterima hari ini",
            ),
            (
                "Pencairan Berhasil",
                "Pencairan saldo sebesar Rp500.000 masuk rekening",
            ),
            (
                "Refund Diproses",
                "Pengembalian dana sebesar Rp60.137 berhasil",
            ),
            ("Transaksi Gagal", "Pembayaran QRIS Rp30.123 gagal diproses"),
            ("Kode Verifikasi", "Kode OTP Rp0 masuk"),
        ];

        for (title, text) in cases {
            let parsed =
                parse_merchant_payment_notification(notif("com.gojek.gopaymerchant", title, text));
            assert!(parsed.is_whitelisted);
            assert!(
                !parsed.is_payment_received,
                "negative notification must be ignored: {title} / {text}"
            );
            assert!(parsed.reject_reason.is_some());
        }
    }

    #[test]
    fn requires_positive_keyword_for_payment_confirmation() {
        let parsed = parse_merchant_payment_notification(notif(
            "id.dana",
            "Ringkasan Harian",
            "Total saldo toko saat ini Rp1.250.000.",
        ));
        assert!(parsed.is_whitelisted);
        assert!(!parsed.is_payment_received);
        assert_eq!(parsed.amount, Some(Rupiah(1_250_000)));
    }

    #[test]
    fn extracts_various_indonesian_rupiah_formats() {
        assert_eq!(
            extract_rupiah_amount_from_text("Diterima Rp60.137 lewat QRIS."),
            Some(Rupiah(60_137))
        );
        assert_eq!(
            extract_rupiah_amount_from_text("Pembayaran sebesar Rp 60.137,00 berhasil"),
            Some(Rupiah(60_137))
        );
        assert_eq!(
            extract_rupiah_amount_from_text("Payment received Rp60,137.00"),
            Some(Rupiah(60_137))
        );
        assert_eq!(
            extract_rupiah_amount_from_text("Dana masuk IDR 1.250.000 sukses"),
            Some(Rupiah(1_250_000))
        );
        assert_eq!(
            extract_rupiah_amount_from_text("Terima Rp. 30137 dari QRIS"),
            Some(Rupiah(30_137))
        );
        assert_eq!(
            extract_rupiah_amount_from_text("Batas maksimum Rp10.000.000 diterima"),
            Some(Rupiah(10_000_000))
        );
        assert_eq!(
            extract_rupiah_amount_from_text("Melebihi batas Rp10.000.001 diterima"),
            None
        );
        assert_eq!(
            extract_rupiah_amount_from_text("Nominal nol Rp0 tidak valid"),
            None
        );
        assert_eq!(
            extract_rupiah_amount_from_text("Bukan nominal: corp 60.137"),
            None
        );
        assert_eq!(
            extract_rupiah_amount_from_text("Angka rusak Rp1.2345"),
            None
        );
    }
}
