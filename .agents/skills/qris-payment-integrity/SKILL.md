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

## 2. Unique Code (Rp1–999) Allocation Rules
Saat sistem QRIS mengandalkan pencocokan nominal (tanpa referensi transaksi unik dari bank):
1. Tagihan dibayar = `order.total - unique_code` (dengan `1 <= unique_code <= 999`), contoh `Rp60.000` menjadi `Rp59.863` (`unique_code = 137`).
2. Nominal `amount` wajib unik di antara semua pembayaran `PENDING` (ditegakkan oleh **PostgreSQL partial unique index**: `CREATE UNIQUE INDEX uq_payments_pending_amount ON payments (amount) WHERE status = 'PENDING'`).
3. **Cooldown 24 jam**: Kode unik pada nominal yang sama tidak boleh dipakai ulang selama 24 jam terakhir (`created_at >= NOW() - INTERVAL '24 hours'`).
4. Simpan `unique_code` dan `amount` (nominal tagihan akhir) di tabel `payments`. Pembukuan keuangan mencatat pemasukan sebesar `amount` yang benar-benar dibayar.
5. Jika terjadi collision saat insert (`23505 unique_violation`), retry pilih kandidat `unique_code` acak baru (maks 10 percobaan) sebelum mengembalikan `PAYMENT_UNIQUE_CODE_EXHAUSTED`.

## 3. Webhook Processing Pipeline (`POST /api/v1/webhooks/qris`)
Urutan langkah **TIDAK BOLEH DIBALIK**:
1. Baca **raw request body bytes** sebelum JSON deserialization.
2. Verifikasi header **HMAC-SHA256** (constant-time compare via `hmac`/`subtle`) + cek **timestamp** dalam jendela toleransi (mis. ±5 menit untuk cegah replay attack). Tolak `401` jika gagal.
3. Mulai transaksi PostgreSQL (`tx`):
   - Insert ke `payment_events (payment_id, event_key, payload, received_at)` dengan `ON CONFLICT (event_key) DO NOTHING RETURNING id`.
   - Jika tidak ada baris yang kembali (**webhook duplikat**), commit/return `200 OK` **tanpa mengubah status apapun** (idempoten!).
   - Kunci baris `payments` dan `orders` dengan `SELECT ... FOR UPDATE`.
   - Validasi `paid_amount == payment.amount`. Jika tidak cocok → tandai event untuk review, tulis `audit_logs`, tolak perubahan ke `PAID` (`AMOUNT_MISMATCH`), kirim alert.
   - **Kasus Normal (`order.status == PENDING`)**: ubah `payment.status = PAID`, `paid_at`, `order.status = PAID`, tulis `audit_logs`.
   - **Kasus Bayar Terlambat (`order.status == EXPIRED`)**: **JANGAN** otomatis ubah jadi `PAID` atau buang uang! Tandai `payment.status = LATE_REVIEW` (antrean tinjau Dashboard Manager/Kendala untuk dipenuhi manual atau di-refund), tulis `audit_logs`, dan kirim alert operasional.
4. Commit transaksi dan balas `200 OK`.

## 4. Reconciliation & Expiry Workers (`crates/worker`)
- **Expiry Job (tiap 1 menit)**: Ubah `payments` & `orders` berstatus `PENDING` yang melewati `expired_at` (15 menit) menjadi `EXPIRED`.
- **Reconciliation Job (tiap 10 menit)**: Query `payments` yang masih `PENDING` (atau baru `EXPIRED` < 24 jam) ke `PaymentGateway::get_status(gateway_ref)` dan jalankan pipeline status yang sama secara idempoten.
- **Sumber Konfirmasi**: Status `PAID` tidak pernah boleh diset dari klaim/screenshot nasabah. Jika memakai mode verifikasi manual cadangan (menu Pembayaran di Dashboard Manager), wajib menyertakan referensi mutasi rekening & tercatat di `audit_logs`.

## 5. Mandatory Tests
Wajib lulus semua skenario berikut di `crates/payment` & `crates/api`:
1. Webhook duplikat (`event_key` sama dikirim 2× paralel) hanya memproses 1× dan kedua request balas `200`.
2. Signature HMAC salah atau timestamp kedaluwarsa ditolak `401`.
3. `paid_amount != payment.amount` ditolak dan pesanan tetap `PENDING`.
4. Webhook sukses pada pesanan `EXPIRED` masuk status `LATE_REVIEW` (bukan hilang, bukan langsung `ALLOCATED`).
5. Dua pesanan Rp60.000 bersamaan mendapat `unique_code` berbeda dan tidak melanggar partial unique index.
