# 04 · Design System & Spesifikasi UI/UX (Web Rust SSR + Android Compose)

> Seluruh detail visual dari **`Mockup_Android_AyoBantu.pdf`** telah ditranskripsikan ke dokumen ini. Sesi agent berikutnya **tidak perlu membaca file PDF mockup lagi**.

## 1. Design Tokens (Konsisten di Tailwind CSS & Android Material 3)

| Token | Hex | Tailwind Class | Compose `Color` | Penggunaan |
| :--- | :--- | :--- | :--- | :--- |
| `brand-navy` | `#0B3D91` | `bg-brand-navy` | `Color(0xFF0B3D91)` | Header utama hero/gelombang, latar atas kartu pesanan & bayar |
| `brand-navy-dark` | `#082B69` | `bg-brand-navy-dark` | `Color(0xFF082B69)` | Hover/pressed state navy & sidebar Dashboard Manager/Admin |
| `brand-blue` | `#1565C0` | `bg-brand-blue` | `Color(0xFF1565C0)` | Tombol lingkaran stepper `−`/`+`, badge centang linimasa, link aksi |
| `brand-yellow` | `#FACC3B` | `bg-brand-yellow` | `Color(0xFFFACC3B)` | Tombol CTA utama berbentuk pill (*Lanjutkan dengan Google*, *Kirim paket*, *Cek status*, *Kirim lagi*) |
| `brand-yellow-hover` | `#EAB926` | `bg-brand-yellow-hover` | `Color(0xFFEAB926)` | Hover/pressed state CTA kuning |
| `brand-surface` | `#F0F6FC` | `bg-brand-surface` | `Color(0xFFF0F6FC)` | Latar belakang utama halaman (biru es lembut) |
| `brand-card` | `#FFFFFF` | `bg-white` | `Color(0xFFFFFFFF)` | Kartu konten elevated (`rounded-2xl`, shadow halus `0 6px 20px rgba(11,61,145,0.06)`) |
| `text-primary` | `#111827` | `text-gray-900` | `Color(0xFF111827)` | Teks utama & label pada tombol kuning (kontras WCAG AAA) |
| `text-secondary` | `#4B5563` | `text-gray-600` | `Color(0xFF4B5563)` | Subjudul, caption, tanggal/jam WITA |
| `text-on-navy` | `#FFFFFF` | `text-white` | `Color(0xFFFFFFFF)` | Judul besar di atas header navy |
| `text-on-navy-muted` | `#BFDBFE` | `text-blue-200` | `Color(0xFFBFDBFE)` | Label kecil di atas header navy (`AyoBantu · BantuJaga`, `Total pembayaran`, `[Kode pesanan] · 2 paket`) |
| `bottle-body` | `#D9F3FF` | — | `Color(0xFFD9F3FF)` | Ilustrasi 3 botol air mineral (tengah lebih tinggi, tutup kuning `#F5B82E`, pita air `#6AD2F4` & `#0E63C9`) |
| `status-success` | `#15803D` | `text-green-700` | `Color(0xFF15803D)` | Status `PAID` / `DELIVERED` / `VERIFIED` |
| `status-warning` | `#B45309` | `text-amber-700` | `Color(0xFFB45309)` | Peringatan SLA > 5 hari, `PENDING` |
| `status-danger` | `#B91C1C` | `text-red-700` | `Color(0xFFB91C1C)` | Eskalasi SLA > 7 hari, `REJECTED`, `LATE_REVIEW`, `AMOUNT_MISMATCH` |

### Motif Visual Khas & Tipografi
- **Wave Header Divider**: Pembatas melengkung berbentuk gelombang air antara bagian atas `brand-navy` dan kanvas bawah `brand-surface` (gunakan inline SVG ringan `< 400 bytes` di Web dan Compose `Canvas`/`Path` di Android).
- **Radius**: CTA pill `9999px` (`rounded-full`, tinggi min `52dp` / `52px`), Kartu utama `20px` (`rounded-2xl`), Tombol stepper lingkaran `40px` × `40px`.
- **Font**: Sans-serif geometris bersih (`Plus Jakarta Sans` atau `Inter` di Web dengan `font-display: swap`; system `Roboto`/`Plus Jakarta Sans` di Android). Angka harga/countdown wajib memakai `tabular-nums` agar tidak bergeser saat hitung mundur.

---

## 2. Spesifikasi Layar Android Nasabah (Transkripsi 4 Layar Mockup + Beranda Publik)

Alur utama Nasabah (*target < 2 menit dari buka sampai bayar*):
`Beranda Publik → Detail & Pesan → Sign-In Gate Google (bila belum login) → Bayar QRIS → Lacak & Bukti → Riwayat`

### Layar A0 — Beranda Publik (Tanpa Login)
- Header navy dengan wave divider + branding `AyoBantu`.
- **Story Slider**: Slide horizontal (`story_slides` dengan `program_id IS NULL`), dapat digeser manual, **tidak auto-play** bila perangkat mengaktifkan *reduce motion*.
- **Rekap Publik**: 2 kartu metrik ringkas (*Paket Terjual* & *Paket Tersalurkan*).
- **Card Etalase Program**: Kartu `BantuJaga` (*Paket Air Penjaga Pasien · 3 botol × 1,5 L · Rp30.000*) → ketuk masuk ke **Layar A2**.

### Layar A1 — Sign-In Gate Google *(Mockup Halaman 1)*
- **Kapan tampil**: Saat pengguna belum login menekan tombol CTA *"Kirim X paket · Rp..."* pada Layar A2, atau saat membuka menu Riwayat/Akun.
- **Visual**:
  - Bagian atas `brand-navy` + ilustrasi 3 botol air mineral + judul putih bold: **"Seteguk segar untuk yang setia menjaga"**.
  - Wave divider → kanvas `brand-surface`.
  - Deskripsi: *"Kirim 3 botol air mineral 1,5 L langsung ke bangsal RSUD."*
  - Tombol CTA pill kuning: **"Lanjutkan dengan Google"** (memicu Android Credential Manager).
  - Teks hukum bawah: *"Dengan masuk, Anda menyetujui syarat layanan dan kebijakan privasi."* (link aktif ke `/syarat` & `/privasi`).

### Layar A2 — Pemesanan Paket *(Mockup Halaman 2)*
- **Visual**:
  - Header `brand-navy`: label kecil `AyoBantu · BantuJaga`, ilustrasi 3 botol, judul **"Paket Air Penjaga Pasien"**, wave divider.
  - **Kartu 1 (Info Paket)**: `3 botol × 1,5 L` (kiri) · `Rp30.000` bold (kanan).
  - **Kartu 2 (Tujuan RS)**: label kecil `Antar ke`, nilai terpilih (default `[RSUD Abunawas Kendari]` atau `Di mana saja dibutuhkan`), tombol aksi `Ubah` (membuka bottom sheet daftar RS aktif + opsi *"Di mana saja dibutuhkan"*).
  - **Kartu 3 (Jumlah Paket)**: label `Jumlah paket`, stepper tombol lingkaran biru `−` | angka bold (default `1` atau `2`) | `+` (minimum `1`).
  - **Opsi Tambahan F3 (Collapsible/Ringkas agar tetap 1 layar)**: Checkbox *"Sembunyikan nama pengirim"* (`is_anonymous`) & input opsional *"Pesan untuk penerima"* (`recipient_message`, maks 280 karakter).
  - **Tombol CTA Bawah Pill Kuning**: **"Kirim {qty} paket · {formatRupiah(total)}"** (contoh: `Kirim 2 paket · Rp60.000`).

### Layar A3 — Pembayaran QRIS *(Mockup Halaman 3)*
- **Visual**:
  - Header `brand-navy`: label kecil `Total pembayaran`, nominal besar bold (contoh **`Rp59.863`** saat memakai kode unik, lengkap dengan catatan kecil *"Termasuk kode unik -Rp137 untuk verifikasi otomatis"*), hitung mundur tabular **`Selesaikan dalam 14:59`**, wave divider.
  - **Kartu QR**: QR code besar beresolusi tajam dari `qr_string`, caption *"Pindai dengan aplikasi bank atau e-wallet"* + tombol kecil *Simpan/Unduh QR*.
  - **Tombol CTA Pill Kuning**: **"Cek status pembayaran"** (selalu memanggil `GET /api/v1/orders/{code}/payment-status` dari server!).
  - **Tombol Sekunder Putih**: *Disembunyikan di MVP* selama `PAYMENT_VA_ENABLED=false` (sesuai rekonsiliasi Tech Spec v0.2).

### Layar A4 — Pelacakan & Bukti Serah *(Mockup Halaman 4)*
- **Visual**:
  - Header `brand-navy`: label `[Kode pesanan] · 2 paket`, judul dinamis (contoh saat selesai: **"Air Anda sudah sampai!"**; saat `PAID`: *"Pembayaran diterima"*; saat `ALLOCATED`: *"Sedang dijadwalkan ke bangsal"*), nama RS `[RSUD Abunawas Kendari]`, wave divider.
  - **Kartu Linimasa (3 langkah ber-badge centang biru `#1565C0`)**:
    1. **Dibayar** — `[Tanggal, jam WITA]`
    2. **Dijadwalkan** — `[Nama bangsal]`
    3. **Diserahkan** — `Diterima [nama petugas bangsal]`
  - **Kartu Bukti Serah**: Menampilkan foto serah terima dari presigned URL privat (atau placeholder botol air saat belum selesai) dengan caption *"Foto serah terima (tanpa wajah pasien)"*.
  - **Tombol CTA Pill Kuning**: **"Kirim lagi"** (langsung membuka Layar A2).

### Layar A5 — Riwayat & Akun
- Daftar pesanan nasabah (cursor pagination) + akses nota transaksi.
- Menu Akun: info profil Google, tombol **Keluar** (hapus FCM token), dan tombol **Hapus Akun** (konfirmasi ganda, memanggil `DELETE /api/v1/me` — wajib Play Store).

---

## 3. Spesifikasi Layar Android Petugas Antar (`courier`)
1. **Tugas Hari Ini**: Daftar pengantaran `SCHEDULED` / `IN_TRANSIT` / `REJECTED` yang di-cache di Room + indikator status sinkronisasi offline (*"Tersinkron"* / *"Menunggu sinyal: N bukti"*).
2. **Detail Tugas**: Nama RS, nama bangsal, jam jadwal (WITA), jumlah total paket yang harus diantar, daftar pesan penerima yang `APPROVED` (tanpa identitas pasien), tombol **"Mulai Antar"** (`SCHEDULED → IN_TRANSIT`).
3. **Layar Unggah Bukti (Offline-First)**:
   - Banner kuning/biru mencolok sebelum memotret: **"Perhatian: Foto serah terima TANPA wajah pasien."**
   - Tombol **Ambil Foto** (CameraX langsung, tanpa opsi galeri; kompres ≤ 500 KB, hapus EXIF).
   - Input `Jumlah diserahkan` (default = total alokasi, bisa lebih kecil bila serah kurang) & `Nama petugas bangsal penerima`.
   - Tombol **Kirim Bukti** → simpan ke Room dengan `client_uuid` + enqueue WorkManager → langsung tampil feedback *"Tersimpan & sedang dikirim"* walau sinyal lemah.

---

## 4. Spesifikasi Web Publik (Rust `Askama + HTMX + Tailwind`)

| Halaman | Konten & Interaksi Kunci |
| :--- | :--- |
| `/` | Story slider (geser manual/keyboard, hormati `prefers-reduced-motion`), card etalase `programs` aktif, rekap publik paket terjual & tersalurkan. Akses tanpa login. |
| `/program/{slug}` | Detail program, paket 3 botol × 1,5 L (Rp30.000), form pemesanan (identik dengan Layar A2: pilih RS / *"di mana saja"*, stepper qty, opsi anonim & pesan). Jika belum login saat submit → redirect ke `/login?next=...`. |
| `/bayar/{code}` | QRIS SVG/PNG di-render server, nominal (termasuk info kode unik), countdown 15 menit, polling otomatis HTMX `every 5s` + tombol *"Cek status pembayaran"*. |
| `/pesanan`, `/pesanan/{code}` | Riwayat pesanan nasabah, nota cetak/HTML, linimasa 3 tahap, dan foto bukti serah (presigned URL). |
| `/privasi`, `/syarat`, `/hapus-akun` | Halaman legal & formulir penghapusan akun web (wajib untuk rilis Google Play Store & kepatuhan UU PDP). |

---

## 5. Spesifikasi Dashboard Manager (`/manager/*`) & Admin (`/admin/*`)

Layout desktop-first responsif dengan sidebar `brand-navy-dark` (`#082B69`) dan konten utama `brand-surface`. Semua tabel menggunakan partial HTMX + cursor pagination.

### 7 Menu Dashboard Manager (Pelaksana Operasional)
1. **Hari Ini (`/manager`)**: 5 kartu KPI yang dapat diklik langsung ke daftar terfilter: *Paket Dibayar*, *Belum Dijadwalkan*, *Dalam Antar*, *Menunggu Verifikasi*, *Mendekati/Lewat SLA* (merah untuk >7 hari & bayar terlambat ditaruh paling atas!). Blok status antar diperbarui otomatis setiap 30 detik (`hx-trigger="every 30s"`).
2. **Antrean (`/manager/antrean`)**: Tabel pesanan `PAID` urut FIFO paling lama (`paid_at ASC`), filter RS / *"di mana saja"*, checkbox multi-pilih → tombol **"Buat Jadwal"** (pilih bangsal, petugas, jam WITA; server validasi kuota harian RS secara atomik).
3. **Jadwal (`/manager/jadwal`)**: Tampilan kalender/harian per RS dan bangsal lengkap dengan progress bar **sisa kuota harian** (`terjadwal / daily_quota`). Aksi: tetapkan/ubah petugas, ubah jam, atau batalkan jadwal.
4. **Petugas (`/manager/petugas`)**: Tabel petugas di cakupan `user_hospitals` menampilkan beban tugas aktif hari ini, jumlah selesai, dan jumlah bukti ditolak + aksi cepat *Alihkan Tugas*.
5. **Verifikasi (`/manager/verifikasi`)**: Antrean bukti `PENDING` menampilkan foto (presigned URL), waktu ambil (WITA), jumlah diserahkan vs target, nama petugas bangsal, dan nama pengantar. Aksi: **Setujui** atau **Tolak** (wajib isi `reject_reason`). Tombol nonaktif otomatis bila `uploaded_by == current_user.id`.
6. **Kendala (`/manager/kendala`)**: Tab terpisah untuk (a) *Serah Kurang*, (b) *Lewat SLA (>5d / >7d)*, (c) *Bayar Terlambat (`LATE_REVIEW`)* & mutasi tak cocok (`UNMATCHED`), serta (d) *Verifikasi Pembayaran Manual (cadangan)*. Aksi: jadwalkan ulang, verifikasi mutasi, atau **Ajukan Refund**.
7. **Laporan (`/manager/laporan`)**: Ringkasan paket tersalurkan per RS/bangsal, persentase ketepatan SLA ≤ 7 hari, dan tombol **Ekspor CSV**.

### Menu Tambahan Dashboard Admin (`/admin/*`)
- **Master Data**: CRUD `programs` (campaign), `story_slides`, `packages`, `hospitals` (termasuk `daily_quota`), `wards`.
- **Pengguna & Peran**: Kelola role (`customer`/`courier`/`manager`/`admin`), tetapkan `user_hospitals`, lihat status 2FA.
- **Keuangan**: Persetujuan **Refund** (unggah bukti transfer manual), pencatatan **Biaya (`expenses`)** per program, ekspor CSV `orders`/`distributions`/`finance`.
- **Audit Log**: Tabel read-only `audit_logs` dengan diff ringkas `before`/`after`.
