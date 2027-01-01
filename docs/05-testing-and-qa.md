# 05 · Strategi Pengujian, Kriteria Terima & Gerbang Rilis

> Di ekosistem Rust, `cargo check`, `cargo clippy`, `SQLx`, dan `Askama` menyaring mayoritas bug pada waktu kompilasi. Dokumen ini menetapkan suite pengujian runtime wajib agar tidak ada bug finansial, konkurensi, privasi, atau keamanan yang lolos ke produksi.

## 1. Piramida Pengujian AyoBantu

| Lapisan | Alat | Cakupan | Kecepatan |
| :--- | :--- | :--- | :---: |
| **L1 · Unit Test Domain** | `cargo test -p ayobantu-domain` | `Rupiah(i64)`, kalkulasi harga, validasi transisi FSM (`OrderStatus`, `DistributionStatus`), validasi kode unik | < 1 detik |
| **L2 · Integration & Concurrency Test DB/API** | `#[sqlx::test]` di `crates/db`, `crates/payment`, `crates/api`, `crates/worker` | Transaksi PostgreSQL nyata, `SELECT ... FOR UPDATE`, partial unique index, HMAC webhook, RBAC/IDOR, CSRF, CSV export | 5–20 detik |
| **L3 · Web SSR & Template Test** | `cargo test -p ayobantu-web` + Playwright E2E (Sprint 5) | Render Askama, HTMX partial status & `286` stop, CSRF reject, alur browser penuh | 10–30 detik |
| **L4 · Android Unit & Instrumentation** | JUnit5 + MockK + Room in-memory + WorkManager `TestListenableWorkerBuilder` | ViewModel state, Room cache, WorkManager retry idempoten `client_uuid`, kompresi foto ≤ 500 KB & strip EXIF | 10–40 detik |
| **L5 · Uji Lapangan RSUD** | APK Staging + perangkat Android 8.0+ | Sinyal lemah/airplane-mode di bangsal RSUD Abunawas, kamera bukti, FCM push | Manual (Sprint 6) |

## 2. Skenario WAJIB LULUS (Release-Blocking Tests)

Empat skenario dari Tech Spec §12 ditambah skenario keamanan wajib dibuktikan oleh **automated test** sebelum rilis staging/produksi:

| ID | Skenario Kritis | Ekspektasi yang Diuji Secara Otomatis | Crate / Test File |
| :--- | :--- | :--- | :--- |
| **QA-01** | **Webhook Ganda (Idempotensi)** | 2 request `POST /api/v1/webhooks/qris` identik (`event_key` sama) dikirim **paralel** (`tokio::join!`). Keduanya balas `200 OK`; `payment_events` hanya tersimpan 1×; status `orders` berubah `PENDING → PAID` tepat 1×; `audit_logs` tercatat 1×. | `crates/api/tests/webhook_idempotency.rs` |
| **QA-02** | **Race Condition Alokasi 2 Manajer** | Pesanan dengan `qty = 3`. Dua transaksi `POST /api/v1/manager/distributions` dari 2 manajer mencoba mengalokasikan masing-masing `qty = 2` secara **bersamaan** (`tokio::join!`). Berkat `SELECT ... FOR UPDATE`, tepat 1 berhasil (`201`) dan 1 ditolak (`409 ALLOCATION_EXCEEDS_QTY`). Total alokasi di DB ≤ 3. | `crates/api/tests/allocation_concurrency.rs` |
| **QA-03** | **Race Condition Kuota Harian RS** | RS memiliki `daily_quota = 5`, sudah terjadwal `3`. Dua penjadwalan paralel masing-masing `2` paket pada tanggal WITA sama: tepat 1 berhasil, 1 ditolak (`409 QUOTA_EXCEEDED`). | `crates/api/tests/allocation_concurrency.rs` |
| **QA-04** | **Bukti Offline Terkirim Tepat Sekali** | Kurir mengirim `POST /api/v1/courier/tasks/{id}/proofs` dengan `client_uuid` sama sebanyak 3× (simulasi retry sinyal lemah). Hanya 1 baris `delivery_proofs` tercipta; retry balas `200` dengan ID bukti yang sama; WorkManager Android menandai status `SYNCED` dan menghapus file lokal. | `crates/api/tests/courier_proof_idempotency.rs` + Android `ProofSyncWorkerTest.kt` |
| **QA-05** | **Nominal Pembayaran Tidak Cocok** | Callback QRIS valid HMAC namun `paid_amount != payment.amount` (selisih Rp1 sekalipun). Pesanan **tetap `PENDING`**, event dicatat `AMOUNT_MISMATCH` di `payment_events` & `audit_logs`. | `crates/payment/tests/webhook_validation.rs` |
| **QA-06** | **Bayar Terlambat (Post-EXPIRED)** | Pesanan sudah `EXPIRED`, lalu webhook valid masuk. Status `payments` menjadi `LATE_REVIEW` (muncul di menu **Kendala** Manager), uang tidak hilang dan pesanan tidak diam-diam diabaikan. | `crates/payment/tests/webhook_validation.rs` |
| **QA-07** | **Kode Unik `+Rp1–999` Unik, Batas BI & Cooldown 24 Jam** | 5 pesanan Rp60.000 dibuat bersamaan: semuanya mendapat `amount` berbeda (`60xxx`, `order.total + unique_code`) tanpa menabrak partial unique index, batas BI `<= Rp10.000.000` divalidasi pada `payable_amount`, dan setelah selesai/kedaluwarsa nominal sama tidak dipakai ulang dalam 24 jam. | `crates/payment/tests/unique_code.rs` |
| **QA-08** | **Isolasi Kepemilikan (Anti-IDOR)** | Nasabah A tidak bisa membaca `GET /api/v1/orders/{code_B}` maupun `GET /pesanan/{code_B}` (balas `404`). | `crates/api/tests/security_idor.rs` |
| **QA-09** | **RBAC, Scoping RS & Anti-Self-Verify** | (a) Manajer RS A ditolak mengakses antrean/verifikasi RS B (`403`); (b) Manajer tanpa 2FA ditolak (`403 TOTP_REQUIRED`); (c) User yang mengunggah bukti ditolak saat mencoba `verify` bukti itu sendiri (`403 SELF_VERIFICATION_FORBIDDEN`). | `crates/api/tests/security_rbac.rs` |
| **QA-10** | **Privasi Foto & Anti-Donasi Copy** | (a) Foto JPEG dengan GPS EXIF yang diunggah melewati kompresi Android & server sanitizer tidak lagi memiliki tag EXIF dan berukuran ≤ 500 KB; (b) Scan regex memastikan nol kata terlarang di template Web & resource Android. | Android `ImageSanitizerTest.kt` + CI script |

## 3. Skenario End-to-End (E2E) Wajib (Sprint 5)
Dijalankan menggunakan `MockQrisGateway` + Docker Compose (PostgreSQL + Redis + MinIO):
1. Publik membuka `/` tanpa login → melihat slide, card BantuJaga, dan rekap awal.
2. Membuka `/program/bantujaga` → memilih RSUD Abunawas Kendari, `qty = 2`, pesan penerima → klik *"Kirim 2 paket · Rp60.000"* → login Google (mock test user) → pesanan `PENDING` terbentuk.
3. Halaman `/bayar/{code}` menampilkan QRIS dengan nominal kode unik & countdown → simulasi callback HMAC `POST /api/v1/webhooks/qris` → polling HTMX otomatis berubah ke `PAID`.
4. Manajer (login + 2FA TOTP) membuka `/manager/antrean` → menjadwalkan 2 paket ke Bangsal X + Petugas Y → pesanan menjadi `ALLOCATED`.
5. Petugas memulai antar (`IN_TRANSIT`) → mengunggah bukti foto (simulasi offline retry 2× dengan `client_uuid` sama) → distribusi menjadi `HANDED_OVER`.
6. Manajer membuka `/manager/verifikasi` → melihat presigned URL foto → klik **Setujui** → distribusi `VERIFIED`, pesanan `DELIVERED`, job FCM push tercatat untuk Nasabah.
7. Nasabah membuka `/pesanan/{code}` → melihat linimasa 3 centang biru lengkap + foto bukti serah + nota.
8. Uji alur alternatif: **Serah Kurang** (`delivered_qty = 1` dari `2` → pesanan kembali `PAID` dengan sisa `1`) → Manajer ajukan **Refund** untuk `1` paket → Admin setujui + unggah bukti transfer → verifikasi tercatat di `audit_logs` & `finance.csv`.

## 4. Uji Lapangan & Gerbang Rilis Publik (Sprint 6)
- **Uji Lapangan RSUD**: Minimal 5 pengantaran simulasi langsung di RSUD Abunawas Kendari dengan kondisi sinyal lemah/mode pesawat saat mengambil foto bukti, lalu sinkronisasi otomatis saat kembali mendapat sinyal.
- **Gerbang Rilis Publik (Wajib 100% Terpenuhi)**:
  1. MoU tertulis dengan RSUD Abunawas Kendari ditandatangani.
  2. NIB CV perdagangan minuman & konfirmasi skema non-PUB Dinas Sosial selesai.
  3. Konfirmasi pembayaran QRIS otomatis (bukan manual murni) teruji di staging/sandbox.
  4. Seluruh skenario **QA-01 s.d. QA-10** lulus di CI GitHub Actions tanpa bug kritis/tinggi.
  5. Uji backup & restore PostgreSQL offsite berhasil dalam target RTO ≤ 4 jam.
  6. Halaman `/privasi`, `/syarat`, `/hapus-akun`, dan alur hapus akun di Android aktif serta lolos persyaratan Data Safety Google Play.
