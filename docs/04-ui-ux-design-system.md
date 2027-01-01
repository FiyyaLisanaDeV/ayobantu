# 04 · Design System & Spesifikasi UI/UX (Web Rust SSR + Dashboard Manager/Admin + Android Compose)

> Seluruh detail visual dari **`Mockup_Android_AyoBantu.pdf`** telah ditranskripsikan presisi ke dokumen ini dan diselaraskan dengan standar **Modern Web Guidance** (`color`, `dark-mode`, `dialog`, `light-dismiss-a-dialog`, `cross-document-transitions`, `brand-consistent-forms`, `validate-input-after-interaction`).

## 1. Design Tokens — Light-First Mockup + Adaptive Dark Mode

Identitas utama AyoBantu adalah **Light-First** persis Mockup PDF (Deep Navy segar + Ice Surface + Pill Yellow). Seluruh permukaan web (`Web Publik`, `Dashboard Manager`, `Dashboard Admin`) menggunakan CSS custom properties `--ab-*` dengan `color-scheme: light dark` dan `light-dark()` (+ fallback `@media (prefers-color-scheme: dark)` serta `@media (forced-colors: active)`).

| Token CSS | Light (Exact Board 11) | Adaptive Dark | Tailwind Class | Penggunaan |
| :--- | :---: | :---: | :--- | :--- |
| `--ab-navy` | `#08347F` | `#062359` | `bg-brand-navy` | Header hero gelombang, sidebar Admin (`220px`) & branding |
| `--ab-navy-dark` | `#062863` | `#04173B` | `bg-brand-navy-dark` | Hover/pressed state navy |
| `--ab-blue` | `#0B63CE` | `#4A9AF5` | `bg-brand-blue` | Stepper `−`/`+`, badge centang linimasa, tombol aksi sekunder, `accent-color` |
| `--ab-cyan` | `#7FE3F0` | `#7FE3F0` | `bg-brand-cyan` | Pita ombak botol (`#CFF4FA` badan botol) & aksen segar |
| `--ab-yellow` | `#FFC93C` | `#FFC93C` | `bg-brand-yellow` | **Aturan Board 11**: Hanya untuk aksi utama & active nav pill (teks `#0F1F33`) |
| `--ab-yellow-hover` | `#F2BA26` | `#FFD666` | `bg-brand-yellow-hover` | Hover/pressed state CTA pill kuning |
| `--ab-surface` | `#EEF7FF` | `#0A1526` | `bg-brand-surface` | Kanvas halaman utama Web & Admin |
| `--ab-card` | `#FFFFFF` | `#12223B` | `bg-brand-card` | Kartu konten elevated (`rounded-[24px]`) |
| `--ab-tint` | `#DCEEFF` | `#183259` | `bg-brand-tint` | Kotak *Bukti serah*, badge status teks, & blok alur |
| `--ab-divider` | `#DCE8F5` | `rgba(148,163,184,0.22)` | `border-ab-divider` | Garis pemisah tabel halus |
| `--ab-ink` | `#0F1F33` | `#F1F5F9` | `text-ab-ink` | Teks utama (`Plus Jakarta Sans 400/600/800`) |
| `--ab-muted` | `#4A5A70` | `#94A3B8` | `text-ab-muted` | Subjudul, tanggal/jam WITA, caption (`#8291A6` untuk placeholder) |
| `--ab-shadow-card` | `0 8px 24px rgba(8,52,127,0.10)` | `0 12px 28px rgba(0,0,0,0.40)` | `shadow-mockup-card` | Bayangan biru lembut resmi Board 11 |

### Geometri, Ilustrasi & Motif Visual Khas Mockup
- **Aset SVG Resmi (`crates/web/static/icons/`)**:
  - `bottles-3.svg`: 3 botol air mineral dengan bahu melengkung halus, botol tengah lebih tinggi, tutup kuning `#F5BE2E`, pita ombak biru `#1063C7` di atas cyan `#7CD9F7`, dan kilau putih vertikal di sisi kiri.
  - `bottle-1.svg`: 1 botol air mineral untuk placeholder kartu **Bukti serah**.
  - `wave-divider.svg`: Gelombang organik 2 puncak lembut yang menyambung mulus antara `--ab-navy` dan `--ab-surface`.
- **Proporsi Ruang Napas**:
  - Halaman 1 (Login/Onboarding): Header navy ~56–60% tinggi layar.
  - Halaman 2 (Pemesanan): Header navy ~42% tinggi layar, 3 kartu `rounded-[24px]` terpisah rapi.
  - Halaman 3 & 4 (QRIS & Pelacakan): Header navy ~25–27% tinggi layar, fokus pada nominal raksasa (`44px–48px` rata kiri) atau status pengiriman.
- **Radius & Sentuhan**: Tombol CTA pill `rounded-full` tinggi min `56px` (`52dp` Android); kartu utama `24px` (`rounded-[24px]`); tombol stepper lingkaran `44px × 44px` (target sentuh WCAG).
- **Tipografi**: `Plus Jakarta Sans` / `Inter` / system sans-serif; angka nominal dan countdown wajib `font-variant-numeric: tabular-nums`.

---

## 2. Standar Modern Web Guidance Wajib di `crates/web`

1. **Color Scheme & Forced Colors**:
   - `<meta name="color-scheme" content="light dark">` di `<head>` base layout Askama untuk mencegah FOUC.
   - Jangan gunakan warna saja untuk status (`PAID`, `PENDING`, `SLA`, error) — wajib sertakan ikon/label teks (WCAG 1.4.1).
   - Sertakan `@media (forced-colors: active)` dengan `border: 1px solid CanvasText` pada kartu & tombol karena `box-shadow` dihapus di High Contrast Mode.
2. **Native `<dialog>` untuk Bottom Sheet & Modal**:
   - Pemilih RSUD (*"Ubah"*), modal Login Google, modal *Buat Jadwal* Manager, dan modal *CRUD / Persetujuan Refund* Admin wajib memakai native `<dialog closedby="any" aria-labelledby="...">` dibuka dengan `showModal()` (tanpa `role="dialog"` atau `aria-modal` manual).
   - Cegah scroll latar belakang menggunakan `overscroll-behavior: contain` pada `dialog:modal` dan `dialog::backdrop` (`overflow: hidden` hanya pada `dialog::backdrop`, **bukan** pada `body`).
   - Sertakan fallback JS *light-dismiss* (`!('closedBy' in HTMLDialogElement.prototype)`) untuk Safari.
3. **Cross-Document View Transitions (MPA SSR)**:
   - Aktifkan `@view-transition { navigation: auto; }` di dalam `@media (prefers-reduced-motion: no-preference)` sehingga navigasi antar halaman Askama terasa sehalus aplikasi mobile tanpa SPA framework.
4. **Form Aksesibel & Validasi Tertunda**:
   - Gunakan `accent-color: var(--ab-blue)` (+ fallback `@supports not`) untuk checkbox/radio/progress.
   - Gunakan `:user-invalid` & `:user-valid` (dengan fallback `.user-invalid-fallback` dan sinkronisasi `aria-invalid` / `aria-describedby`) agar error form hanya muncul setelah pengguna selesai berinteraksi.

---

## 3. Spesifikasi Layar Android Nasabah (4 Layar Mockup + Beranda Publik)

Alur utama Nasabah (*target < 2 menit dari buka sampai bayar*):
`Beranda Publik (A0) → Detail & Pesan (A2) → Sign-In Gate Google (A1, bila guest) → Bayar QRIS (A3) → Lacak & Bukti (A4) → Riwayat (A5)`

- **A0 · Beranda Publik (Tanpa Login)**: Header navy + wave divider + story slider (respek *reduce motion*) + rekap publik (*Paket Terjual* & *Tersalurkan*) + card BantuJaga (`Rp30.000`).
- **A1 · Sign-In Gate Google *(Mockup Halaman 1)***: Header navy ~58% + `bottles-3` + **"Seteguk segar untuk yang setia menjaga"** + wave + *"Kirim 3 botol air mineral 1,5 L langsung ke bangsal RSUD."* + tombol pill kuning **"Lanjutkan dengan Google"** + teks syarat & privasi.
- **A2 · Pemesanan Paket *(Mockup Halaman 2)***: Header navy ~42% + `AyoBantu · BantuJaga` + `bottles-3` + **"Paket Air Penjaga Pasien"** + wave + 3 kartu `rounded-[24px]`: (1) `3 botol × 1,5 L` | `Rp30.000`, (2) `Antar ke` / `[Nama RSUD]` | `Ubah` (bottom sheet daftar RS + *"Di mana saja dibutuhkan"*), (3) `Jumlah paket` | `− 2 +` + opsi ringkas `is_anonymous` & `recipient_message` + tombol pill kuning **"Kirim {qty} paket · Rp{total}"**.
- **A3 · Pembayaran QRIS *(Mockup Halaman 3)***: Header navy ~26% + `Total pembayaran` + nominal raksasa rata kiri (**`Rp60.137`** = `Subtotal Rp60.000 + Kode unik verifikasi Rp137`) + tombol **"Salin Nominal"** + `Selesaikan dalam 14:59` + wave + kartu QR putih besar `rounded-[24px]` + tombol **"Simpan Gambar QRIS (PNG)"** *(untuk skenario 1 HP via Scan dari Galeri)* + *"Pindai dengan aplikasi bank atau e-wallet"* + tombol pill kuning **"Cek status pembayaran"** (selalu fetch dari server; auto-update instan via SSE + polling 5 dtk) + tombol sekunder **"Saya Sudah Bayar, Bantu Cek"** (+ tautan WA CS bila > 2 m; **hanya flag cek, bukan `PAID`**) + tombol pill putih *"Pilih virtual account"* (tersembunyi di MVP saat `PAYMENT_VA_ENABLED=false`).
- **A4 · Pelacakan & Bukti Serah *(Mockup Halaman 4)***: Header navy ~26% + `[Kode pesanan] · 2 paket` + **"Air Anda sudah sampai!"** + `[Nama RSUD]` + wave + Kartu Linimasa 3 centang biru `#1063C7` (*Dibayar*, *Dijadwalkan*, *Diserahkan*) + Kartu **Bukti serah** (kanvas `#DFF0FF` + foto presigned URL atau `bottle-1` + *"Foto serah terima (tanpa wajah pasien)"*) + tombol pill kuning **"Kirim lagi"**.
- **A5 · Riwayat & Akun**: Riwayat pesanan + nota + Keluar (hapus FCM token) + **Hapus Akun** (`DELETE /api/v1/me` — wajib Play Store).

---

## 4. Spesifikasi Layar Android Petugas Antar (`courier`)
1. **Tugas Hari Ini**: Header navy + wave + daftar tugas Room-cached + badge status sinkronisasi offline (*"Tersinkron"* / *"N bukti menunggu sinyal"*).
2. **Detail Tugas**: RS, bangsal, jam WITA, total paket, pesan penerima yang `APPROVED`, tombol pill kuning **"Mulai Antar"**.
3. **Kamera Bukti (Offline-First)**: Banner mencolok **"Tanpa wajah pasien"** → CameraX langsung (tanpa galeri, kompres ≤ 500 KB, strip EXIF) → input jumlah & nama petugas bangsal → simpan Room (`client_uuid`) + enqueue WorkManager.

---

## 5. Spesifikasi Web Publik, Dashboard Manager & Dashboard Admin (`crates/web`)

Seluruh permukaan Web (termasuk **Dashboard Manager** dan **Dashboard Admin**) memakai bahasa visual terpadu Mockup PDF:
- **Sidebar & Top Header**: `brand-navy-dark` (`#08286B`) dengan aksen gelombang halus (`wave-divider`) pada banner ringkasan, badge 2FA aktif, dan indikator cakupan RS (`user_hospitals`).
- **Kartu & Tabel**: Kartu putih `rounded-[24px]` (`--ab-card`) dengan *soft blue-tinted shadow* di atas kanvas Ice Surface (`--ab-surface`), aksi primer memakai **pill kuning `#FCCB38`**, aksi sekunder memakai **pill biru `#1063C7`** atau putih bersih.
- **Modal CRUD & Konfirmasi**: Seluruh form tambah/edit master data, *Buat Jadwal*, *Tolak Bukti*, dan *Setujui Refund + Upload Bukti Transfer* menggunakan native `<dialog closedby="any">` + HTMX swap + validasi `:user-invalid`.

### 8 Menu Dashboard Manager (`/manager/*`)
1. **Hari Ini (`/manager`)**: 5 kartu KPI klikable (*Dibayar*, *Belum Jadwal*, *Dalam Antar*, *Menunggu Verifikasi*, *SLA/Kendala*) + status live Relay HP Merchant + `hx-trigger="every 30s"`.
2. **Pembayaran & Rekonsiliasi (`/manager/payments`)**: Banner status live Relay QRIS (*Aktif* / *Offline > 5m*) + **5 tab pemilahan**: (1) *Perlu Tindakan* (`Dilaporkan Nasabah`, `LATE_REVIEW`, `UNMATCHED`, `AMOUNT_MISMATCH`), (2) *Menunggu Bayar (`PENDING`)*, (3) *Lunas (`PAID` — filter Otomatis vs Manual)*, (4) *Kedaluwarsa (`EXPIRED`)*, dan (5) *Rekonsiliasi Harian* (`Subtotal + Kode Unik = Total Uang Masuk`). Seluruh aksi wajib 2FA + RRN + `audit_logs`.
3. **Antrean (`/manager/antrean`)**: Tabel pesanan `PAID` urut FIFO (`paid_at ASC`), multi-pilih → modal `<dialog>` **"Buat Jadwal"** (pilih bangsal, petugas, jam WITA; cek `daily_quota`).
4. **Jadwal (`/manager/jadwal`)**: Kalender harian per RS/bangsal + progress bar sisa `daily_quota` + ubah petugas/jam/batalkan.
5. **Petugas (`/manager/petugas`)**: Beban tugas aktif, selesai, ditolak + aksi *Alihkan Tugas*.
6. **Verifikasi (`/manager/verifikasi`)**: Foto presigned URL, metadata WITA, Setujui / Tolak dengan alasan (tombol nonaktif otomatis bila `uploaded_by == current_user.id`).
7. **Kendala (`/manager/kendala`)**: Tab *Serah Kurang*, *SLA >5d/>7d*, *Bayar Terlambat (`LATE_REVIEW` & `UNMATCHED`)*, *Verifikasi Manual Cadangan*, dan *Ajukan Refund*.
8. **Laporan (`/manager/laporan`)**: Paket tersalurkan per RS/bangsal, ketepatan SLA ≤ 7 hari, ekspor CSV.

### Menu Lengkap Dashboard Admin (`/admin/*`) — Bahasa Visual Terpadu Board 7–11
Sidebar `220px` `#08347F`, active pill `#FFC93C` teks `#0F1F33` (`border-radius: 14px`), status selalu berupa teks:
1. **Ringkasan (`/admin`)**: 4 KPI (*Dibayar hari ini*, *Menunggu jadwal*, *Bukti perlu dicek*, *Permintaan khusus baru*) + tabel tindakan cepat (*Jadwalkan*, *Verifikasi*, *Buat penawaran*).
2. **Pembayaran & Rekonsiliasi (`/admin/payments`)**: Console 5-tab pemilahan pembayaran & rekonsiliasi harian (`reconciliation.csv`, cocok s/d Rp1 dengan mutasi GoPay Merchant/bank).
3. **Pengantaran — Kanban 4 Kolom (`/admin/pengantaran` & `/manager/pengantaran`)**: Kolom `Dibayar` (*Tugaskan*), `Dijadwalkan` (*Lihat*), `Diantar` (*Hubungi*), `Perlu verifikasi` (*Setujui bukti*).
4. **Permintaan Khusus — Split-View (`/admin/custom-requests`)**: Daftar kiri (`Baru`, `Ditawarkan`, `Disetujui`, `Ditolak`, `Kedaluwarsa`) + panel kanan *Buat penawaran* (*Harga paket*, *Biaya antar*, *Estimasi HPP*, *Berlaku sampai*, *Kirim penawaran*, *Tolak dengan alasan*).
5. **Produk, Paket & Konten (`/admin/programs`, `/admin/packages`, `/admin/slides`)**: Tabel paket lengkap dengan kolom *Harga Jual*, *Modal (HPP)*, *Margin/Paket (Rp & %)*, *Stok harian*, dan *Status* (`Aktif`/`Draf`) via `<dialog>` modal HTMX.
6. **Laporan Keuangan, Modal & Margin (`/admin/finance`)**: 4 kartu KPI (*Pendapatan Bersih*, *Total Modal Barang/HPP*, *Laba Bersih & Margin %*, *Saldo Kas/Modal Kerja*), rincian **Laba Rugi (P&L)** integer Rupiah, **Kalkulator/Tabel Unit Economics** per paket (peringatan bila margin < 15%), serta modal `<dialog>` **Catat Suntikan/Penarikan Modal & Biaya**.
7. **History Transaksi (`/admin/finance/transactions`)**: Ledger *append-only* `financial_transactions` dengan filter `Masuk`/`Keluar`/tipe, pencarian kode, **saldo kas berjalan** (`tabular-nums`), dan ekspor `transactions.csv` & `pnl.csv`.
8. **Rumah Sakit, Pengguna & 2FA (`/admin/hospitals`, `/admin/wards`, `/admin/users`)**: Kelola `daily_quota`, bangsal, peran RBAC, `user_hospitals`, status 2FA TOTP, persetujuan **Refund** (`/admin/refunds`), **Biaya** (`/admin/expenses`), dan **Audit Log** (`/admin/audit-logs`).
