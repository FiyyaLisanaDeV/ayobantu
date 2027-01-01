//! EMVCo QRIS Static-to-Dynamic converter & CRC-16/CCITT-FALSE validator.
//!
//! Ported from `FiyyaLisanaDeV/GO-PoS/crates/pos-core/src/qris.rs` (`experimental`) and extended
//! with [`UniqueCodeStrategy::Add`] as AyoBantu's default strategy (`payable_amount = base_amount + unique_code`,
//! `1..=999`), enforcing Bank Indonesia's single-transaction QRIS cap (`<= Rp10.000.000`) on `payable_amount`.

use serde::{Deserialize, Serialize};

use crate::error::PaymentError;

/// Batas minimum dan maksimum nominal transaksi QRIS sesuai regulasi Bank Indonesia.
pub const QRIS_MIN_AMOUNT_IDR: i64 = 1;
pub const QRIS_MAX_AMOUNT_IDR: i64 = 10_000_000;

/// Rentang default kode unik AyoBantu (`+Rp1..=Rp999`).
pub const DEFAULT_UNIQUE_CODE_MIN: i64 = 1;
pub const DEFAULT_UNIQUE_CODE_MAX: i64 = 999;

/// Batas minimum `base_amount` untuk mode `Subtract` agar nominal bayar tidak terlalu kecil.
pub const UNIQUE_SUBTRACT_MIN_BASE_AMOUNT: i64 = 1_000;

/// Contoh QRIS statis EMVCo standar (CRC valid) untuk pengujian & `MockQrisGateway`.
pub const SAMPLE_STATIC_QRIS: &str = "00020101021126440014ID.CO.QRIS.WWW0115ID10200240000000303UMI5204549953033605802ID5912TOKO DEMO QR6010JAKARTA UT61059999963045380";

/// Field Tag-Length-Value EMVCo (`[Tag: 2 digit][Len: 2 digit][Value: Len karakter]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TlvField {
    pub tag: String,
    pub value: String,
}

/// Hasil parsing & validasi payload QRIS EMVCo beserta metadata merchant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedQris {
    pub payload_format: String,
    pub point_of_initiation: String,
    pub is_dynamic: bool,
    pub acquirer_domain: Option<String>,
    pub nmid: Option<String>,
    pub merchant_category_code: Option<String>,
    pub currency_code: Option<String>,
    pub existing_amount: Option<String>,
    pub country_code: Option<String>,
    pub merchant_name: Option<String>,
    pub merchant_city: Option<String>,
    pub postal_code: Option<String>,
    pub crc: String,
    pub fields: Vec<TlvField>,
}

/// Strategi kode unik pencocokan nominal QRIS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum UniqueCodeStrategy {
    /// Default AyoBantu: `payable_amount = base_amount + unique_code` (default `1..=999`).
    Add { min: i64, max: i64 },
    /// Mode GO-PoS: `payable_amount = base_amount - unique_code`.
    Subtract { min: i64, max: i64 },
    /// Tanpa kode unik (`unique_code = 0`, `payable_amount = base_amount`).
    Disabled,
}

impl Default for UniqueCodeStrategy {
    fn default() -> Self {
        Self::ayobantu_default()
    }
}

impl UniqueCodeStrategy {
    /// Strategi default AyoBantu (`+Rp1..=Rp999`).
    pub const fn ayobantu_default() -> Self {
        Self::Add {
            min: DEFAULT_UNIQUE_CODE_MIN,
            max: DEFAULT_UNIQUE_CODE_MAX,
        }
    }

    /// Memvalidasi rentang `min..=max` agar selalu berada pada `1..=999`.
    pub fn validate(self) -> Result<(), PaymentError> {
        match self {
            Self::Add { min, max } | Self::Subtract { min, max } => {
                if min < DEFAULT_UNIQUE_CODE_MIN || max > DEFAULT_UNIQUE_CODE_MAX || min > max {
                    return Err(PaymentError::Validation(format!(
                        "Rentang kode unik tidak valid ({min}..={max}); harus 1 <= min <= max <= 999"
                    )));
                }
                Ok(())
            }
            Self::Disabled => Ok(()),
        }
    }

    /// Membangun strategi dari variabel lingkungan (`QRIS_UNIQUE_CODE_{ENABLED,MODE,MIN,MAX}`).
    pub fn from_config(
        enabled: bool,
        mode: &str,
        min: i64,
        max: i64,
    ) -> Result<Self, PaymentError> {
        if !enabled {
            return Ok(Self::Disabled);
        }
        let strategy = match mode.trim().to_ascii_lowercase().as_str() {
            "" | "add" => Self::Add { min, max },
            "subtract" | "sub" => Self::Subtract { min, max },
            "disabled" | "none" | "off" => Self::Disabled,
            other => {
                return Err(PaymentError::Config(format!(
                    "Mode kode unik QRIS tidak dikenal: '{other}' (gunakan 'add', 'subtract', atau 'disabled')"
                )));
            }
        };
        strategy.validate()?;
        Ok(strategy)
    }
}

/// Hasil alokasi kode unik dan nominal bayar akhir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UniqueCodeAllocation {
    pub base_amount: i64,
    pub unique_code: i64,
    pub payable_amount: i64,
    pub strategy: UniqueCodeStrategy,
}

/// Permintaan konversi QRIS statis ke QRIS dinamis EMVCo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DynamicQrisRequest {
    pub base_amount: i64,
    #[serde(default)]
    pub strategy: UniqueCodeStrategy,
    /// Opsional: pakai kode unik spesifik yang sudah dialokasikan (mis. dari alokator DB).
    #[serde(default)]
    pub unique_code_override: Option<i64>,
    /// Daftar `payable_amount` yang sedang dipakai / dalam masa cooldown 24 jam.
    #[serde(default)]
    pub blocked_payable_amounts: Vec<i64>,
    /// Nilai entropy (mis. CSPRNG `u64`) untuk memilih kandidat awal kode unik.
    #[serde(default)]
    pub entropy: u64,
    /// Opsional: Reference Label (Tag `62.05`, mis. `order_code`), maks 25 karakter `[A-Za-z0-9_-]`.
    #[serde(default)]
    pub reference_label: Option<String>,
}

/// Output konversi QRIS dinamis yang sudah lolos self-verification CRC-16.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DynamicQrisResult {
    pub payload: String,
    pub base_amount: i64,
    pub unique_code: i64,
    pub payable_amount: i64,
    pub merchant_name: String,
    pub merchant_city: String,
    pub nmid: Option<String>,
    pub acquirer_domain: Option<String>,
    pub crc: String,
}

/// Menghitung CRC-16/CCITT-FALSE sesuai spesifikasi EMVCo QR Code Merchant-Presented Mode:
/// - Polynomial: `0x1021`
/// - Initial value: `0xFFFF`
/// - Final XOR: `0x0000`
/// - No reflection (MSB-first)
///
/// Vektor uji standar: `crc16_ccitt_false(b"123456789") == 0x29B1`.
pub fn crc16_ccitt_false(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &byte in data {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            if (crc & 0x8000) != 0 {
                crc = (crc << 1) ^ 0x1021;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

/// Memformat nilai CRC-16 menjadi 4 karakter heksadesimal huruf besar (contoh: `"29B1"`).
pub fn format_crc16_hex(crc: u16) -> String {
    format!("{crc:04X}")
}

/// Mem-parse string TLV EMVCo datar (`[Tag: 2 digit][Length: 2 digit][Value: Length karakter]`).
pub fn parse_tlv(input: &str) -> Result<Vec<TlvField>, PaymentError> {
    let chars: Vec<char> = input.chars().collect();
    let total = chars.len();
    let mut idx = 0usize;
    let mut fields = Vec::new();

    while idx < total {
        let header = chars.get(idx..idx.saturating_add(4)).ok_or_else(|| {
            PaymentError::Validation(
                "Format TLV QRIS terpotong sebelum header Tag/Length lengkap".into(),
            )
        })?;

        let tag: String = header.iter().take(2).collect();
        let len_str: String = header.iter().skip(2).take(2).collect();

        if !tag.chars().all(|c| c.is_ascii_digit()) {
            return Err(PaymentError::Validation(format!(
                "Tag EMVCo tidak valid: '{tag}' (harus 2 digit angka)"
            )));
        }
        let len: usize = len_str.parse().map_err(|_| {
            PaymentError::Validation(format!(
                "Panjang TLV tidak valid pada tag {tag}: '{len_str}'"
            ))
        })?;

        idx = idx.saturating_add(4);
        let value_end = idx.checked_add(len).ok_or_else(|| {
            PaymentError::Validation(format!("Panjang nilai tag {tag} ({len}) meluap"))
        })?;
        let value_slice = chars.get(idx..value_end).ok_or_else(|| {
            PaymentError::Validation(format!(
                "Panjang nilai tag {tag} ({len}) melebihi sisa payload QRIS"
            ))
        })?;

        let value: String = value_slice.iter().collect();
        fields.push(TlvField { tag, value });
        idx = value_end;
    }

    if fields.is_empty() {
        return Err(PaymentError::Validation("Payload QRIS kosong".into()));
    }

    Ok(fields)
}

/// Men-serialize daftar TLV menjadi string EMVCo, memastikan tag 2 digit & panjang nilai <= 99 karakter.
pub fn serialize_tlv(fields: &[TlvField]) -> Result<String, PaymentError> {
    let mut out = String::new();
    for field in fields {
        if field.tag.len() != 2 || !field.tag.bytes().all(|b| b.is_ascii_digit()) {
            return Err(PaymentError::Validation(format!(
                "Tag EMVCo harus 2 digit angka, ditemukan '{}'",
                field.tag
            )));
        }
        let char_len = field.value.chars().count();
        if char_len > 99 {
            return Err(PaymentError::Validation(format!(
                "Nilai tag {} terlalu panjang ({char_len} karakter, maks 99)",
                field.tag
            )));
        }
        out.push_str(&field.tag);
        out.push_str(&format!("{char_len:02}"));
        out.push_str(&field.value);
    }
    Ok(out)
}

/// Memvalidasi struktur & checksum CRC-16/CCITT-FALSE payload QRIS serta mengekstrak metadata merchant.
pub fn parse_and_validate_qris(raw: &str) -> Result<ParsedQris, PaymentError> {
    let trimmed = raw.trim();
    if trimmed.len() < 16 {
        return Err(PaymentError::Validation(
            "Payload QRIS terlalu pendek atau kosong".into(),
        ));
    }

    let fields = parse_tlv(trimmed)?;

    let first = fields
        .first()
        .ok_or_else(|| PaymentError::Validation("Payload QRIS kosong".into()))?;
    if first.tag != "00" || first.value != "01" {
        return Err(PaymentError::Validation(
            "Tag 00 (Payload Format Indicator) harus bernilai '01'".into(),
        ));
    }

    let last = fields
        .last()
        .ok_or_else(|| PaymentError::Validation("Payload QRIS tidak memiliki CRC".into()))?;
    if last.tag != "63"
        || last.value.len() != 4
        || !last.value.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(PaymentError::Validation(
            "Tag terakhir QRIS harus Tag 63 (CRC-16) sepanjang 4 karakter hex".into(),
        ));
    }

    let prefix_len = trimmed.len().saturating_sub(4);
    let payload_without_crc = trimmed.get(..prefix_len).ok_or_else(|| {
        PaymentError::Validation("Gagal memotong akhiran CRC-16 dari payload QRIS".into())
    })?;
    let expected_crc = format_crc16_hex(crc16_ccitt_false(payload_without_crc.as_bytes()));
    if last.value.to_ascii_uppercase() != expected_crc {
        return Err(PaymentError::Validation(format!(
            "Checksum CRC-16 QRIS tidak cocok (tertulis {}, seharusnya {expected_crc})",
            last.value
        )));
    }

    let mut point_of_initiation = String::from("11");
    let mut acquirer_domain: Option<String> = None;
    let mut nmid: Option<String> = None;
    let mut merchant_category_code: Option<String> = None;
    let mut currency_code: Option<String> = None;
    let mut existing_amount: Option<String> = None;
    let mut country_code: Option<String> = None;
    let mut merchant_name: Option<String> = None;
    let mut merchant_city: Option<String> = None;
    let mut postal_code: Option<String> = None;
    let mut has_merchant_account = false;

    for field in &fields {
        let tag_num: u8 = field.tag.parse().unwrap_or(255);
        match field.tag.as_str() {
            "01" => point_of_initiation = field.value.clone(),
            "52" => merchant_category_code = Some(field.value.clone()),
            "53" => currency_code = Some(field.value.clone()),
            "54" => existing_amount = Some(field.value.clone()),
            "58" => country_code = Some(field.value.clone()),
            "59" => merchant_name = Some(field.value.clone()),
            "60" => merchant_city = Some(field.value.clone()),
            "61" => postal_code = Some(field.value.clone()),
            _ if (26..=51).contains(&tag_num) => {
                has_merchant_account = true;
                if let Ok(sub_fields) = parse_tlv(&field.value) {
                    if tag_num == 51 {
                        for sf in sub_fields {
                            if sf.tag == "02" && !sf.value.is_empty() {
                                nmid = Some(sf.value);
                            }
                        }
                    } else if acquirer_domain.is_none() {
                        for sf in sub_fields {
                            if sf.tag == "00" && !sf.value.is_empty() {
                                acquirer_domain = Some(sf.value);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    if !has_merchant_account {
        return Err(PaymentError::Validation(
            "Payload QRIS tidak memiliki Merchant Account Information (Tag 26-51)".into(),
        ));
    }

    if country_code.as_deref() != Some("ID") {
        return Err(PaymentError::Validation(
            "QRIS tidak valid untuk Indonesia (Tag 58 harus 'ID')".into(),
        ));
    }

    if currency_code.as_deref() != Some("360") {
        return Err(PaymentError::Validation(
            "Mata uang QRIS harus Rupiah / IDR (Tag 53 harus '360')".into(),
        ));
    }

    Ok(ParsedQris {
        payload_format: first.value.clone(),
        is_dynamic: point_of_initiation == "12",
        point_of_initiation,
        acquirer_domain,
        nmid,
        merchant_category_code,
        currency_code,
        existing_amount,
        country_code,
        merchant_name,
        merchant_city,
        postal_code,
        crc: expected_crc,
        fields,
    })
}

/// Mengalokasikan kandidat kode unik di memori tanpa tabrakan dengan `blocked_payable_amounts`
/// serta menegakkan batas BI `<= Rp10.000.000` pada `payable_amount`.
pub fn allocate_unique_code_in_memory(
    base_amount: i64,
    strategy: UniqueCodeStrategy,
    blocked_payable_amounts: &[i64],
    entropy: u64,
) -> Result<UniqueCodeAllocation, PaymentError> {
    if !(QRIS_MIN_AMOUNT_IDR..=QRIS_MAX_AMOUNT_IDR).contains(&base_amount) {
        return Err(PaymentError::Validation(format!(
            "Nominal QRIS harus antara Rp{QRIS_MIN_AMOUNT_IDR} hingga Rp{QRIS_MAX_AMOUNT_IDR}"
        )));
    }
    strategy.validate()?;

    match strategy {
        UniqueCodeStrategy::Disabled => Ok(UniqueCodeAllocation {
            base_amount,
            unique_code: 0,
            payable_amount: base_amount,
            strategy,
        }),
        UniqueCodeStrategy::Add { min, max } => {
            let min_payable = base_amount.checked_add(min).ok_or_else(|| {
                PaymentError::Validation("Perhitungan nominal bayar akhir meluap".into())
            })?;
            if min_payable > QRIS_MAX_AMOUNT_IDR {
                return Err(PaymentError::Validation(format!(
                    "Nominal tagihan beserta kode unik minimum (Rp{min_payable}) melebihi batas QRIS BI Rp{QRIS_MAX_AMOUNT_IDR}"
                )));
            }

            let max_allowed_code = max.min(QRIS_MAX_AMOUNT_IDR - base_amount);
            let span = max_allowed_code - min + 1;
            let span_u64 = u64::try_from(span).map_err(|_| {
                PaymentError::Validation("Rentang alokasi kode unik tidak valid".into())
            })?;
            let start_offset = i64::try_from(entropy % span_u64).unwrap_or(0);

            for step in 0..span {
                let candidate_code = min + ((start_offset + step) % span);
                let payable = base_amount.checked_add(candidate_code).ok_or_else(|| {
                    PaymentError::Validation("Perhitungan nominal bayar akhir meluap".into())
                })?;
                if payable <= QRIS_MAX_AMOUNT_IDR && !blocked_payable_amounts.contains(&payable) {
                    return Ok(UniqueCodeAllocation {
                        base_amount,
                        unique_code: candidate_code,
                        payable_amount: payable,
                        strategy,
                    });
                }
            }

            Err(PaymentError::UniqueCodeExhausted(
                "Seluruh slot kode unik untuk nominal ini sedang terpakai atau dalam cooldown 24 jam"
                    .into(),
            ))
        }
        UniqueCodeStrategy::Subtract { min, max } => {
            if base_amount < UNIQUE_SUBTRACT_MIN_BASE_AMOUNT || base_amount <= min {
                return Ok(UniqueCodeAllocation {
                    base_amount,
                    unique_code: 0,
                    payable_amount: base_amount,
                    strategy,
                });
            }

            let max_allowed_code = max.min(base_amount - QRIS_MIN_AMOUNT_IDR);
            let span = max_allowed_code - min + 1;
            let span_u64 = u64::try_from(span).map_err(|_| {
                PaymentError::Validation("Rentang alokasi kode unik tidak valid".into())
            })?;
            let start_offset = i64::try_from(entropy % span_u64).unwrap_or(0);

            for step in 0..span {
                let candidate_code = min + ((start_offset + step) % span);
                let payable = base_amount.checked_sub(candidate_code).ok_or_else(|| {
                    PaymentError::Validation("Perhitungan nominal bayar akhir meluap".into())
                })?;
                if payable >= QRIS_MIN_AMOUNT_IDR && !blocked_payable_amounts.contains(&payable) {
                    return Ok(UniqueCodeAllocation {
                        base_amount,
                        unique_code: candidate_code,
                        payable_amount: payable,
                        strategy,
                    });
                }
            }

            Err(PaymentError::UniqueCodeExhausted(
                "Seluruh slot kode unik untuk nominal ini sedang terpakai atau dalam cooldown 24 jam"
                    .into(),
            ))
        }
    }
}

fn resolve_override_allocation(
    base_amount: i64,
    strategy: UniqueCodeStrategy,
    override_code: i64,
) -> Result<UniqueCodeAllocation, PaymentError> {
    if override_code < 0 {
        return Err(PaymentError::Validation(
            "Kode unik tidak boleh bernilai negatif".into(),
        ));
    }
    strategy.validate()?;

    let payable_amount = match strategy {
        UniqueCodeStrategy::Add { min, max } => {
            if !(min..=max).contains(&override_code) {
                return Err(PaymentError::Validation(format!(
                    "Kode unik {override_code} di luar rentang yang dikonfigurasi ({min}..={max})"
                )));
            }
            base_amount.checked_add(override_code).ok_or_else(|| {
                PaymentError::Validation("Perhitungan nominal bayar akhir meluap".into())
            })?
        }
        UniqueCodeStrategy::Subtract { min, max } => {
            if !(min..=max).contains(&override_code) {
                return Err(PaymentError::Validation(format!(
                    "Kode unik {override_code} di luar rentang yang dikonfigurasi ({min}..={max})"
                )));
            }
            base_amount.checked_sub(override_code).ok_or_else(|| {
                PaymentError::Validation("Perhitungan nominal bayar akhir meluap".into())
            })?
        }
        UniqueCodeStrategy::Disabled => {
            if override_code != 0 {
                return Err(PaymentError::Validation(
                    "Kode unik harus 0 ketika strategi kode unik dinonaktifkan".into(),
                ));
            }
            base_amount
        }
    };

    if !(QRIS_MIN_AMOUNT_IDR..=QRIS_MAX_AMOUNT_IDR).contains(&payable_amount) {
        return Err(PaymentError::Validation(format!(
            "Nominal bayar akhir Rp{payable_amount} berada di luar batas QRIS BI (Rp{QRIS_MIN_AMOUNT_IDR} - Rp{QRIS_MAX_AMOUNT_IDR})"
        )));
    }

    Ok(UniqueCodeAllocation {
        base_amount,
        unique_code: override_code,
        payable_amount,
        strategy,
    })
}

fn sanitize_reference_label(raw: &str) -> Result<String, PaymentError> {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(25)
        .collect();
    if cleaned.is_empty() {
        return Err(PaymentError::Validation(
            "Reference label QRIS kosong setelah sanitasi (hanya huruf/angka/-/_)".into(),
        ));
    }
    Ok(cleaned)
}

/// Mengonversi QRIS statis menjadi QRIS dinamis EMVCo yang valid:
/// - Tag `01` = `"12"` (Dynamic QR)
/// - Tag `54` = `payable_amount` (integer Rupiah, validasi `<= Rp10.000.000`)
/// - Tag `62.05` = `reference_label` (mis. `order_code`), mempertahankan sub-tag `62` bawaan acquirer
/// - Seluruh tag top-level & sub-tag diurutkan menaik (ascending)
/// - Tag `63` CRC-16/CCITT-FALSE dihitung ulang & di-self-verify lewat [`parse_and_validate_qris`].
pub fn convert_static_to_dynamic(
    static_qris: &str,
    req: &DynamicQrisRequest,
) -> Result<DynamicQrisResult, PaymentError> {
    let parsed = parse_and_validate_qris(static_qris)?;

    if !(QRIS_MIN_AMOUNT_IDR..=QRIS_MAX_AMOUNT_IDR).contains(&req.base_amount) {
        return Err(PaymentError::Validation(format!(
            "Nominal QRIS harus antara Rp{QRIS_MIN_AMOUNT_IDR} hingga Rp{QRIS_MAX_AMOUNT_IDR}"
        )));
    }

    let allocation = if let Some(override_code) = req.unique_code_override {
        resolve_override_allocation(req.base_amount, req.strategy, override_code)?
    } else {
        allocate_unique_code_in_memory(
            req.base_amount,
            req.strategy,
            &req.blocked_payable_amounts,
            req.entropy,
        )?
    };

    if !(QRIS_MIN_AMOUNT_IDR..=QRIS_MAX_AMOUNT_IDR).contains(&allocation.payable_amount) {
        return Err(PaymentError::Validation(format!(
            "Nominal bayar akhir Rp{} berada di luar batas QRIS BI (Rp{QRIS_MIN_AMOUNT_IDR} - Rp{QRIS_MAX_AMOUNT_IDR})",
            allocation.payable_amount
        )));
    }

    let mut updated: Vec<TlvField> = parsed
        .fields
        .into_iter()
        .filter(|f| f.tag != "63" && f.tag != "54" && f.tag != "01")
        .collect();

    updated.push(TlvField {
        tag: "01".into(),
        value: "12".into(),
    });
    updated.push(TlvField {
        tag: "54".into(),
        value: allocation.payable_amount.to_string(),
    });

    if let Some(ref_label_raw) = req.reference_label.as_deref() {
        let clean_ref = sanitize_reference_label(ref_label_raw)?;
        if let Some(existing_62) = updated.iter_mut().find(|f| f.tag == "62") {
            let mut sub_fields = parse_tlv(&existing_62.value).unwrap_or_default();
            sub_fields.retain(|sf| sf.tag != "05");
            sub_fields.push(TlvField {
                tag: "05".into(),
                value: clean_ref,
            });
            sub_fields.sort_by_key(|sf| sf.tag.parse::<u8>().unwrap_or(255));
            existing_62.value = serialize_tlv(&sub_fields)?;
        } else {
            let sub_tlv = serialize_tlv(&[TlvField {
                tag: "05".into(),
                value: clean_ref,
            }])?;
            updated.push(TlvField {
                tag: "62".into(),
                value: sub_tlv,
            });
        }
    }

    updated.sort_by_key(|f| f.tag.parse::<u8>().unwrap_or(255));

    let body = serialize_tlv(&updated)?;
    let with_crc_header = format!("{body}6304");
    let crc_hex = format_crc16_hex(crc16_ccitt_false(with_crc_header.as_bytes()));
    let final_payload = format!("{with_crc_header}{crc_hex}");

    let verified = parse_and_validate_qris(&final_payload)?;

    Ok(DynamicQrisResult {
        payload: final_payload,
        base_amount: allocation.base_amount,
        unique_code: allocation.unique_code,
        payable_amount: allocation.payable_amount,
        merchant_name: verified
            .merchant_name
            .unwrap_or_else(|| "MERCHANT QRIS".into()),
        merchant_city: verified.merchant_city.unwrap_or_default(),
        nmid: verified.nmid,
        acquirer_domain: verified.acquirer_domain,
        crc: verified.crc,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc16_matches_emvco_standard_vector() {
        assert_eq!(crc16_ccitt_false(b"123456789"), 0x29B1);
        assert_eq!(format_crc16_hex(crc16_ccitt_false(b"123456789")), "29B1");
    }

    #[test]
    fn validates_static_qris_and_extracts_metadata() {
        let parsed = parse_and_validate_qris(SAMPLE_STATIC_QRIS)
            .unwrap_or_else(|e| panic!("valid static QRIS should parse: {e}"));
        assert_eq!(parsed.payload_format, "01");
        assert_eq!(parsed.point_of_initiation, "11");
        assert!(!parsed.is_dynamic);
        assert_eq!(parsed.currency_code.as_deref(), Some("360"));
        assert_eq!(parsed.country_code.as_deref(), Some("ID"));
        assert_eq!(parsed.merchant_name.as_deref(), Some("TOKO DEMO QR"));
        assert_eq!(parsed.merchant_city.as_deref(), Some("JAKARTA UT"));
        assert_eq!(parsed.acquirer_domain.as_deref(), Some("ID.CO.QRIS.WWW"));
        assert_eq!(parsed.crc, "5380");
    }

    #[test]
    fn rejects_corrupted_crc() {
        let prefix = &SAMPLE_STATIC_QRIS[..SAMPLE_STATIC_QRIS.len() - 4];
        let tampered = format!("{prefix}0000");
        let Err(err) = parse_and_validate_qris(&tampered) else {
            panic!("tampered CRC must fail validation");
        };
        assert!(err.to_string().contains("CRC-16"));
    }

    #[test]
    fn converts_static_to_dynamic_with_additive_unique_code_and_ascending_tags() {
        let res = convert_static_to_dynamic(
            SAMPLE_STATIC_QRIS,
            &DynamicQrisRequest {
                base_amount: 60_000,
                strategy: UniqueCodeStrategy::ayobantu_default(),
                unique_code_override: Some(137),
                blocked_payable_amounts: vec![],
                entropy: 0,
                reference_label: Some("AB-270101-A9X2K1".into()),
            },
        )
        .unwrap_or_else(|e| panic!("dynamic additive QRIS should succeed: {e}"));

        assert_eq!(res.base_amount, 60_000);
        assert_eq!(res.unique_code, 137);
        assert_eq!(res.payable_amount, 60_137);
        assert!(res.payload.contains("010212"));
        assert!(res.payload.contains("53033605405601375802ID"));

        let reparsed = parse_and_validate_qris(&res.payload)
            .unwrap_or_else(|e| panic!("reparsed dynamic QRIS must be valid: {e}"));
        assert!(reparsed.is_dynamic);
        assert_eq!(reparsed.existing_amount.as_deref(), Some("60137"));

        // Verify top-level tag order is strictly ascending before CRC Tag 63.
        let tag_nums: Vec<u8> = reparsed
            .fields
            .iter()
            .filter_map(|f| f.tag.parse::<u8>().ok())
            .collect();
        assert!(tag_nums.windows(2).all(|w| w[0] <= w[1]));

        let Some(tag62) = reparsed.fields.iter().find(|f| f.tag == "62") else {
            panic!("Tag 62 must be present when reference_label is given");
        };
        let sub62 =
            parse_tlv(&tag62.value).unwrap_or_else(|e| panic!("Tag 62 sub-TLV must be valid: {e}"));
        assert!(
            sub62
                .iter()
                .any(|sf| sf.tag == "05" && sf.value == "AB-270101-A9X2K1")
        );
    }

    #[test]
    fn preserves_existing_tag62_subfields_when_adding_reference() {
        let mut fields =
            parse_tlv(SAMPLE_STATIC_QRIS).unwrap_or_else(|e| panic!("sample TLV must parse: {e}"));
        fields.retain(|f| f.tag != "63");
        fields.push(TlvField {
            tag: "62".into(),
            value: "0703A01".into(),
        });
        let body =
            serialize_tlv(&fields).unwrap_or_else(|e| panic!("serialize static with tag 62: {e}"));
        let with_hdr = format!("{body}6304");
        let crc = format_crc16_hex(crc16_ccitt_false(with_hdr.as_bytes()));
        let static_with_62 = format!("{with_hdr}{crc}");

        let res = convert_static_to_dynamic(
            &static_with_62,
            &DynamicQrisRequest {
                base_amount: 30_000,
                strategy: UniqueCodeStrategy::Disabled,
                unique_code_override: None,
                blocked_payable_amounts: vec![],
                entropy: 0,
                reference_label: Some("AB-270101-XYZ123".into()),
            },
        )
        .unwrap_or_else(|e| panic!("dynamic QRIS preserving 62.07: {e}"));

        let reparsed = parse_and_validate_qris(&res.payload)
            .unwrap_or_else(|e| panic!("reparse dynamic QRIS: {e}"));
        let Some(tag62) = reparsed.fields.iter().find(|f| f.tag == "62") else {
            panic!("Tag 62 must exist");
        };
        let sub62 = parse_tlv(&tag62.value).unwrap_or_else(|e| panic!("sub-TLV 62: {e}"));
        assert!(sub62.iter().any(|sf| sf.tag == "07" && sf.value == "A01"));
        assert!(
            sub62
                .iter()
                .any(|sf| sf.tag == "05" && sf.value == "AB-270101-XYZ123")
        );
    }

    #[test]
    fn additive_allocation_skips_blocked_amounts_and_respects_range() {
        // entropy = 136 -> offset 136 -> candidate_code = 137 -> payable 60_137 (blocked!)
        let alloc = allocate_unique_code_in_memory(
            60_000,
            UniqueCodeStrategy::Add { min: 1, max: 999 },
            &[60_137],
            136,
        )
        .unwrap_or_else(|e| panic!("should pick next unblocked additive slot: {e}"));

        assert_ne!(alloc.payable_amount, 60_137);
        assert!((1..=999).contains(&alloc.unique_code));
        assert_eq!(alloc.payable_amount, 60_000 + alloc.unique_code);
    }

    #[test]
    fn subtract_and_disabled_strategies_behave_as_expected() {
        let sub = allocate_unique_code_in_memory(
            50_000,
            UniqueCodeStrategy::Subtract { min: 1, max: 99 },
            &[49_957],
            42,
        )
        .unwrap_or_else(|e| panic!("subtract allocation: {e}"));
        assert_ne!(sub.payable_amount, 49_957);
        assert!((1..=99).contains(&sub.unique_code));
        assert_eq!(sub.payable_amount, 50_000 - sub.unique_code);

        let disabled = allocate_unique_code_in_memory(30_000, UniqueCodeStrategy::Disabled, &[], 0)
            .unwrap_or_else(|e| panic!("disabled allocation: {e}"));
        assert_eq!(disabled.unique_code, 0);
        assert_eq!(disabled.payable_amount, 30_000);
    }

    #[test]
    fn enforces_bi_10m_limit_on_payable_amount_not_only_base_amount() {
        // Base is Rp10.000.000, adding +Rp1 exceeds BI Rp10.000.000 limit!
        let exact_cap_with_add = convert_static_to_dynamic(
            SAMPLE_STATIC_QRIS,
            &DynamicQrisRequest {
                base_amount: 10_000_000,
                strategy: UniqueCodeStrategy::Add { min: 1, max: 999 },
                unique_code_override: None,
                blocked_payable_amounts: vec![],
                entropy: 0,
                reference_label: None,
            },
        );
        assert!(matches!(
            exact_cap_with_add,
            Err(PaymentError::Validation(_))
        ));

        // Base is Rp9.999.500, override +600 -> payable Rp10.000.100 (> BI limit) must fail!
        let override_exceeds = convert_static_to_dynamic(
            SAMPLE_STATIC_QRIS,
            &DynamicQrisRequest {
                base_amount: 9_999_500,
                strategy: UniqueCodeStrategy::Add { min: 1, max: 999 },
                unique_code_override: Some(600),
                blocked_payable_amounts: vec![],
                entropy: 0,
                reference_label: None,
            },
        );
        assert!(matches!(override_exceeds, Err(PaymentError::Validation(_))));

        // Base is Rp9.999.500 without override -> allocator clamps max candidate to +500 so payable <= 10.000.000!
        let clamped = convert_static_to_dynamic(
            SAMPLE_STATIC_QRIS,
            &DynamicQrisRequest {
                base_amount: 9_999_500,
                strategy: UniqueCodeStrategy::Add { min: 1, max: 999 },
                unique_code_override: None,
                blocked_payable_amounts: vec![],
                entropy: 999,
                reference_label: None,
            },
        )
        .unwrap_or_else(|e| panic!("clamped additive allocation should succeed: {e}"));
        assert!(clamped.payable_amount <= QRIS_MAX_AMOUNT_IDR);
        assert!((1..=500).contains(&clamped.unique_code));
    }

    #[test]
    fn returns_unique_code_exhausted_when_all_slots_are_blocked() {
        let blocked: Vec<i64> = (60_001..=60_005).collect();
        let res = allocate_unique_code_in_memory(
            60_000,
            UniqueCodeStrategy::Add { min: 1, max: 5 },
            &blocked,
            7,
        );
        assert!(matches!(res, Err(PaymentError::UniqueCodeExhausted(_))));
    }
}
