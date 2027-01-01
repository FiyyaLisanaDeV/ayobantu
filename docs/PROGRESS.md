# AyoBantu · Multi-Session Progress Ledger (`PROGRESS.md`)

> **Single Source of Truth** untuk status proyek lintas sesi agent.
> Setiap sesi **WAJIB** membaca file ini di awal dan memperbaruinya (maksimal 5 baris di Handoff Log) di akhir sesi.

## Ringkasan Progres Keseluruhan

- **Fase Saat Ini**: **Sprint 0 — Berjalan (`T0.1`–`T0.2` selesai)**
- **Progres Total**: `2 / 55` tiket selesai (**3,6%**)
- **Tiket Siap Dikerjakan Berikutnya**: **`T0.3`** (*Docker Compose Lokal + Pool `crates/db` + Healthcheck `crates/server`* · Effort: **`MEDIUM`**)

| Sprint | Fokus | Selesai | Total | Progres |
| :--- | :--- | :---: | :---: | :---: |
| **Sprint 0** | Fondasi Cargo Workspace, 17 Tabel DB, Docker & CI | 2 | 6 | 33% |
| **Sprint 1** | Auth Google, RBAC, 2FA, Master Data & Web Publik | 0 | 9 | 0% |
| **Sprint 2** | Orders, Sistem QRIS Sendiri, Webhook & Web Checkout | 0 | 9 | 0% |
| **Sprint 3** | Distribusi FIFO, API Petugas & Dashboard Manager 7 Menu | 0 | 9 | 0% |
| **Sprint 4** | Android Kotlin Compose (Nasabah + Petugas Offline) & FCM | 0 | 9 | 0% |
| **Sprint 5** | Dashboard Admin, Refund, Biaya, Audit, CSV & Hardening | 0 | 7 | 0% |
| **Sprint 6** | Pilot RSUD Abunawas Kendari, Backup, Play Store & Rilis | 0 | 6 | 0% |

---

## Indeks *Golden Patterns* (Acuan Replikasi Tiket `LOW`)

Diisi otomatis ketika tiket *Golden Pattern* selesai dikerjakan:

| Pola | Tiket Asal | Path File Acuan | Status |
| :--- | :---: | :--- | :---: |
| CRUD Rust (Repo SQLx + Service + Axum `utoipa` + `#[sqlx::test]`) | `T1.4` | *(belum dibuat)* | `PENDING` |
| Web SSR Publik (Askama Base Layout + Tailwind Mockup + HTMX) | `T1.7` | *(belum dibuat)* | `PENDING` |
| Dashboard Manager/Admin SSR (Sidebar + 2FA Guard + HTMX Table) | `T3.6` | *(belum dibuat)* | `PENDING` |
| Android Screen + ViewModel + Hilt + Unit Test | `T4.4` | *(belum dibuat)* | `PENDING` |

---

## Status Board Tiket (Sprint 0–6)

Legend: `TODO` · `IN_PROGRESS` · `BLOCKED` · `DONE`

### Sprint 0
- [x] `T0.1` · `DONE` · `MEDIUM` — Scaffold Cargo Workspace (8 Crates) + Scoped AGENTS.md + Tailwind/HTMX Base
- [ ] `T0.2` · `TODO` · `LOW` — Implementasi `crates/domain` (Rupiah, FSM Enums, Error Codes)
- [ ] `T0.3` · `TODO` · `MEDIUM` — Docker Compose Lokal + Pool `crates/db` + Healthcheck `crates/server`
- [ ] `T0.4` · `TODO` · `LOW` — Migrasi SQLx untuk Seluruh 17 Tabel PostgreSQL & Indeks
- [ ] `T0.5` · `TODO` · `LOW` — Seeder Data Awal Pengembangan (RSUD Abunawas + BantuJaga)
- [ ] `T0.6` · `TODO` · `MEDIUM` — GitHub Actions CI + Multi-Stage Dockerfile + Konfigurasi Nginx

### Sprint 1
- [ ] `T1.1` · `TODO` · `MEDIUM` — Modul `auth` (Google JWKS, API Bearer Token, Web Session & CSRF)
- [ ] `T1.2` · `TODO` · `MEDIUM` — RBAC Axum Extractors, Scoping `user_hospitals`, Logout & `/me`
- [ ] `T1.3` · `TODO` · `HIGH` — 2FA TOTP Wajib Manager/Admin & Append-Only `audit_logs` Writer
- [ ] `T1.4` · `TODO` · `MEDIUM` — *Golden Pattern CRUD* (`hospitals` & `wards`)
- [ ] `T1.5` · `TODO` · `LOW` — CRUD `programs` & `packages`
- [ ] `T1.6` · `TODO` · `LOW` — CRUD `story_slides` + Publik `/home` & `/stats` + Export `openapi.yaml`
- [ ] `T1.7` · `TODO` · `MEDIUM` — *Golden Pattern Web SSR* (Layout + Beranda `/`)
- [ ] `T1.8` · `TODO` · `LOW` — Halaman Legal (`/privasi`, `/syarat`, `/hapus-akun`) & Modal Login Google
- [ ] `T1.9` · `TODO` · `LOW` — Verifikasi & Audit Integrasi Sprint 1

### Sprint 2
- [ ] `T2.1` · `TODO` · `MEDIUM` — Modul `order` Backend (Harga Server, Idempotency-Key, Anti-IDOR)
- [ ] `T2.2` · `TODO` · `HIGH` — `crates/payment` (`PaymentGateway`, `OwnQrisGateway`, `MockQrisGateway`, Kode Unik Rp1–999)
- [ ] `T2.3` · `TODO` · `HIGH` — Webhook `POST /api/v1/webhooks/qris` (HMAC-SHA256, Idempoten, `LATE_REVIEW`)
- [ ] `T2.4` · `TODO` · `MEDIUM` — `crates/worker` (Expiry 15m & Rekonsiliasi QRIS 10m)
- [ ] `T2.5` · `TODO` · `MEDIUM` — Endpoint Pembayaran Nasabah & QR SVG Generator
- [ ] `T2.6` · `TODO` · `MEDIUM` — Web SSR `/program/{slug}` (Form Pesan Mockup A2)
- [ ] `T2.7` · `TODO` · `MEDIUM` — Web SSR `/bayar/{code}` (QRIS, Countdown & HTMX Polling)
- [ ] `T2.8` · `TODO` · `LOW` — Web SSR `/pesanan` & `/pesanan/{code}` (Riwayat, Nota & Linimasa)
- [ ] `T2.9` · `TODO` · `HIGH` — Suite Uji Konkurensi & Integritas Pembayaran (`QA-01/05/06/07/08`)

### Sprint 3
- [ ] `T3.1` · `TODO` · `HIGH` — Engine Alokasi FIFO & Penjadwalan (`SELECT ... FOR UPDATE` + `daily_quota`)
- [ ] `T3.2` · `TODO` · `MEDIUM` — Storage S3 Privat (Validasi Upload, Strip EXIF Server, Presigned URL)
- [ ] `T3.3` · `TODO` · `MEDIUM` — API Petugas Antar (`/courier/tasks`, `/start`, `/proofs` `client_uuid`)
- [ ] `T3.4` · `TODO` · `MEDIUM` — Engine Verifikasi & Penolakan Bukti (Anti-Self-Verify & Serah Kurang)
- [ ] `T3.5` · `TODO` · `MEDIUM` — API Dashboard Manager & Worker SLA (>5d / >7d)
- [ ] `T3.6` · `TODO` · `MEDIUM` — *Golden Pattern Dashboard* (`/manager` Hari Ini 30s Live & `/manager/antrean`)
- [ ] `T3.7` · `TODO` · `MEDIUM` — Dashboard Manager SSR (`/jadwal`, `/petugas`, `/verifikasi`)
- [ ] `T3.8` · `TODO` · `LOW` — Dashboard Manager SSR (`/kendala`, `/laporan`)
- [ ] `T3.9` · `TODO` · `HIGH` — Suite Uji Konkurensi Distribusi & Keamanan RBAC (`QA-02/03/04/09`)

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

### Sprint 5
- [ ] `T5.1` · `TODO` · `MEDIUM` — Workflow Refund Penuh (Ajukan → Setujui + Bukti S3)
- [ ] `T5.2` · `TODO` · `LOW` — Modul Biaya (`expenses`) & API Viewer `audit_logs`
- [ ] `T5.3` · `TODO` · `LOW` — Ekspor CSV Streaming Admin & Moderasi Pesan Penerima
- [ ] `T5.4` · `TODO` · `LOW` — Dashboard Admin SSR: CRUD `programs`, `packages`, `slides`
- [ ] `T5.5` · `TODO` · `LOW` — Dashboard Admin SSR: CRUD `hospitals`, `wards`, `users` + `user_hospitals`
- [ ] `T5.6` · `TODO` · `LOW` — Dashboard Admin SSR: `/refunds`, `/expenses`, `/audit-logs`, `/reports`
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

- **[2027-01-01] T0.2 (DONE · Effort: LOW)**
  - **Files**: `Cargo.toml`, `Cargo.lock`, `crates/domain/Cargo.toml`, `crates/domain/src/{lib,money,enums,error,time}.rs`
  - **Verified**: `cargo fmt -p ayobantu-domain && cargo test -p ayobantu-domain && cargo clippy -p ayobantu-domain --all-targets -- -D warnings` (11/11 passed, exit 0)
  - **Notes/Gotchas**: `Rupiah(i64)` dengan checked arithmetic & format Indonesia, 9 enum + FSM `can_transition_to()`, `ApiErrorCode` + `ApiErrorResponse`, dan helper WITA (`Asia/Makassar`). `thiserror` belum dipakai sampai `AppError` di `services`/`db`.
  - **Next Suggested**: `T0.3` (Effort: `MEDIUM` — Gemini Helium `Medium`)

- **[2027-01-01] T0.1 (DONE · Effort: MEDIUM)**
  - **Files**: `Cargo.toml`, `Cargo.lock`, `.gitignore`, `.env.example`, `tailwind.config.js`, `crates/AGENTS.md`, `crates/{domain,db,payment,services,api,web,worker,server}/`, `crates/web/static/{input.css,htmx.min.js}`
  - **Verified**: `cargo check --workspace && cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` (exit 0)
  - **Notes/Gotchas**: Toolchain `rustc/cargo 1.100.0` (Edition 2024, resolver 3); workspace lints forbid `unsafe`, deny `unwrap_used`/`expect_used`. `cargo` prints `unused_dependencies` warnings until crates import each other in `T0.2+`.
  - **Next Suggested**: `T0.2` (Effort: `LOW` — Gemini Helium `Low`)

- **[2027-01-01] SETUP · Multi-Session Documentation & Agent OS (DONE)**
  - **Files**: `AGENTS.md`, `README.md`, `.agents/skills/*/SKILL.md` (5 skills), `docs/00`–`07`, `docs/PROGRESS.md`, `docs/OPEN_DECISIONS.md`, `docs/adr/ADR-001..004`, `docs/templates/*-AGENTS.md`
  - **Verified**: Audit ukuran `AGENTS.md`, validasi YAML frontmatter skills, cek internal links, cek DAG 55 tiket & rasio effort (85,5% LOW+MEDIUM), cek anti-donasi copy.
  - **Notes/Gotchas**: Backend & Web ditetapkan Full-Rust (`Axum + SQLx + Askama + HTMX + Tailwind + utoipa`) untuk performa maksimal; Android tetap Kotlin Compose. Semua PDF telah ditranskripsi penuh ke Markdown.
  - **Next Suggested**: `T0.1` (Effort: `MEDIUM` — Gemini Helium `Medium`)
