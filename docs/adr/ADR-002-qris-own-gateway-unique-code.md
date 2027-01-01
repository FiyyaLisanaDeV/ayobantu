# ADR-002: Abstraksi `PaymentGateway` & Kode Unik Rp1–999 untuk Sistem QRIS Sendiri

- **Status**: Accepted
- **Tanggal**: 2027-01-01

## Konteks
AyoBantu menggunakan **sistem QRIS sendiri** (bukan Midtrans/Xendit langsung di MVP), sementara banyak pesanan bernilai identik (kelipatan Rp30.000). Mengubah QR statis menjadi bernominal tidak otomatis memberi konfirmasi dana masuk, dan QR tersimpan mungkin masih dibayar setelah batas 15 menit.

## Keputusan
1. Seluruh integrasi pembayaran diletakkan di balik trait Rust `PaymentGateway` (`create_charge`, `get_status`, `verify_webhook`) di `crates/payment`, dengan implementasi `OwnQrisGateway` dan `MockQrisGateway`.
2. **Porting Modul QRIS `GO-PoS`**: `OwnQrisGateway` mengadopsi engine EMVCo Static-to-Dynamic + CRC-16/CCITT-FALSE dari `FiyyaLisanaDeV/GO-PoS/crates/pos-core/src/qris.rs` (branch `experimental`) serta parser anti-spoofing 7 aplikasi merchant resmi Indonesia (`GoPay Merchant`, `GoFood Merchant/GoBiz`, `Shopee Partner`, `Livin' Merchant`, `BRImerchant`, `DANA Bisnis`, `Merchant BCA`) dari `qrisNotificationMatcher.ts` yang di-port ke Rust server-side (`crates/payment/src/{emvco,notification_matcher}.rs`).
3. **Penambahan Kode Unik (`+Rp1–999`)**: Untuk pencocokan nominal tanpa referensi bank unik sekaligus menjaga margin paket tetap utuh, tagihan **ditambah** `unique_code` acak dalam rentang konfigurabel `QRIS_UNIQUE_CODE_MIN..=QRIS_UNIQUE_CODE_MAX` (default `1..=999`, `QRIS_UNIQUE_CODE_MODE=add`), sehingga **`amount = order.total + unique_code`** (contoh `Rp60.000` → `Rp60.137`). Batas transaksi tunggal BI QRIS (`<= Rp10.000.000`) divalidasi pada `payable_amount`. Keunikan di antara pembayaran `PENDING` ditegakkan via **partial unique index** `uq_payments_pending_amount` ditambah **cooldown 24 jam**. Karena `GO-PoS` memakai pengurangan (`-Rp1..99`) dan AyoBantu memakai penambahan (`+Rp1..999`), nominal keduanya terisolasi secara matematis.
4. **Arsitektur 2-Tier Hybrid Callback & Triage**:
   - **Fase 1 (MVP Pilot)**: HP operasional CV menjalankan APK internal terpisah (`ayobantu-relay`, di luar APK publik Google Play agar bebas izin `BIND_NOTIFICATION_LISTENER_SERVICE`) dengan `QrisNotificationListenerService` + **Room Outbox** + **HMAC-SHA256** + **Heartbeat Watchdog 2 menit** (alert otomatis jika offline > 5 menit).
   - **Dual-Format Webhook** (`POST /api/v1/webhooks/qris`): menerima payload `merchant_relay` maupun `structured_acquirer` (siap Fase 2 SNAP BI/Midtrans/Xendit), wajib lolos verifikasi HMAC-SHA256 (*constant-time*) + timestamp window ±300 dtk, dicatat idempoten di `payment_events(event_key UNIQUE)`, dan mencocokkan `paid_amount == payment.amount` dalam transaksi `SELECT ... FOR UPDATE`.
   - **Update Client Instan**: Transisi `PAID` mem-publish event ke Redis Pub/Sub (`ayobantu:payment:paid:{id}`) untuk **SSE** `GET /api/v1/payments/{id}/events` (fallback HTMX polling 5 dtk) + antrean **FCM Push** ke nasabah.
   - **Penanganan Anomali & Triage**: Pembayaran valid pasca-`EXPIRED` masuk `LATE_REVIEW`; mutasi tanpa order cocok masuk `UNMATCHED`; tombol nasabah *"Saya Sudah Bayar, Bantu Cek"* hanya mencatat `customer_reported_paid_at` (tidak pernah menyetel `PAID`). Seluruhnya dikelola di 5-tab **`/manager/payments` & `/admin/payments`** (wajib 2FA + RRN + `audit_logs`).
5. Status `PAID` tidak pernah boleh berasal dari klaim/screenshot nasabah; job rekonsiliasi berjalan setiap 10 menit dan fallback Verifikasi Manual Manager wajib menyertakan RRN/referensi mutasi.

## Konsekuensi
- Pembukuan keuangan (`financial_transactions` `ORDER_PAYMENT_IN` & `finance.csv`) mencatat pendapatan sebesar **`payments.amount`** aktual (termasuk kode unik `+Rp1–999`) agar cocok 1:1 sampai Rp1 dengan mutasi rekening/GoPay Merchant, disertai kolom breakdown `Total Kode Unik` di laporan Rekonsiliasi Harian.
- Refund penuh mengembalikan **`payments.amount`** penuh (termasuk kode unik yang dibayar nasabah).
- Jika di masa depan beralih ke QRIS dinamis resmi bank/PJP (SNAP BI) atau menambah Virtual Account, cukup menambahkan driver baru pada trait `PaymentGateway` dan menonaktifkan `QRIS_UNIQUE_CODE_ENABLED`.
