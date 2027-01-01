---
name: qris-payment-integrity
description: >-
  Use this skill whenever implementing, modifying, or auditing payment logic
  in crates/payment, crates/api webhook endpoints, or crates/worker
  reconciliation jobs: PaymentGateway trait, unique code Rp1-999 allocation,
  HMAC-SHA256 verification, idempotent payment_events, and late-payment handling.
---

# AyoBantu QRIS Payment Integrity Runbook

Zona ini menangani uang nyata. Seluruh perubahan di sini dikategorikan **HIGH EFFORT** dan wajib lulus seluruh uji konkurensi & idempotensi.

## 1. `PaymentGateway` Trait Contract (`crates/payment`)
Seluruh integrasi pembayaran wajib berada di balik trait async:
```rust
#[async_trait]
pub trait PaymentGateway: Send + Sync {
    async fn create_charge(&self, req: CreateChargeRequest) -> Result<ChargeResponse, PaymentError>;
    async fn get_status(&self, gateway_ref: &str) -> Result<GatewayStatusResponse, PaymentError>;
    fn verify_webhook(&self, headers: &WebhookHeaders, raw_body: &[u8]) -> Result<VerifiedWebhookEvent, PaymentError>;
}
```
Implementasi yang wajib ada:
- `OwnQrisGateway` (produksi/staging — sistem QRIS sendiri).
- `MockQrisGateway` (local/CI/E2E — deterministik untuk pengujian otomatis).

## 2. Unique Code (`+Rp1–999` Additive) Allocation Rules
Saat sistem QRIS mengandalkan pencocokan nominal (tanpa referensi transaksi unik dari bank):
1. **Penambahan Kode Unik (Default `QRIS_UNIQUE_CODE_MODE=add`)**: Tagihan dibayar = **`order.total + unique_code`** (dengan `QRIS_UNIQUE_CODE_MIN <= unique_code <= QRIS_UNIQUE_CODE_MAX`, default `1..=999`), contoh `Rp60.000` menjadi **`Rp60.137`** (`unique_code = 137`).
2. **Batas BI QRIS**: Validasi `payable_amount <= Rp10.000.000` (bukan hanya `order.total`).
3. **Engine EMVCo Static-to-Dynamic (`crates/payment/src/emvco.rs`)**: Port dari `FiyyaLisanaDeV/GO-PoS/crates/pos-core/src/qris.rs` (`UniqueCodeStrategy::Add | Subtract | Disabled`), konversi Tag `01=12`, inject Tag `54=payable_amount`, Tag `62.05=order_code`, urut tag ascending, hitung & self-verify CRC-16/CCITT-FALSE.
4. Nominal `amount` wajib unik di antara semua pembayaran `PENDING` (ditegakkan oleh **PostgreSQL partial unique index**: `CREATE UNIQUE INDEX uq_payments_pending_amount ON payments (amount) WHERE status = 'PENDING'`).
5. **Cooldown 24 jam**: Kode unik pada nominal yang sama tidak boleh dipakai ulang selama 24 jam terakhir (`created_at >= NOW() - INTERVAL '24 hours'`).
6. Simpan `unique_code` dan `amount` (nominal tagihan akhir) di tabel `payments`. Pembukuan keuangan (`ORDER_PAYMENT_IN`) mencatat pemasukan sebesar `payments.amount` aktual (cocok 1:1 dengan mutasi rekening/GoPay Merchant), dan refund penuh mengembalikan `payments.amount`.
7. Jika terjadi collision saat insert (`23505 unique_violation`), retry pilih kandidat `unique_code` acak baru (maks 10 percobaan) sebelum mengembalikan `PAYMENT_UNIQUE_CODE_EXHAUSTED`.

## 3. Webhook Processing Pipeline (`POST /api/v1/webhooks/qris`)
Mendukung **Dual-Format Payload**: (A) `merchant_relay` dari APK internal `ayobantu-relay` (diparsing server-side oleh `crates/payment/src/notification_matcher.rs`, port 7 app merchant resmi dari `GO-PoS`), dan (B) `structured_acquirer` (SNAP BI / PJP).
Urutan langkah **TIDAK BOLEH DIBALIK**:
1. Baca **raw request body bytes** sebelum JSON deserialization.
2. Verifikasi header **HMAC-SHA256** (constant-time compare via `hmac`/`subtle`) + cek **timestamp** dalam jendela toleransi (±300 detik untuk cegah replay attack). Tolak `401` jika gagal.
3. Jika mode `merchant_relay`: jalankan `notification_matcher` (whitelist 7 app resmi, tolak kata negatif promo/pencairan/refund/gagal, wajib kata positif pembayaran masuk, ekstrak Rupiah integer). Bila notifikasi non-pembayaran, balas `200 OK` (`{"status":"ignored"}`).
4. Mulai transaksi PostgreSQL (`tx`):
   - Insert ke `payment_events (payment_id, event_key, payload, received_at)` dengan `ON CONFLICT (event_key) DO NOTHING RETURNING id`.
   - Jika tidak ada baris yang kembali (**webhook duplikat**), commit/return `200 OK` **tanpa mengubah status apapun** (idempoten!).
   - Kunci baris `payments` dan `orders` dengan `SELECT ... FOR UPDATE`.
   - Validasi `paid_amount == payment.amount`. Jika tidak cocok → tandai `AMOUNT_MISMATCH` (atau `UNMATCHED` jika tidak ada tagihan cocok), tulis `audit_logs`, tolak perubahan ke `PAID`, kirim alert.
   - **Kasus Normal (`order.status == PENDING`)**: ubah `payment.status = PAID`, `confirmation_source`, `paid_at`, `order.status = PAID`, tulis `audit_logs`, publish Redis Pub/Sub `ayobantu:payment:paid:{id}` (untuk SSE client instan) & antrekan FCM Push.
   - **Kasus Bayar Terlambat (`order.status == EXPIRED`)**: **JANGAN** otomatis ubah jadi `PAID` atau buang uang! Tandai `payment.status = LATE_REVIEW` (antrean tinjau 5-tab `/manager/payments` untuk diterima ke antrean FIFO atau di-refund), tulis `audit_logs`, dan kirim alert operasional.
5. Commit transaksi dan balas `200 OK`.

## 4. Reconciliation, Watchdog & Expiry Workers (`crates/worker`)
- **Expiry Job (tiap 1 menit)**: Ubah `payments` & `orders` berstatus `PENDING` yang melewati `expired_at` (15 menit) menjadi `EXPIRED`.
- **Reconciliation Job (tiap 10 menit)**: Query `payments` yang masih `PENDING` (atau baru `EXPIRED` < 24 jam) ke `PaymentGateway::get_status(gateway_ref)` dan jalankan pipeline status yang sama secara idempoten.
- **Relay Heartbeat Watchdog**: Pantau key Redis `ayobantu:qris:relay:heartbeat` (diperbarui tiap 2 menit oleh `POST /api/v1/webhooks/qris/heartbeat`). Jika `listener_connected == false` atau tidak ada ping > 5 menit, kirim alert operasional & tampilkan status *Relay Offline* di `/manager/payments`.
- **Sumber Konfirmasi**: Status `PAID` tidak pernah boleh diset dari klaim/screenshot nasabah. Tombol nasabah *"Saya Sudah Bayar, Bantu Cek"* hanya mencatat `payments.customer_reported_paid_at`. Verifikasi manual cadangan di `/manager/payments` wajib 2FA + RRN/referensi mutasi & tercatat di `audit_logs`.

## 5. Mandatory Tests
Wajib lulus semua skenario berikut di `crates/payment` & `crates/api`:
1. Webhook duplikat (`event_key` sama dikirim 2× paralel) hanya memproses 1× dan kedua request balas `200`.
2. Signature HMAC salah atau timestamp kedaluwarsa ditolak `401`.
3. `paid_amount != payment.amount` ditolak (`AMOUNT_MISMATCH`) dan pesanan tetap `PENDING`; mutasi tanpa tagihan cocok tercatat `UNMATCHED`.
4. Webhook sukses pada pesanan `EXPIRED` masuk status `LATE_REVIEW` (bukan hilang, bukan langsung `ALLOCATED`).
5. Dua pesanan Rp60.000 bersamaan mendapat `unique_code` berbeda (`Rp60.001..Rp60.999`), tidak melanggar partial unique index, dan batas BI `<= Rp10.000.000` ditegakkan pada `payable_amount`.
6. `POST /api/v1/orders/{code}/payments/report-paid` hanya mencatat `customer_reported_paid_at` dan TIDAK pernah mengubah `status` menjadi `PAID`.
