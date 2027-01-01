# ADR-002: Abstraksi `PaymentGateway` & Kode Unik Rp1–999 untuk Sistem QRIS Sendiri

- **Status**: Accepted
- **Tanggal**: 2027-01-01

## Konteks
AyoBantu menggunakan **sistem QRIS sendiri** (bukan Midtrans/Xendit langsung di MVP), sementara banyak pesanan bernilai identik (kelipatan Rp30.000). Mengubah QR statis menjadi bernominal tidak otomatis memberi konfirmasi dana masuk, dan QR tersimpan mungkin masih dibayar setelah batas 15 menit.

## Keputusan
1. Seluruh integrasi pembayaran diletakkan di balik trait Rust `PaymentGateway` (`create_charge`, `get_status`, `verify_webhook`) di `crates/payment`, dengan implementasi `OwnQrisGateway` dan `MockQrisGateway`.
2. Untuk pencocokan nominal tanpa referensi bank unik, tagihan dikurangi `unique_code` acak Rp1–999 (`amount = order.total - unique_code`). Keunikan di antara pembayaran `PENDING` ditegakkan di level database via **partial unique index** `uq_payments_pending_amount`, ditambah aturan **cooldown 24 jam**.
3. Webhook wajib lolos verifikasi HMAC-SHA256 (*constant-time*) + timestamp window ±300 dtk, dicatat idempoten di `payment_events(event_key UNIQUE)`, dan mencocokkan `paid_amount == payment.amount` dalam transaksi `SELECT ... FOR UPDATE`.
4. Pembayaran valid yang masuk setelah `EXPIRED` masuk status `LATE_REVIEW` (antrean tinjau **Kendala** Manager) agar dana tidak pernah hilang.
5. Status `PAID` tidak pernah boleh berasal dari klaim/screenshot nasabah; job rekonsiliasi berjalan setiap 10 menit.

## Konsekuensi
- Pembukuan keuangan (`finance.csv`) mencatat pendapatan sebesar `payments.amount` aktual (setelah pengurangan kode unik).
- Jika di masa depan beralih ke QRIS dinamis resmi bank/PJP atau menambah Virtual Account, cukup menambahkan implementasi baru pada trait `PaymentGateway` dan menonaktifkan `QRIS_UNIQUE_CODE_ENABLED`.
