# 08 · Dokumentasi Real Test, Alur Interaksi UX/UI, Respons & Katalog Error Handler

> **Single Source of Truth QA, UX/UI Interaction & Error Handling** untuk **AyoBantu · BantuJaga**.
> Setiap bagian diberi penanda status jujur: **`LIVE-TESTED`** (teruji nyata terhadap PostgreSQL 16 + Redis 7 + binary `ayobantu-server` / browser otomatis) atau **`SPEC-CONTRACT`** (kontrak resmi yang akan diuji live saat tiket Web SSR `T1.7`–`T2.7` / Dashboard `T3.6`–`T5.9` selesai).

---

## 1. Ringkasan Eksekusi Real Live-Stack Test

- **Tanggal Uji**: `2027-01-01` (Baseline Commit: `63423a1` — 15/60 tiket selesai: Sprint 0 100%, Sprint 1 Backend `T1.1`–`T1.6`, Sprint 2 Core `T2.1`–`T2.3`).
- **Lingkungan Nyata**:
  - **PostgreSQL 16** (`postgres:16-alpine`, `127.0.0.1:15432`) — 20 tabel penuh + migrasi aditif `20270102000001_payment_triage_fields.sql` + `DEV_SEED_SQL` (`RSUD Abunawas Kendari` & `BantuJaga`).
  - **Redis 7** (`redis:7-alpine`, `127.0.0.1:16379`, prefix `ayobantu:`).
  - **Binary `ayobantu-server`** (`http://127.0.0.1:18080`, `GOOGLE_AUTH_MOCK_ENABLED=true`, `TOTP_ENCRYPTION_KEY` 32-byte, `QRIS_WEBHOOK_SECRET` aktif).
- **Hasil Pengujian Otomatis**:
  1. `DATABASE_URL=... REDIS_URL=... cargo test --workspace` → **`89 / 89 PASSED`** (termasuk seluruh 4 integration test PostgreSQL 16 nyata: `audit_log_record_is_transactional`, `hospitals_and_wards_crud_audit`, `orders_create_idempotency_and_anti_idor`, `payments_triage_and_pending_amount_collision`).
  2. `bash scripts/real-e2e-smoke.sh` (9 kelompok skenario live HTTP + PG 16 + Redis 7) → **`67 / 67 PASSED` (`0 failed`)**.
  3. **Otomasi Input Browser Nyata** (`http://127.0.0.1:18080/auth/2fa` & `http://127.0.0.1:18081/ayobantu_full_preview.html` pada Desktop `1440×900` & Mobile `390×844`):
     - Stepper paket `+`/`−` dinamis (`Rp60.000` → `Rp90.000`), native `<dialog open>` + `Escape` dismiss, `:user-invalid` + pesan inline `"⚠ Wajib diisi."` pada *Permintaan khusus*, Kanban 4-kolom, kalkulator margin P&L (`Rp30.000` → `Rp35.000`, `Net Margin 37.9%`), toggle **Dark Mode** (`0` JS runtime error), dan mobile `390×844` tanpa horizontal overflow.

---

## 2. Alur End-to-End & Respons Aktual (`LIVE-TESTED`)

### 2.1 Peta Alur Utama

```mermaid
sequenceDiagram
    autonumber
    participant U as Nasabah / Admin
    participant API as ayobantu-server (:18080)
    participant PG as PostgreSQL 16 (:15432)
    participant R as Redis 7 (:16379)

    U->>API: GET /api/v1/home, /hospitals, /programs/bantujaga (Guest)
    API->>PG: Query active slides, programs, packages, hospitals
    API-->>U: 200 OK (Guest-First, tanpa login)

    U->>API: POST /api/v1/auth/google { id_token }
    API->>PG: Upsert user (role=customer)
    API->>R: Simpan SHA-256 token hash (ayobantu:api_token:...)
    API-->>U: 200 OK { token, user }

    U->>API: POST /api/v1/orders (Header: Idempotency-Key, qty=2)
    API->>PG: TX: hitung 2xRp30.000=Rp60.000 + snapshot unit_cost_price + audit_logs
    API-->>U: 201 Created { code: "AB-...", total: 60000, status: "PENDING" }

    Note over API,PG: Tagihan QRIS Dinamis (+Rp137) -> amount = Rp60.137
    U->>API: POST /api/v1/webhooks/qris (HMAC-SHA256, GoPay Merchant Rp60.137)
    API->>PG: TX: payment_events(UNIQUE) + FOR UPDATE -> payment=PAID, order=PAID + audit_logs
    API->>R: Publish ayobantu:payment:paid:{payment_id}
    API-->>U: 200 OK { status: "paid", order_code: "AB-..." }

    U->>API: POST /api/v1/webhooks/qris/heartbeat (HMAC-SHA256)
    API->>R: SETEX ayobantu:qris:relay:heartbeat 600 {...}
    API-->>U: 200 OK { ttl_seconds: 600, listener_connected: true }
```

### 2.2 Log Respons Nyata per Skenario (`scripts/real-e2e-smoke.sh`)

| # | Skenario | Endpoint & Input Kunci | HTTP | Respons Aktual & Efek DB/Redis | Status |
| :---: | :--- | :--- | :---: | :--- | :---: |
| 1 | Readiness | `GET /readyz` | `200` | `{"status":"ok","postgres":"ok","redis":"ok"}` | `LIVE-TESTED` |
| 2 | Katalog Publik | `GET /api/v1/hospitals` | `200` | `{"items":[{"name":"RSUD Abunawas Kendari","daily_quota":50}],"next_cursor":null,"has_more":false}` | `LIVE-TESTED` |
| 3 | Slug Tidak Ada | `GET /api/v1/programs/tidak-ada-slug` | `404` | `{"code":"NOT_FOUND","message":"...","errors":{}}` | `LIVE-TESTED` |
| 4 | Login Google & Auto-Register | `POST /api/v1/auth/google` | `200` | Mengembalikan opaque Bearer token + profil `user`; token tersimpan ter-hash SHA-256 di Redis | `LIVE-TESTED` |
| 5 | Logout & Revoke | `POST /api/v1/auth/logout` | `204` | Token lama dihapus dari Redis → request berikutnya langsung `401 UNAUTHENTICATED` | `LIVE-TESTED` |
| 6 | Hapus Akun UU PDP | `DELETE /api/v1/me` | `204` | Soft-delete + anonimisasi PII di `users`; token langsung ditolak `401` | `LIVE-TESTED` |
| 7 | RBAC Customer → Admin | `GET /api/v1/admin/hospitals` (token Customer) | `403` | `{"code":"FORBIDDEN","message":"...","errors":{}}` | `LIVE-TESTED` |
| 8 | 2FA Wajib Admin | `GET /api/v1/admin/hospitals` (Admin belum 2FA) | `403` | `{"code":"TOTP_REQUIRED","message":"Verifikasi 2FA TOTP wajib diselesaikan sebelum mengakses fitur admin.","errors":{}}` | `LIVE-TESTED` |
| 9 | Setup & Verify 2FA | `POST /api/v1/auth/2fa/setup` → `verify` | `200` | Mengembalikan `{"secret":"...","otpauth_uri":"otpauth://..."}`; kode salah `000000` → `400 VALIDATION_ERROR`; kode RFC 6238 valid → `200` + catat `TOTP_ENABLED` di `audit_logs` | `LIVE-TESTED` |
| 10 | Web SSR `/auth/2fa` & CSRF | `POST /auth/2fa/setup` tanpa `X-CSRF-Token` | `403` | `"Header X-CSRF-Token wajib diisi."`; dengan header CSRF valid → `200` HTML `data-totp-secret`; kode salah → `400` `<div role="alert">` | `LIVE-TESTED` |
| 11 | Order Server Pricing & Idempotensi | `POST /api/v1/orders` (`qty: 2`) | `201` / `200` / `409` | Hitung server `unit_price=30000, total=60000`; replay key+payload sama → `200` kode identik; key sama payload beda → `409 IDEMPOTENCY_CONFLICT` | `LIVE-TESTED` |
| 12 | Anti-IDOR Lintas Nasabah | `GET /api/v1/orders/{code_A}` (token Nasabah B) | `404` | `{"code":"NOT_FOUND",...}` (tidak membocorkan eksistensi pesanan milik orang lain) | `LIVE-TESTED` |
| 13 | Webhook HMAC & Replay | `POST /api/v1/webhooks/qris` (sig salah / ts > 300s) | `401` | `{"code":"INVALID_WEBHOOK_SIGNATURE",...}` | `LIVE-TESTED` |
| 14 | Webhook Promo Non-Bayar | `format: "merchant_relay"`, teks cashback promo | `200` | `{"status":"ignored",...}` (diabaikan `notification_matcher.rs`, DB tidak berubah) | `LIVE-TESTED` |
| 15 | Webhook Selisih Nominal | `format: "structured_acquirer"`, `60000 != 60137` | `409` | `{"code":"AMOUNT_MISMATCH","message":"Nominal pembayaran tidak cocok: diharapkan Rp60137, diterima Rp60000."}` + `payment_events(AMOUNT_MISMATCH)` + `audit_logs` | `LIVE-TESTED` |
| 16 | Webhook GoPay Lunas (`+Rp137`) | `format: "merchant_relay"`, teks `Rp60.137` | `200` | `{"status":"paid","order_code":"AB-..."}` → `payments=PAID`, `orders=PAID`, `payment_events(PROCESSED)`, `audit_logs(PAYMENT_PAID)` | `LIVE-TESTED` |
| 17 | Webhook Duplikat | Replay `event_key` sama | `200` | `{"status":"duplicate",...}` (idempoten, state tidak berubah 2×) | `LIVE-TESTED` |
| 18 | Bayar Terlambat (`EXPIRED`) | `format: "merchant_relay"`, `Rp30.245` pada order `EXPIRED` | `200` | `{"status":"late_review",...}` → `payments=LATE_REVIEW`, `audit_logs(PAYMENT_LATE_REVIEW)` | `LIVE-TESTED` |
| 19 | Mutasi Tanpa Order (`UNMATCHED`) | `format: "merchant_relay"`, Livin' Merchant `Rp77.777` | `200` | `{"status":"unmatched",...}` → `payment_events(UNMATCHED, payment_id=NULL)` | `LIVE-TESTED` |
| 20 | Relay Heartbeat | `POST /api/v1/webhooks/qris/heartbeat` | `200` | Redis `ayobantu:qris:relay:heartbeat` tersimpan dengan `TTL=600s` | `LIVE-TESTED` |

---

## 3. Matriks Interaksi UX/UI & State Feedback

| Permukaan / Komponen | Interaksi Pengguna | Status | Perilaku & Feedback UI yang Diharapkan / Teruji |
| :--- | :--- | :---: | :--- |
| **Stepper Jumlah Paket (`2. Pilih paket`)** | Klik tombol lingkaran `−` / `+` (`44×44px`) | `LIVE-TESTED` *(Preview)* / `SPEC-CONTRACT` *(SSR `T2.6`)* | Jumlah naik/turun (`min 1`), subtotal & teks tombol CTA kuning `#FFC93C` (*"Kirim 3 paket · Rp90.000"*) diperbarui langsung (`tabular-nums`). |
| **Pemilih RSUD (`<dialog closedby="any">`)** | Klik *"Ubah"* → pilih RS / tekan `Escape` / klik backdrop | `LIVE-TESTED` *(Preview)* / `SPEC-CONTRACT` *(SSR `T2.6`)* | Modal native `<dialog open>` muncul tanpa scroll bocor (`overscroll-behavior: contain`); `Escape` / backdrop menutup bersih (`dialog[open] == 0`). |
| **Form Permintaan Khusus (`:user-invalid`)** | Submit kosong vs isi valid & submit | `LIVE-TESTED` *(Preview)* / `SPEC-CONTRACT` *(SSR `T3.10`)* | Saat kosong: field memicu `:user-invalid` + pesan inline `"⚠ Wajib diisi."` + tooltip native. Saat valid: badge antrean Admin naik (`2 → 3`) & banner sukses muncul. |
| **Layar Bayar QRIS (`/bayar/{code}`)** | Simpan PNG QRIS, Salin Nominal, SSE/Polling, *"Bantu Cek"* | `SPEC-CONTRACT` *(SSR `T2.7`)* | Menampilkan `Subtotal + Kode unik (+Rp137) = Rp60.137`, countdown `14:59` (`tabular-nums`), SSE update instan `< 200ms` (fallback HTMX `every 5s`, stop `286`), tombol *"Bantu Cek"* hanya set flag `customer_reported_paid_at`. |
| **Form 2FA TOTP (`/auth/2fa`)** | Klik *"Buat Kunci 2FA TOTP"* & submit kode 6 digit | `LIVE-TESTED` *(Live Server)* | Menampilkan kunci Base32 + `otpauth://` URI; kode salah merender `<div role="alert">` merah dengan teks ramah; kode valid merender status terverifikasi. *(Lihat Temuan #1 di §5).* |
| **Dashboard Admin Kanban (`Pengantaran`)** | Pindah/tinjau 4 kolom status | `LIVE-TESTED` *(Preview)* / `SPEC-CONTRACT` *(SSR `T3.7`)* | 4 kolom (`Dibayar`, `Dijadwalkan`, `Diantar`, `Perlu verifikasi`) + progress bar kuota RSUD (`34 / 50 paket`); semua status berupa teks (bukan warna saja). |
| **Keuangan, Modal & Margin (`/admin/finance`)** | Ubah input kalkulator harga jual/HPP (`30000 → 35000`) | `LIVE-TESTED` *(Preview)* / `SPEC-CONTRACT` *(SSR `T5.9`)* | Recalculate real-time: `Gross Margin Rp16.000 (45.7%)`, `Est. MDR -Rp245`, `Net Margin Rp13.255 (37.9%)`, badge `"✓ Status: Margin sehat (≥ 15%)"`. |
| **Adaptive Dark Mode & Mobile `390×844`** | Toggle tema & resize layar | `LIVE-TESTED` *(Preview)* | `<html data-theme="dark">` aktif dengan `0` error JS; mobile `390×844` tanpa horizontal overflow halaman (`scrollWidth <= innerWidth`). |

---

## 4. Katalog Lengkap Error Code, Pesan Error & Handler (`crates/api/src/error.rs`)

Format JSON galat seragam untuk seluruh `/api/v1/*`:
```json
{ "code": "TOTP_REQUIRED", "message": "Verifikasi 2FA TOTP wajib diselesaikan sebelum mengakses fitur admin.", "errors": {} }
```

| HTTP | `ApiErrorCode` | Pesan Aktual Server (Bahasa Indonesia) | Handler UX/UI (Web SSR & Android) | Status Uji |
| :---: | :--- | :--- | :--- | :---: |
| `400` | `VALIDATION_ERROR` | Pesan spesifik field (mis. `"Kode 2FA TOTP 6 digit tidak valid atau sudah kedaluwarsa."`, `"daily_quota tidak boleh negatif"`, `"Header Idempotency-Key wajib diisi"`) | Tampilkan inline error di bawah field (`aria-invalid="true"` + `role="alert"`), fokuskan kursor ke field bermasalah. | `LIVE-TESTED` |
| `401` | `UNAUTHENTICATED` | `"Token autentikasi tidak valid atau sudah kedaluwarsa."` | Web: redirect ke `/login?next=<path>`. Android: hapus sesi lokal & buka layar Sign-In Google (A1). | `LIVE-TESTED` |
| `401` | `INVALID_WEBHOOK_SIGNATURE` | Pesan detail verifikasi HMAC / timestamp replay > 300 dtk | Khusus sistem QRIS/Relay: catat log keamanan, jangan proses payload; Relay mengecek sinkronisasi jam & secret. | `LIVE-TESTED` |
| `403` | `FORBIDDEN` | `"Akun Anda sedang tidak aktif."` / `"Token keamanan CSRF tidak valid."` / pesan peran atau luar cakupan `user_hospitals` | Tampilkan banner akses ditolak; bila CSRF invalid, sarankan muat ulang halaman untuk memperbarui token. | `LIVE-TESTED` |
| `403` | `TOTP_REQUIRED` | `"Verifikasi 2FA TOTP wajib diselesaikan sebelum mengakses fitur admin."` | Redirect otomatis Manager/Admin ke `/auth/2fa` (Web) atau dialog verifikasi 6-digit TOTP (Android). | `LIVE-TESTED` |
| `403` | `SELF_VERIFICATION_FORBIDDEN` | Penolakan saat petugas mencoba menyetujui bukti unggahannya sendiri | Nonaktifkan tombol *"Setujui"* di UI bila `uploaded_by == current_user.id` + tampilkan tooltip penjelasan. | `SPEC-CONTRACT` |
| `404` | `NOT_FOUND` | Sumber daya tidak ditemukan (termasuk akses lintas pemilik / anti-IDOR) | Tampilkan halaman/state kosong *"Data tidak ditemukan"* dengan tombol kembali ke daftar (jangan bocorkan kepemilikan). | `LIVE-TESTED` |
| `409` | `IDEMPOTENCY_CONFLICT` | `Idempotency-Key` dipakai ulang dengan payload berbeda | Hasilkan `Idempotency-Key` UUID baru untuk pesanan baru atau tampilkan dialog konfirmasi agar tidak terpesan ganda. | `LIVE-TESTED` |
| `409` | `INVALID_STATE_TRANSITION` | Transisi status pesanan/pengantaran/refund tidak valid | Muat ulang status terbaru dari server (refresh HTMX/ViewModel) dan tampilkan toast penjelasan status terkini. | `SPEC-CONTRACT` |
| `409` | `ALLOCATION_EXCEEDS_QTY` | Total alokasi melebihi `orders.qty` | Refresh tabel `/manager/antrean` dan tampilkan sisa qty aktual yang tersedia untuk dijadwalkan. | `SPEC-CONTRACT` |
| `409` | `QUOTA_EXCEEDED` | Kuota harian RSUD pada tanggal WITA tersebut sudah penuh | Tampilkan sisa kuota aktual RSUD pada modal *Buat Jadwal* dan sarankan pindah ke tanggal besok atau RS lain. | `SPEC-CONTRACT` |
| `409` | `AMOUNT_MISMATCH` | `"Nominal pembayaran tidak cocok: diharapkan Rp{expected}, diterima Rp{actual}."` | Pesanan tetap `PENDING`; event masuk tab *Perlu Tindakan* di `/manager/payments` untuk ditinjau operator. | `LIVE-TESTED` |
| `422` | `PAYMENT_UNIQUE_CODE_EXHAUSTED` | Slot kode unik `+Rp1–999` sementara penuh untuk nominal tersebut | Tampilkan pesan *"Antrean pembayaran sedang padat, silakan coba 1 menit lagi."* + tombol coba ulang. | `SPEC-CONTRACT` |
| `429` | `RATE_LIMITED` | `"Terlalu banyak percobaan. Silakan coba lagi sebentar lagi."` | Nonaktifkan tombol submit sementara (cooldown 15–30 dtk) & tampilkan countdown retry. | `LIVE-TESTED` |
| `500` | `INTERNAL_ERROR` | `"Layanan sedang sibuk. Silakan coba kembali."` *(tidak pernah membocorkan stack trace / SQL error)* | Tampilkan toast ramah + tombol *"Coba Lagi"*; error detail dicatat terstruktur di tracing/Sentry. | `LIVE-TESTED` |

---

## 5. Temuan Nyata (Real Findings) dari Pengujian Live & Browser

| # | Temuan Nyata | Lokasi | Dampak | Rencana Perbaikan |
| :---: | :--- | :--- | :---: | :--- |
| **F-01** | **Form HTML `/auth/2fa` belum memuat `/static/htmx.min.js` & Tailwind CSS** | `crates/web/src/totp.rs` | Sedang *(submit native tanpa HTMX terkena `403` CSRF karena header `X-CSRF-Token` tidak terkirim)* | Selesaikan otomatis di **`T1.7`** saat seluruh halaman Web SSR memakai `base.html` (yang memuat HTMX + Tailwind), ditambah dukungan hidden input `_csrf` opsional sebagai fallback tanpa JS. |
| **F-02** | **Kunci JSON Cursor Pagination adalah `items` (bukan `data`)** | `crates/api/src/{hospitals,programs,orders}.rs` & `openapi.yaml` | Rendah *(ketidaksinkronan teks §1 `03-api-contract.md` vs implementasi & OpenAPI)* | Gunakan `openapi.yaml` (`items`, `next_cursor`, `has_more`) sebagai kontrak resmi klien Android (`T4.2`). |
| **F-03** | **Token warna sementara di `totp.rs`** (`#FFD728` & `#EDF2FA`) | `crates/web/src/totp.rs` | Rendah *(visual belum pakai exact Board 11 `#FFC93C` & `#EEF7FF`)* | Diseragamkan otomatis oleh `base.html` pada **`T1.7`**. |
| **F-04** | **`GET /favicon.ico` mengembalikan `404`** | `crates/web` | Kosmetik *(memunculkan 1 log 404 di console browser)* | Tambahkan rute `/favicon.ico` (atau `<link rel="icon">` SVG botol AyoBantu) pada **`T1.7`**. |

---

## 6. Tools Aktif & Rekomendasi MCP untuk Sprint Berikutnya

### Tools & MCP yang Sudah Aktif Sekarang
- **`chrome-devtools-plugin` MCP** (40+ tools: DOM snapshot, `fill_form`, `click`, `list_network_requests`, `list_console_messages`, `lighthouse_audit`, `emulate` mobile/dark-mode) + skills `chrome-devtools`, `a11y-debugging`, `cookie-debugging`, `debug-optimize-lcp`.
- **`browser` Subagent** untuk alur klik/input multi-langkah & screenshot visual.
- **Docker PG 16 + Redis 7**, **`scripts/real-e2e-smoke.sh`**, **`github` (`gh`)**, **`firebase`**, **`android-cli-plugin`**, **`modern-web-guidance-plugin`**.

### Rekomendasi MCP Tambahan Opsional (Sprint 2–6)
1. **`@playwright/mcp`** *(Prioritas Tinggi · Sprint 2–5)*: Otomasi regresi E2E lintas viewport (`390×844` & `1440×900`) untuk seluruh halaman Web SSR (`/`, `/program/{slug}`, `/bayar/{code}`, `/manager/payments`, `/admin/finance`) + export test `tests/e2e/` ke CI.
2. **`postgres-mcp` (Read-Only)** *(Prioritas Sedang · Sprint 3–5)*: Inspeksi cepat `EXPLAIN ANALYZE`, lock `SELECT ... FOR UPDATE`, dan audit saldo ledger `financial_transactions`.
3. **`sentry-mcp`** *(Sprint 6 · Pilot RSUD Abunawas)*: Membaca stack trace & alert error produksi langsung dari Sentry.
