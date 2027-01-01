# Keputusan Terbuka (Bisnis & Operasional) — AyoBantu

> Diambil dari **Tech Spec v0.2 §15** + keputusan produk minor.
> Agar pengembangan Sprint 0–5 **tidak pernah terblokir**, setiap keputusan di bawah memiliki **Engineering Default** yang dapat diubah melalui konfigurasi env atau Dashboard Admin tanpa mengubah kode.

| ID | Pertanyaan Keputusan | Status | Engineering Default (Dipakai di Kode) | Dampak Bila Berubah |
| :---: | :--- | :---: | :--- | :--- |
| **OD-01** | Dari mana sistem QRIS sendiri mendapat konfirmasi pembayaran masuk? *(1. API/notifikasi resmi bank/acquirer, 2. Pencocokan mutasi rekening, 3. Verifikasi manual cadangan)* | `RESOLVED` | **Arsitektur 2-Tier Hybrid di balik trait `PaymentGateway`** (`ADR-002`): **Fase 1 (MVP Pilot)** mem-port engine EMVCo Static-to-Dynamic & parser 7 app merchant resmi dari `GO-PoS` (`crates/payment`), mengaktifkan **penambahan kode unik `+Rp1–999`** (`QRIS_UNIQUE_CODE_MODE=add`, `amount = order.total + unique_code`), **Signed Android Merchant Relay** terpisah (`ayobantu-relay` + Room Outbox + HMAC-SHA256 + Heartbeat Watchdog 2m/5m), SSE client instan, serta fallback **Verifikasi Manual + RRN** di 5-tab `/manager/payments`. **Fase 2**: tambah driver SNAP BI/PJP tanpa ubah skema `orders`/`payments`. | Cukup atur env `PAYMENT_DRIVER` / `QRIS_UNIQUE_CODE_ENABLED`; tidak perlu ubah skema `orders` atau `payments`. |
| **OD-02** | Berapa `daily_quota` harian dan daftar bangsal aktual di **RSUD Abunawas Kendari**? | `OPEN` | Seeder dev (`T0.5`) memakai `daily_quota = 50` paket/hari dan 3 bangsal contoh (`Bangsal Mawar`, `Bangsal Melati`, `Bangsal Anggrek`). | Diubah langsung lewat `/admin/hospitals` & `/admin/wards` atau seeder final `T6.1`. |
| **OD-03** | Status hukum petugas antar: karyawan, mitra, atau relawan? | `OPEN` | Di sistem semua petugas memakai role `courier` dengan cakupan `user_hospitals` dan tanpa modul payroll di MVP (biaya transport dicatat sebagai `expenses` oleh Admin). | Tidak memengaruhi arsitektur MVP. |
| **OD-04** | Siapa yang menanggung biaya MDR QRIS (CV atau ditambah ke nasabah)? | `OPEN` | Harga paket tetap **Rp30.000** (*all-in*, MDR ditanggung CV & dicatat di `expenses` kategori `MDR`). | Jika MDR dibebankan ke nasabah, tambah field fee konfigurabel sebelum pilot (perlu revisi UI harga). |
| **OD-05** | Apakah nama pengirim ditampilkan ke penerima secara default? | `OPEN` | `orders.is_anonymous` default `false` (nama pengirim ditampilkan kecuali nasabah mencentang *"Sembunyikan nama pengirim"* pada Layar A2). | Ubah nilai default checkbox di `T2.6` & `T4.5` (1 baris config). |
| **OD-06** | Apakah metode **Virtual Account (VA)** tetap diperlukan di MVP atau ditunda pasca-MVP? | `DEFAULTED` | Dinonaktifkan di MVP (`PAYMENT_VA_ENABLED=false`), kolom `payments.method` sudah mendukung `'QRIS' | 'VA'` bila nanti diaktifkan. | Nyalakan flag & implementasikan driver VA di balik `PaymentGateway`. |

## Jalur Paralel Non-Teknis (Gerbang Rilis Publik)
- [ ] Pembuatan/pembaruan NIB CV (KBLI perdagangan minuman).
- [ ] Konfirmasi tertulis skema jual-beli (non-PUB) ke Dinas Sosial setempat.
- [ ] Penandatanganan MoU kerja sama jadwal, titik serah & dokumentasi dengan **RSUD Abunawas Kendari**.
- [ ] Konfirmasi tertulis bank/acquirer terkait penggunaan sistem QRIS (mencegah risiko pemblokiran merchant).
- [ ] Pendaftaran akun Google Play Developer **organisasi atas nama CV** (menghindari kewajiban closed testing akun pribadi).
- [ ] Validasi margin biaya Rp30.000 (air mineral + ongkos antar + MDR) & penetapan pemasok air cadangan.
