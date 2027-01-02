# AyoBantu · Multi-Session Progress Ledger (`PROGRESS.md`)

> **Single Source of Truth** untuk status proyek lintas sesi agent.
> Setiap sesi **WAJIB** membaca file ini di awal dan memperbaruinya (maksimal 5 baris di Handoff Log) di akhir sesi.

## Ringkasan Progres Keseluruhan

- **Fase Saat Ini**: **Sprint 1 & Sprint 2 — Berjalan (`T1.7`, `T2.4` & `T2.5` selesai)**
- **Progres Total**: `18 / 60` tiket selesai (**30,0%**)
- **Tiket Siap Dikerjakan Berikutnya**: **`T1.8`** (Halaman Legal `/privasi`, `/syarat`, `/hapus-akun` & `/login` · Effort: **`LOW`**), **`T2.6`** (Web SSR `/program/{slug}` · Effort: **`MEDIUM`**), atau **`T2.9`** (Suite Uji Konkurensi & Integritas Pembayaran · Effort: **`HIGH`**)

| Sprint | Fokus | Selesai | Total | Progres |
| :--- | :--- | :---: | :---: | :---: |
| **Sprint 0** | Fondasi Cargo Workspace, 20 Tabel DB, Docker Side-by-Side & CI | 6 | 6 | 100% |
| **Sprint 1** | Auth Google, RBAC, 2FA, Master Data & Web Publik | 7 | 9 | 78% |
| **Sprint 2** | Orders, Sistem QRIS Sendiri, Webhook, Checkout & Permintaan Khusus | 5 | 10 | 50% |
| **Sprint 3** | Distribusi FIFO, Kanban 4 Kolom, API Petugas & Dashboard Manager | 0 | 10 | 0% |
| **Sprint 4** | Android Kotlin Compose (Nasabah + Petugas Offline + Permintaan Khusus) & FCM | 0 | 10 | 0% |
| **Sprint 5** | Dashboard Admin, Keuangan/History/Modal/Margin, Refund & Hardening | 0 | 9 | 0% |
| **Sprint 6** | Pilot RSUD Abunawas Kendari, Backup, Play Store & Rilis | 0 | 6 | 0% |

---

## Indeks *Golden Patterns* (Acuan Replikasi Tiket `LOW`)

Diisi otomatis ketika tiket *Golden Pattern* selesai dikerjakan:

| Pola | Tiket Asal | Path File Acuan | Status |
| :--- | :---: | :--- | :---: |
| CRUD Rust (Repo SQLx + Service + Axum `utoipa` + Integration Test) | `T1.4` | `crates/db/src/{pagination,hospitals}.rs`, `crates/services/src/hospitals.rs`, `crates/api/src/hospitals.rs` | `DONE` |
| Web SSR Publik (Askama Base Layout + Tailwind Board 11 + HTMX) | `T1.7` | `crates/web/templates/{base,home,totp}.html`, `crates/web/templates/partials/{header,wave_divider,bottles_3,toast}.html`, `crates/web/src/{home,static_assets,totp,lib}.rs`, `crates/web/static/app.css` | `DONE` |
| Dashboard Manager/Admin SSR (Sidebar `#08347F` + 2FA Guard + HTMX Table) | `T3.6` | *(belum dibuat)* | `PENDING` |
| Android Screen + ViewModel + Hilt + Unit Test | `T4.4` | *(belum dibuat)* | `PENDING` |

---

## Status Board Tiket (Sprint 0–6 · Total 60 Tiket)

Legend: `TODO` · `IN_PROGRESS` · `BLOCKED` · `DONE`

### Sprint 0
- [x] `T0.1` · `DONE` · `MEDIUM` — Scaffold Cargo Workspace (8 Crates) + Scoped AGENTS.md + Tailwind/HTMX Base
- [x] `T0.2` · `DONE` · `LOW` — Implementasi `crates/domain` (Rupiah, FSM Enums, Error Codes)
- [x] `T0.3` · `DONE` · `MEDIUM` — Docker Compose Side-by-Side (Port Non-Bentrok) + Pool `crates/db` + Healthcheck `crates/server`
- [x] `T0.4` · `DONE` · `LOW` — Migrasi SQLx untuk Seluruh 20 Tabel PostgreSQL & Indeks
- [x] `T0.5` · `DONE` · `LOW` — Seeder Data Awal Pengembangan (RSUD Abunawas + BantuJaga)
- [x] `T0.6` · `DONE` · `MEDIUM` — GitHub Actions CI + Multi-Stage Dockerfile + Site-Only Nginx Vhost

### Sprint 1
- [x] `T1.1` · `DONE` · `MEDIUM` — Modul `auth` (Google JWKS, API Bearer Token, Web Session & CSRF)
- [x] `T1.2` · `DONE` · `MEDIUM` — RBAC Axum Extractors, Scoping `user_hospitals`, Logout & `/me`
- [x] `T1.3` · `DONE` · `HIGH` — 2FA TOTP Wajib Manager/Admin & Append-Only `audit_logs` Writer
- [x] `T1.4` · `DONE` · `MEDIUM` — *Golden Pattern CRUD* (`hospitals` & `wards`)
- [x] `T1.5` · `DONE` · `LOW` — CRUD `programs` & `packages`
- [x] `T1.6` · `DONE` · `LOW` — CRUD `story_slides` + Publik `/home` & `/stats` + Export `openapi.yaml`
- [x] `T1.7` · `DONE` · `MEDIUM` — *Golden Pattern Web SSR* (Layout + Beranda `/`)
- [ ] `T1.8` · `TODO` · `LOW` — Halaman Legal (`/privasi`, `/syarat`, `/hapus-akun`) & Modal Login Google
- [ ] `T1.9` · `TODO` · `LOW` — Verifikasi & Audit Integrasi Sprint 1

### Sprint 2
- [x] `T2.1` · `DONE` · `MEDIUM` — Modul `order` Backend (Harga Server, Idempotency-Key, Anti-IDOR)
- [x] `T2.2` · `DONE` · `HIGH` — `crates/payment` (`PaymentGateway`, `OwnQrisGateway`, `MockQrisGateway`, Kode Unik Rp1–999)
- [x] `T2.3` · `DONE` · `HIGH` — Webhook `POST /api/v1/webhooks/qris` (HMAC-SHA256, Idempoten, `LATE_REVIEW`)
- [x] `T2.4` · `DONE` · `MEDIUM` — `crates/worker` (Expiry 15m, Rekonsiliasi QRIS 10m & Watchdog 5m)
- [x] `T2.5` · `DONE` · `MEDIUM` — Endpoint Pembayaran Nasabah & QR SVG Generator
- [ ] `T2.6` · `TODO` · `MEDIUM` — Web SSR `/program/{slug}` (Form Pesan Multi-Paket)
- [ ] `T2.7` · `TODO` · `MEDIUM` — Web SSR `/bayar/{code}` (QRIS, Countdown & HTMX Polling)
- [ ] `T2.8` · `TODO` · `LOW` — Web SSR `/pesanan` & `/pesanan/{code}` (Riwayat, Nota & Linimasa)
- [ ] `T2.9` · `TODO` · `HIGH` — Suite Uji Konkurensi & Integritas Pembayaran (`QA-01/05/06/07/08`)
- [ ] `T2.10` · `TODO` · `MEDIUM` — Modul Backend Permintaan Khusus (`custom_requests` + Penawaran + Konversi ke `orders`)

### Sprint 3
- [ ] `T3.1` · `TODO` · `HIGH` — Engine Alokasi FIFO & Penjadwalan (`SELECT ... FOR UPDATE` + `daily_quota`)
- [ ] `T3.2` · `TODO` · `MEDIUM` — Storage S3 Privat (Validasi Upload, Strip EXIF Server, Presigned URL)
- [ ] `T3.3` · `TODO` · `MEDIUM` — API Petugas Antar (`/courier/tasks`, `/start`, `/proofs` `client_uuid`)
- [ ] `T3.4` · `TODO` · `MEDIUM` — Engine Verifikasi & Penolakan Bukti (Anti-Self-Verify & Serah Kurang)
- [ ] `T3.5` · `TODO` · `MEDIUM` — API Dashboard Manager & Worker SLA (>5d / >7d)
- [ ] `T3.6` · `TODO` · `MEDIUM` — *Golden Pattern Dashboard* (`/manager` Hari Ini 30s Live & `/manager/antrean`)
- [ ] `T3.7` · `TODO` · `MEDIUM` — Dashboard Manager SSR (`/pengantaran` Kanban 4 Kolom, `/jadwal`, `/petugas`, `/verifikasi`)
- [ ] `T3.8` · `TODO` · `LOW` — Dashboard Manager SSR (`/kendala`, `/laporan`)
- [ ] `T3.9` · `TODO` · `HIGH` — Suite Uji Konkurensi Distribusi & Keamanan RBAC (`QA-02/03/04/09`)
- [ ] `T3.10` · `TODO` · `LOW` — Web SSR Cerita Pembuka (`/cerita`), Form `/permintaan-khusus` & Admin Split-View Penawaran

### Sprint 4
- [ ] `T4.1` · `TODO` · `MEDIUM` — Scaffold Multi-Modul Android + Hilt + Compose Theme
- [ ] `T4.2` · `TODO` · `LOW` — `:core:network` (Retrofit, DTO OpenAPI, Auth & Idempotency)
- [ ] `T4.3` · `TODO` · `LOW` — `:core:ui` Komponen Reusable Mockup
- [ ] `T4.4` · `TODO` · `MEDIUM` — `:feature:home` & `:feature:account` (Beranda, Google Sign-In, Role Routing, Hapus Akun)
- [ ] `T4.5` · `TODO` · `MEDIUM` — `:feature:order` (Pesan A2, Bayar A3, Lacak A4, Riwayat A5)
- [ ] `T4.6` · `TODO` · `HIGH` — `:core:db` Room + WorkManager `ProofSyncWorker` Offline Engine
- [ ] `T4.7` · `TODO` · `MEDIUM` — `:feature:courier` (Tugas, Detail, CameraX ≤500KB & Strip EXIF)
- [ ] `T4.8` · `TODO` · `MEDIUM` — Integrasi FCM Push (Backend Worker + Android)
- [ ] `T4.9` · `TODO` · `LOW` — Unit Test Android (`QA-04/10`) & CI Android Job
- [ ] `T4.10` · `TODO` · `LOW` — Android Layar Cerita Pembuka (Board 0), Multi-Paket & Form Permintaan Khusus (Board 6)

### Sprint 5
- [ ] `T5.1` · `TODO` · `MEDIUM` — Workflow Refund Penuh (Ajukan → Setujui + Bukti S3)
- [ ] `T5.2` · `TODO` · `LOW` — Modul Biaya (`expenses`) & API Viewer `audit_logs`
- [ ] `T5.3` · `TODO` · `LOW` — Ekspor CSV Streaming Admin & Moderasi Pesan Penerima
- [ ] `T5.4` · `TODO` · `LOW` — Dashboard Admin SSR: CRUD `programs`, `packages` (+ HPP & Stok Harian), `slides`
- [ ] `T5.5` · `TODO` · `LOW` — Dashboard Admin SSR: CRUD `hospitals`, `wards`, `users` + `user_hospitals`
- [ ] `T5.6` · `TODO` · `LOW` — Dashboard Admin SSR: `/refunds`, `/expenses`, `/audit-logs`, `/reports`
- [ ] `T5.8` · `TODO` · `MEDIUM` — Backend Ledger `financial_transactions`, Modal Usaha, Laporan P&L & Analisis Margin API
- [ ] `T5.9` · `TODO` · `LOW` — Dashboard Admin SSR: `/admin/finance` (P&L, Modal & Margin) & `/admin/finance/transactions`
- [ ] `T5.7` · `TODO` · `HIGH` — Audit Keamanan Menyeluruh & Suite E2E Otomatis 8-Langkah

### Sprint 6
- [ ] `T6.1` · `TODO` · `LOW` — Konfigurasi & Seeder Produksi Pilot RSUD Abunawas Kendari
- [ ] `T6.2` · `TODO` · `MEDIUM` — Observabilitas Produksi (Sentry, JSON Logs, Alarm)
- [ ] `T6.3` · `TODO` · `LOW` — Script Backup PostgreSQL Offsite & Uji Restore (RPO 24j / RTO 4j)
- [ ] `T6.4` · `TODO` · `MEDIUM` — Deployment Staging, Uji QRIS Sandbox & Benchmark Performa
- [ ] `T6.5` · `TODO` · `LOW` — Kesiapan Google Play Store (Signing, R8, Data Safety & AAB)
- [ ] `T6.6` · `TODO` · `LOW` — Uji Lapangan RSUD Abunawas & Verifikasi Gerbang Rilis Publik

---

## Handoff Log (Terbaru di Atas)

- **[2027-01-02] T1.7 (DONE · Effort: MEDIUM)**
  - **Files**: `Cargo.toml`, `Cargo.lock`, `crates/web/{Cargo.toml,src/{lib,home,static_assets,totp,csrf}.rs,static/app.css,templates/{base,home,totp}.html,templates/partials/{header,wave_divider,bottles_3,toast}.html}`, `crates/server/src/main.rs`, `docs/PROGRESS.md`
  - **Verified**: `cargo test -p ayobantu-web home` (2/2 passed); `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` (103/103 passed, exit 0); anti-PUB grep audit clean
  - **Notes/Gotchas**: Static assets & `/favicon.ico` di-embed ke binary (`include_str!`) sehingga single-binary deploy aman (menutup **F-04**); `/static/app.css` memakai exact palet Board 11 (`#08347F`, `#0B63CE`, `#7FE3F0`, `#CFF4FA`, `#FFC93C`, `#EEF7FF`) + `light-dark()`, `@view-transition`, `forced-colors`, & carousel scroll-snap patuh `prefers-reduced-motion`; `/auth/2fa` kini extend `base.html` memuat `/static/htmx.min.js`, hidden `_csrf`, & CSS Board 11 (menutup **F-01** & **F-03**).
  - **Next Suggested**: `T1.8` (Effort: `LOW` — Halaman Legal `/privasi`, `/syarat`, `/hapus-akun` & `/login`) atau `T2.6` (Effort: `MEDIUM` — Web SSR `/program/{slug}`)

- **[2027-01-02] T2.5 (DONE · Effort: MEDIUM)**
  - **Files**: `Cargo.toml`, `Cargo.lock`, `crates/payment/{Cargo.toml,src/{qr_render,lib}.rs}`, `crates/db/src/payments.rs`, `crates/services/{Cargo.toml,src/{payments,lib}.rs}`, `crates/api/{Cargo.toml,src/{payments,error,openapi,lib,auth,rbac,hospitals,programs,home,orders,webhooks}.rs}`, `crates/server/src/main.rs`, `docs/api/openapi.yaml`, `docs/PROGRESS.md`
  - **Verified**: `cargo test -p ayobantu-api payments` (5/5 passed); `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` (97/97 passed, exit 0); OpenAPI anti-PUB check clean
  - **Notes/Gotchas**: `qr_render` pakai pure-Rust `qrcode` + `image` (`png` only, SVG `#000000`/`#FFFFFF` & PNG `>= 1024px` grayscale lossless); 5 endpoint nasabah anti-IDOR `404` (`POST /orders/{code}/payments`, `GET /payment-status`, `GET /payments/qr.png`, `POST /payments/report-paid` rate-limited **hanya** set `customer_reported_paid_at` + `audit_logs` tanpa ubah `status`, & SSE `GET /payments/{id}/events` via `RedisPaymentEventSubscriber` dedicated non-pooled Pub/Sub `ayobantu:payment:paid:{id}` + keep-alive 15s).
  - **Next Suggested**: `T1.7` (Effort: `MEDIUM` — *Golden Pattern Web SSR*), `T2.6` (Effort: `MEDIUM` — Web SSR `/program/{slug}`), atau `T2.9` (Effort: `HIGH` — Suite Uji Konkurensi)

- **[2027-01-02] T2.4 (DONE · Effort: MEDIUM)**
  - **Files**: `crates/db/src/{payments,lib}.rs`, `crates/services/src/webhooks.rs`, `crates/worker/{Cargo.toml,src/{lib,config,lock,jobs,scheduler}.rs,tests/payment_worker.rs}`, `crates/server/src/main.rs`, `docs/PROGRESS.md`
  - **Verified**: `cargo test -p ayobantu-worker payment` (3/3 passed); `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` (93/93 passed, exit 0); anti-PUB check clean
  - **Notes/Gotchas**: `PaymentWorker` memakai `pg_try_advisory_lock` per job (`LOCK_ID_EXPIRY`, `LOCK_ID_RECONCILE`, `LOCK_ID_WATCHDOG`) dengan `Drop` detach agar lock tidak bocor ke pool; expiry memakai `FOR UPDATE SKIP LOCKED` + `audit_logs`; rekonsiliasi memanggil `WebhookService::process_reconciled_paid` (pipeline idempoten `AUTO_RECONCILE` + Pub/Sub); watchdog memantau `ayobantu:qris:relay:heartbeat` (>5 mnt / disconnected / hilang) dengan cooldown anti-spam & `ALERT_WEBHOOK_URL` opsional.
  - **Next Suggested**: `T2.5` (Effort: `MEDIUM` — Endpoint Pembayaran Nasabah, `/qr.png`, `/report-paid` & SSE `/events`) atau `T1.7` (Effort: `MEDIUM` — *Golden Pattern Web SSR*)

- **[2027-01-01] T2.3 (DONE · Effort: HIGH)**
  - **Files**: `crates/db/src/{payments,lib}.rs`, `crates/services/src/{webhooks,lib}.rs`, `crates/api/{Cargo.toml,src/{webhooks,error,lib,openapi,auth,rbac,hospitals,programs,home,orders}.rs}`, `crates/server/{Cargo.toml,src/main.rs}`, `docs/api/openapi.yaml`, `docs/PROGRESS.md`
  - **Verified**: `cargo test -p ayobantu-api webhook` (6/6 passed); `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` (89/89 passed, exit 0); OpenAPI anti-PUB check clean
  - **Notes/Gotchas**: `POST /api/v1/webhooks/qris` & `/heartbeat` membaca raw `Bytes` sebelum deserialisasi JSON, verifikasi HMAC-SHA256 constant-time + replay window ±300s (`401 INVALID_WEBHOOK_SIGNATURE`) + rate limit; transaksi tunggal PostgreSQL memakai `INSERT INTO payment_events ... ON CONFLICT (event_key) DO NOTHING RETURNING id`, `SELECT ... FOR UPDATE` pada `payments` & `orders`, validasi `paid_amount == payment.amount` (`409 AMOUNT_MISMATCH` / `200 unmatched`), transisi `PENDING -> PAID` (+ Redis Pub/Sub `ayobantu:payment:paid:{payment_id}` & `audit_logs`) atau `EXPIRED -> LATE_REVIEW`; heartbeat tersimpan di `ayobantu:qris:relay:heartbeat` TTL 600s.
  - **Next Suggested**: `T2.4` (Effort: `MEDIUM` — `crates/worker` Expiry 15m, Rekonsiliasi 10m & Watchdog 5m) atau `T2.5` (Effort: `MEDIUM` — Endpoint Pembayaran Nasabah & SSE)

- **[2027-01-01] T2.2 (DONE · Effort: HIGH)**
  - **Files**: `Cargo.toml`, `crates/db/migrations/20270102000001_payment_triage_fields.sql`, `crates/db/src/{payments,lib}.rs`, `crates/payment/{Cargo.toml,src/{lib,error,emvco,notification_matcher,hmac,gateway,allocator}.rs}`, `docs/PROGRESS.md`
  - **Verified**: `cargo test -p ayobantu-payment` (24/24 passed); `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` (83/83 passed, exit 0); anti-PUB & zero `unsafe`/`unwrap`/`expect` clean
  - **Notes/Gotchas**: `UniqueCodeStrategy::Add { min: 1, max: 999 }` default AyoBantu (`payable_amount = base_amount + unique_code`) dengan batas BI `<= Rp10.000.000` pada `payable_amount`; `InsertPendingPaymentOutcome::Inserted(Box<PaymentRecord>)` di-box demi `clippy::large_enum_variant`; `PaymentAllocationStore` mempermudah uji retry collision `23505` (maks 10× -> `PAYMENT_UNIQUE_CODE_EXHAUSTED`) & cooldown 24 jam.
  - **Next Suggested**: `T2.3` (Effort: `HIGH` — Webhook Dual-Format `POST /api/v1/webhooks/qris`) atau `T2.5` (Effort: `MEDIUM` — Endpoint Pembayaran Nasabah)

- **[2027-01-01] T2.1 (DONE · Effort: MEDIUM)**
  - **Files**: `crates/db/src/{orders,pool,lib}.rs`, `crates/services/src/{orders,lib,auth/mod}.rs`, `crates/api/src/{orders,error,lib,openapi,auth,rbac,hospitals,programs,home}.rs`, `crates/server/src/main.rs`, `docs/api/openapi.yaml`, `docs/PROGRESS.md`
  - **Verified**: `cargo test -p ayobantu-api orders` (4/4 passed); `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` (56/56 passed, exit 0)
  - **Notes/Gotchas**: `OrderRepo::create` menghitung harga di server (`Rupiah(i64)`), snapshot `unit_cost_price` dari `packages.cost_price`, memakai `SAVEPOINT` untuk retry kode unik `AB-YYMMDD-XXXXXX`, idempotensi per `(user_id, idempotency_key)` (`200` replay / `409 IDEMPOTENCY_CONFLICT`), anti-IDOR `404`, & `AuditLogRepo::record` transaksional. `AuthService::check_rate_limit` ditambahkan untuk rate limit `POST /api/v1/orders`.
  - **Next Suggested**: `T2.2` (Effort: `HIGH` — `crates/payment`) atau `T1.7` (Effort: `MEDIUM` — Web SSR)

- **[2027-01-01] T1.5 & T1.6 (DONE · Effort: LOW)**
  - **Files**: `crates/db/src/{programs,slides,lib}.rs`, `crates/services/src/{programs,home,lib}.rs`, `crates/api/src/{programs,home,openapi,error,lib,auth,rbac,hospitals}.rs`, `crates/server/src/main.rs`, `docs/api/openapi.yaml`, `docs/PROGRESS.md`
  - **Verified**: `cargo test -p ayobantu-api programs && cargo test -p ayobantu-api home && cargo test -p ayobantu-api openapi` (4/4 passed); `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` (47/47 passed, exit 0)
  - **Notes/Gotchas**: `packages` mendukung `cost_price` (`Rupiah(i64)`) & `daily_stock`; `GET /api/v1/programs/{slug}` mengembalikan paket aktif, slide program, & `delivered_packages`; `ApiDoc` mengekspor `docs/api/openapi.yaml` (valid YAML 1.2) bebas kata terlarang anti-PUB.
  - **Next Suggested**: `T1.7` (Effort: `MEDIUM` — Gemini Helium `Medium`)

- **[2027-01-01] T1.4 (DONE · Effort: MEDIUM)**
  - **Files**: `crates/db/{Cargo.toml,src/{pagination,hospitals,lib}.rs}`, `crates/services/src/{hospitals,lib}.rs`, `crates/api/{Cargo.toml,src/{hospitals,error,lib,auth,rbac}.rs}`, `crates/server/src/main.rs`, `docs/PROGRESS.md`
  - **Verified**: `cargo test -p ayobantu-api hospitals` (3/3 passed); `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` (43/43 passed, exit 0)
  - **Notes/Gotchas**: Cursor pagination reusable `Cursor`/`CursorPage` (base64 URL-safe no-pad) di `crates/db/src/pagination.rs`; `HospitalRepo`/`WardRepo` mencatat `AuditLogRepo::record` transaksional pada create/update/soft-delete (`is_active = FALSE` agar aman FK); `ValidationError` mengembalikan HTTP `400`.
  - **Next Suggested**: `T1.5` (Effort: `LOW` — Gemini Helium `Low`)

- **[2027-01-01] T1.3 (DONE · Effort: HIGH)**
  - **Files**: `Cargo.toml`, `Cargo.lock`, `crates/db/src/{audit,users,pool,lib}.rs`, `crates/services/src/auth/{totp,config,mod}.rs`, `crates/api/src/{auth,rbac,error,lib}.rs`, `crates/web/src/{totp,csrf,lib}.rs`, `crates/server/src/main.rs`, `docs/PROGRESS.md`
  - **Verified**: `cargo test -p ayobantu-api totp && cargo test -p ayobantu-db audit` (6/6 passed); `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` (36/36 passed, exit 0); anti-PUB audit clean
  - **Notes/Gotchas**: Secret TOTP dienkripsi AES-256-GCM (`v1:<nonce>.<ct>`, AAD=`user_id`, key non-hardcoded dari `TOTP_ENCRYPTION_KEY`); `RequireManager`/`RequireAdmin` menolak `403 TOTP_REQUIRED` bila belum aktif/terverifikasi; `AuditLogRepo::record(tx, ...)` append-only mencatat `TOTP_SETUP_INITIATED`, `TOTP_ENABLED`, & `TOTP_VERIFIED` dalam transaksi; Web SSR `/auth/2fa{,/setup,/verify}` + helper `require_web_2fa_session` siap dipakai dashboard.
  - **Next Suggested**: `T1.4` (Effort: `MEDIUM` — Gemini Helium `Medium`)

- **[2027-01-01] T1.2 (DONE · Effort: MEDIUM)**
  - **Files**: `crates/db/src/users.rs`, `crates/services/src/{lib.rs,auth/mod.rs}`, `crates/api/src/{lib,rbac,auth}.rs`, `crates/web/src/csrf.rs`, `docs/PROGRESS.md`
  - **Verified**: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` (26/26 passed, exit 0)
  - **Notes/Gotchas**: `AuthUser` memvalidasi token bearer + status aktif/non-deleted di DB; `RequireManager` memuat `scoped_hospital_ids` dari `user_hospitals` (+ `can_access_hospital`); `DELETE /api/v1/me` menganonimkan PII & menjaga FK riwayat finansial. Enforcement `TotpRequired` pada `RequireManager`/`RequireAdmin` sengaja disiapkan untuk `T1.3`.
  - **Next Suggested**: `T1.3` (Effort: `HIGH` — Gemini Neon `Medium`)

- **[2027-01-01] T1.1 (DONE · Effort: MEDIUM)**
  - **Files**: `Cargo.toml`, `Cargo.lock`, `crates/db/src/users.rs`, `crates/services/src/auth/{mod,config,google,store}.rs`, `crates/api/src/{lib,error,auth}.rs`, `crates/web/src/{lib,csrf}.rs`, `crates/server/src/main.rs`
  - **Verified**: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` (23/23 passed, exit 0)
  - **Notes/Gotchas**: `JwksGoogleVerifier` (RS256 + 1h cache) & `MockGoogleVerifier` (`GOOGLE_AUTH_MOCK_ENABLED`), SHA-256 hashed opaque Bearer tokens di Redis berprefix `ayobantu:`, Web session cookie (`HttpOnly; SameSite=Lax; Secure`) + `csrf_guard` constant-time, rate-limiting pada `POST /api/v1/auth/google`.
  - **Next Suggested**: `T1.2` (Effort: `MEDIUM` — Gemini Helium `Medium`)

- **[2027-01-01] T0.6 (DONE · Effort: MEDIUM)**
  - **Files**: `.github/workflows/ci.yml`, `infra/Dockerfile`, `infra/nginx/ayobantu.conf`, `docs/PROGRESS.md`
  - **Verified**: Ruby YAML parse OK, anti-PUB regex audit OK, `docker compose -f infra/docker-compose.prod.yml config -q` OK, `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` (18/18 passed)
  - **Notes/Gotchas**: `infra/Dockerfile` memasang `curl` + `ca-certificates` di `debian:bookworm-slim` (non-root UID 10001) agar healthcheck `docker-compose.prod.yml` berjalan; Nginx vhost site-only memakai `upstream ayobantu_backend` ke `127.0.0.1:18080` tanpa menyentuh `nginx.conf` global.
  - **Next Suggested**: `T1.1` (Effort: `MEDIUM` — Gemini Helium `Medium`)

- **[2027-01-01] T0.4 & T0.5 (DONE · Effort: LOW)**
  - **Files**: `Cargo.toml`, `crates/db/migrations/20270101000001_initial_schema.sql`, `crates/db/src/{lib,seed}.rs`
  - **Verified**: `cargo check -p ayobantu-db`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p ayobantu-db` (6/6 passed)
  - **Notes/Gotchas**: Fitur `macros` ditambahkan ke `sqlx` di root `Cargo.toml` agar `sqlx::migrate!()` tersedia; migrasi memuat 20 tabel eksak + `uq_payments_pending_amount`, seeder idempoten `ON CONFLICT DO NOTHING` bebas kata terlarang anti-PUB.
  - **Next Suggested**: `T0.6` (Effort: `MEDIUM` — Gemini Helium `Medium`)

- **[2027-01-01] T0.3 (DONE · Effort: MEDIUM)**
  - **Files**: `infra/docker-compose.yml`, `infra/docker-compose.prod.yml`, `Cargo.toml`, `Cargo.lock`, `crates/db/{Cargo.toml,src/{lib,config,pool}.rs}`, `crates/server/{Cargo.toml,src/{main,config}.rs}`
  - **Verified**: `docker compose -f infra/docker-compose.yml config -q`, `docker compose -f infra/docker-compose.prod.yml config -q`, `cargo check -p ayobantu-server`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (16/16 passed)
  - **Notes/Gotchas**: Pool SQLx memakai `connect_lazy` (wajib Tokio context di unit test) agar `/healthz` tetap 200 & `/readyz` mengembalikan 503 bila PG/Redis belum siap; `docker-compose.prod.yml` memakai `env_file` `required: false` & internal `ayobantu_net` tanpa host port DB/Redis.
  - **Next Suggested**: `T0.4` (Effort: `LOW` — Gemini Helium `Low`)

- **[2027-01-01] SYNC · 11-Board Mockup HTML, Side-by-Side VPS & Finance/Margin Module (DONE)**
  - **Files**: `tailwind.config.js`, `crates/web/static/{input.css,icons/*.svg}`, `crates/domain/src/{enums,lib}.rs`, `.env.example`, `docs/{00,01,02,03,04,06,07,PROGRESS}.md`
  - **Verified**: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` (12/12 passed), audit 20 tabel ERD, 60 tiket WBS DAG valid (86,7% LOW+MEDIUM), exact Board 11 palette & Modern Web Guidance.
  - **Notes/Gotchas**: VPS side-by-side port loopback (`18080/15432/16379/19000`) + `REDIS_KEY_PREFIX=ayobantu:`. Tambahan tabel `order_items`, `custom_requests`, dan `financial_transactions` + snapshot HPP `unit_cost_price` & `mdr_fee`.
  - **Next Suggested**: `T0.3` (Effort: `MEDIUM` — Gemini Helium `Medium`)

- **[2027-01-01] T0.2 (DONE · Effort: LOW)**
  - **Files**: `Cargo.toml`, `Cargo.lock`, `crates/domain/Cargo.toml`, `crates/domain/src/{lib,money,enums,error,time}.rs`
  - **Verified**: `cargo fmt -p ayobantu-domain && cargo test -p ayobantu-domain && cargo clippy -p ayobantu-domain --all-targets -- -D warnings` (11/11 passed, exit 0)
  - **Notes/Gotchas**: `Rupiah(i64)` dengan checked arithmetic & format Indonesia, enum FSM `can_transition_to()`, `ApiErrorCode` + `ApiErrorResponse`, dan helper WITA (`Asia/Makassar`).
  - **Next Suggested**: `T0.3` (Effort: `MEDIUM` — Gemini Helium `Medium`)

- **[2027-01-01] T0.1 (DONE · Effort: MEDIUM)**
  - **Files**: `Cargo.toml`, `Cargo.lock`, `.gitignore`, `.env.example`, `tailwind.config.js`, `crates/AGENTS.md`, `crates/{domain,db,payment,services,api,web,worker,server}/`, `crates/web/static/{input.css,htmx.min.js}`
  - **Verified**: `cargo check --workspace && cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` (exit 0)
  - **Notes/Gotchas**: Toolchain `rustc/cargo 1.100.0` (Edition 2024, resolver 3); workspace lints forbid `unsafe`, deny `unwrap_used`/`expect_used`.
  - **Next Suggested**: `T0.2` (Effort: `LOW` — Gemini Helium `Low`)

- **[2027-01-01] SETUP · Multi-Session Documentation & Agent OS (DONE)**
  - **Files**: `AGENTS.md`, `README.md`, `.agents/skills/*/SKILL.md` (5 skills), `docs/00`–`07`, `docs/PROGRESS.md`, `docs/OPEN_DECISIONS.md`, `docs/adr/ADR-001..004`, `docs/templates/*-AGENTS.md`
  - **Verified**: Audit ukuran `AGENTS.md`, validasi YAML frontmatter skills, cek internal links, cek DAG tiket & rasio effort, cek anti-donasi copy.
  - **Notes/Gotchas**: Backend & Web ditetapkan Full-Rust (`Axum + SQLx + Askama + HTMX + Tailwind + utoipa`); Android tetap Kotlin Compose.
  - **Next Suggested**: `T0.1` (Effort: `MEDIUM` — Gemini Helium `Medium`)
