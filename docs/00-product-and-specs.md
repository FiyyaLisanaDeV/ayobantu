# 00 · Produk, Spesifikasi & Aturan Legal — AyoBantu: BantuJaga

> Dokumen ini mengonsolidasikan **PRD & ERD v0.1**, **Technical Spec & Rencana Proyek v0.2**, **Mockup Android**, serta **keputusan arsitektur Full-Rust (Backend & Web)** menjadi satu *Single Source of Truth* untuk seluruh sesi implementasi.

## 1. Ringkasan Produk
- **Nama Platform**: **AyoBantu** (lini pertama: **BantuJaga**).
- **Produk MVP**: Paket air mineral kemasan (**3 botol × 1,5 L**) seharga **Rp30.000** per paket, dibeli oleh **Nasabah** untuk diantar langsung ke penjaga pasien di bangsal RSUD.
- **Lokasi Pilot**: **RSUD Abunawas Kendari** (zona waktu tampilan: **WITA / `Asia/Makassar`**).
- **Model Bisnis & Legalitas**: Transaksi diposisikan tegas sebagai **jual-beli barang fisik** (harga tetap, barang jelas, ada nota, dan uang kembali/refund bila tidak terkirim). Dijalankan di bawah badan usaha CV dengan NIB perdagangan minuman. Penjaga pasien adalah penerima manfaat dan tidak membutuhkan akun.

## 2. Tujuan, Metrik & Target Non-Fungsional

| Kategori | Metrik | Target |
| :--- | :--- | :--- |
| Konversi | Waktu dari buka aplikasi/web sampai bayar | **< 2 menit** |
| Operasional | Paket tersalurkan ≤ 7 hari setelah dibayar | **≥ 95%** |
| Transparansi | Distribusi memiliki bukti foto & nama penerima | **100%** |
| Retensi | Nasabah membeli ulang dalam 3 bulan | **≥ 25%** |
| Performa API | Respons API p95 (Rust Axum) | **< 50 ms** *(target minimum spec: < 500 ms)* |
| Performa Web | TTFB SSR < 15 ms, payload halaman publik | **< 30 KB** (gzipped, ramah sinyal 3G/4G RSUD) |
| Reliabilitas | Uptime layanan produksi | **≥ 99,5%** |
| Kompatibilitas | Android minimum | **Android 8.0 (API 26)** |

## 3. Ruang Lingkup MVP vs Di Luar MVP

| Permukaan | Pengguna | Cakupan MVP |
| :--- | :--- | :--- |
| **Android (Kotlin Compose)** | Nasabah, Petugas antar | Satu APK dengan navigasi berbasis peran: Beranda publik, katalog, pesan, login Google, bayar QRIS, lacak & bukti, riwayat, hapus akun; plus mode Petugas offline-first (Room + WorkManager + CameraX) & FCM push. |
| **Web Publik (Rust SSR)** | Publik, Nasabah | Beranda (story slider + campaign card + rekap), detail program & form pesan, halaman bayar QRIS + hitung mundur + polling, riwayat & pelacakan pesanan, halaman `/privasi`, `/syarat`, `/hapus-akun`. |
| **Dashboard Manager (Rust SSR)** | Manajer pelaksana | 7 menu operasional harian: Hari Ini, Antrean (FIFO), Jadwal (per RS/bangsal & sisa kuota), Petugas, Verifikasi bukti, Kendala (serah kurang, SLA, bayar terlambat), Laporan CSV + auto-refresh 30 detik. |
| **Dashboard Admin (Rust SSR)** | Admin | Seluruh kemampuan Manajer + CRUD master data (campaign/program, paket, RS, bangsal, slide cerita, pengguna & peran), persetujuan refund, pencatatan biaya (`expenses`), audit log. |
| **REST API `/api/v1` (Rust Axum)** | Android & Webhook | Satu sumber aturan bisnis bersama Web SSR, OpenAPI otomatis via `utoipa`. |

**Di luar MVP (JANGAN bangun di fase ini)**: iOS, langganan berulang, pembelian korporat/B2B, program selain BantuJaga (skema `programs` siap multi-program, tapi konten MVP hanya BantuJaga), marketplace, optimasi rute kurir otomatis, manajemen stok gudang.

## 4. Fitur Fungsional MVP (F1–F9 + Operasional)

| ID | Fitur | Kriteria Penerimaan Kunci |
| :--- | :--- | :--- |
| **F1** | Login Google | Verifikasi ID token Google di server; akun dibuat otomatis saat login pertama dengan peran default `customer`. |
| **F2** | Katalog Produk | Tampil isi paket (3 botol × 1,5 L), harga Rp30.000, jumlah paket tersalurkan; publik tanpa login. |
| **F3** | Pemesanan | Minimal 1 paket; pilih RS atau *"di mana saja dibutuhkan"* (`hospital_id = NULL`); total dihitung di server; opsi `is_anonymous` & `recipient_message` (dimoderasi sebelum diteruskan); header `Idempotency-Key`. |
| **F4** | Pembayaran QRIS | Sistem QRIS sendiri di balik trait `PaymentGateway`; kedaluwarsa 15 menit; kode unik Rp1–999 (unik di antara `PENDING` + cooldown 24j); webhook HMAC-SHA256 & idempoten; job rekonsiliasi 10 menit. |
| **F5** | Riwayat & Pelacakan | Linimasa status pesanan (`Dibayar → Dijadwalkan → Diserahkan`), nota transaksi, dan foto bukti serah (presigned URL privat). |
| **F6** | Pengantaran & Alokasi | Penjadwalan FIFO oleh Manajer; total alokasi aktif ≤ `orders.qty` (`SELECT ... FOR UPDATE`); total paket per RS/hari ≤ `hospitals.daily_quota`. |
| **F7** | Bukti Serah | Foto langsung kamera (bukan galeri, ≤ 500 KB, EXIF dihapus, banner *"tanpa wajah pasien"*), waktu, `delivered_qty`, nama petugas bangsal; sinkronisasi offline `client_uuid`. |
| **F8** | Dashboard Manager & Admin | Operasional harian 7 menu Manajer + CRUD master data, refund (ajukan → setujui), biaya, audit log, dan ekspor CSV Admin. |
| **F9** | Rekap Publik | Total paket terjual dan paket tersalurkan di beranda tanpa login. |

## 5. Matriks Peran & Hak Akses (5 Peran)

| Aksi | `public` | `customer` | `courier` | `manager` | `admin` |
| :--- | :---: | :---: | :---: | :---: | :---: |
| Lihat campaign, cerita, rekap | Ya | Ya | Ya | Ya | Ya |
| Pesan dan bayar (milik sendiri) | – | Ya | Ya | Ya | Ya |
| Lihat tugas antar sendiri & unggah bukti | – | – | Ya | – | – |
| Jadwalkan, alokasi, tugaskan petugas | – | – | – | Ya *(per RS)* | Ya |
| Verifikasi / tolak bukti serah | – | – | – | Ya *(per RS)* | Ya |
| Ajukan refund (qty belum diserahkan) | – | – | – | Ya | Ya |
| Setujui refund & unggah bukti transfer | – | – | – | – | Ya |
| CRUD master data, konten, pengguna, biaya, audit log | – | – | – | – | Ya |

**Aturan RBAC Wajib**:
1. Manajer dibatasi pada RS yang terdaftar di `user_hospitals`.
2. **Anti-Self-Verification**: Petugas (`courier`) dilarang memverifikasi bukti yang diunggahnya sendiri meskipun suatu saat punya hak ganda.
3. **2FA TOTP Wajib**: Akun `manager` dan `admin` wajib mengaktifkan 2FA sebelum dapat mengakses `/manager/*`, `/admin/*`, atau endpoint API terkait.
4. **Isolasi Kepemilikan (Anti-IDOR)**: `customer` hanya dapat mengakses pesanan dan nota miliknya sendiri (`orders.user_id == auth.user_id`).

## 6. Resolusi Konflik Antar Dokumen Sumber

| Topik | Sumber Berbeda | Keputusan Final (Single Source of Truth) |
| :--- | :--- | :--- |
| Stack Backend & Web | PRD/Tech Spec: Laravel + Next.js | **Full-Rust Cargo Workspace**: `Axum` + `SQLx` PostgreSQL + `Askama` SSR + `HTMX` + `Tailwind CSS` + `utoipa` OpenAPI + `Tokio` Worker. Android tetap Kotlin Compose. |
| Virtual Account | PRD & Mockup p.3 sebut VA; Tech Spec fokus QRIS sendiri | **QRIS sendiri** adalah metode utama MVP. Tombol VA disembunyikan di balik feature flag `PAYMENT_VA_ENABLED=false`. |
| Alur Login Awal | Mockup p.1 tampilkan layar Login; PRD & Tech Spec minta Beranda publik | **Guest-First**: Beranda & detail program dapat dilihat tanpa login. Layar *"Lanjutkan dengan Google"* tampil sebagai *sign-in gate* saat checkout/pembayaran atau dari menu Akun. |
| Jumlah Peran | PRD sebut 4 peran; Tech Spec tambah Manajer | **5 Peran**: `public`, `customer`, `courier`, `manager` (scoped `user_hospitals`), `admin`. |
| Nama Tabel Campaign | Istilah produk: "campaign" | Nama tabel & identifier kode resmi: **`programs`** (selaras ERD & Tech Spec §3). |

## 7. Panduan Copywriting Legal (Anti-PUB & UU PDP)
- **Kata Terlarang di UI/API/Notifikasi/Strings**: Dilarang memakai istilah penggalangan dana sosial (kata *"donasi"*, *"sumbangan"*, *"berdonasi"*, *"sedekah"*, *"nominal bebas"*).
- **Istilah Resmi yang Dianjurkan**: *"Paket Air Penjaga Pasien"*, *"Pesan / Kirim paket"*, *"Nasabah"*, *"Nota pembayaran"*, *"Paket tersalurkan"*, *"Pengembalian dana (refund)"*.
- **Privasi Pasien**: Jangan pernah meminta atau menyimpan nama pasien, nomor rekam medis, diagnosis, atau nomor kamar/tempat tidur pasien. Cukup sampai level **nama bangsal** dan **nama petugas bangsal** yang menerima paket.
