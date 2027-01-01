# AyoBantu · BantuJaga

Platform web dan Android untuk pemesanan dan pengantaran paket air mineral kemasan (**3 botol × 1,5 L**, Rp30.000) bagi penjaga pasien di bangsal RSUD. Pilot awal dilaksanakan di **RSUD Abunawas Kendari**.

## Arsitektur Singkat

Proyek ini dibangun sebagai **Monorepo Full-Rust + Android Kotlin** untuk performa maksimal, keamanan tipe (*compile-time safety*), dan konsumsi memori minimal di 1 VPS (4 vCPU, 8 GB RAM):

- **Backend & Web Server (Rust Cargo Workspace)**: `Axum` + `SQLx` (PostgreSQL 16) + `Askama` (Compile-Time SSR) + `HTMX` + `Tailwind CSS` + `utoipa` (OpenAPI) + `Redis` + `Tokio` Worker, dikompilasi menjadi single binary `ayobantu-server`.
  - Melayani **REST API `/api/v1/*`**, **Web Publik (`/`)**, **Dashboard Manager (`/manager/*`)**, dan **Dashboard Admin (`/admin/*`)**.
- **Mobile App (Android)**: Kotlin + Jetpack Compose + Hilt + Room + WorkManager (offline-first untuk petugas antar) + CameraX + Credential Manager (Google Sign-In) + FCM.
- **Pembayaran**: Sistem **QRIS sendiri** di balik trait Rust `PaymentGateway` (kode unik Rp1–999 + verifikasi HMAC-SHA256 + job rekonsiliasi 10 menit).

## Indeks Dokumentasi

| Dokumen | Isi |
| :--- | :--- |
| [AGENTS.md](./AGENTS.md) | Konstitusi proyek, *hard guardrails*, dan protokol wajib multi-sesi |
| [docs/PROGRESS.md](./docs/PROGRESS.md) | Status progres real-time lintas sesi, *Golden Patterns*, dan log handoff |
| [docs/OPEN_DECISIONS.md](./docs/OPEN_DECISIONS.md) | 5 keputusan bisnis terbuka & *engineering defaults* berbasis konfigurasi |
| [docs/00-product-and-specs.md](./docs/00-product-and-specs.md) | Konsolidasi PRD v0.1 + Tech Spec v0.2 + pivot Rust + aturan copywriting legal |
| [docs/01-architecture.md](./docs/01-architecture.md) | Desain Cargo Workspace, keamanan/auth/2FA, S3 privat, infra Docker/VPS & CI |
| [docs/02-database-erd.md](./docs/02-database-erd.md) | Skema lengkap 17 tabel PostgreSQL, indeks, constraint, dan state machine |
| [docs/03-api-contract.md](./docs/03-api-contract.md) | Kontrak REST API `/api/v1`, rute SSR/HTMX, error codes, dan trait QRIS |
| [docs/04-ui-ux-design-system.md](./docs/04-ui-ux-design-system.md) | Design tokens (dari Mockup PDF) + spesifikasi layar Web & Android |
| [docs/05-testing-and-qa.md](./docs/05-testing-and-qa.md) | Strategi test (`#[sqlx::test]`, concurrency, IDOR, E2E) & gerbang rilis |
| [docs/06-model-effort-strategy.md](./docs/06-model-effort-strategy.md) | Analisis & mapping tugas ke model/effort (`Low`/`Medium`/`High`) + prompt template |
| [docs/07-roadmap-and-tasks.md](./docs/07-roadmap-and-tasks.md) | Backlog WBS Sprint 0–6 (~54 tiket atomik siap eksekusi 1 sesi per tiket) |
| [docs/adr/](./docs/adr/) | Architecture Decision Records (ADR-001 s.d. ADR-004) |

## Cara Memulai Sesi Agent Baru (Hemat Kuota Mingguan)

1. Buka [docs/PROGRESS.md](./docs/PROGRESS.md) untuk melihat tiket berikutnya yang siap dikerjakan.
2. Cek label **Effort Tier** tiket tersebut (`LOW`, `MEDIUM`, atau `HIGH`) di [docs/07-roadmap-and-tasks.md](./docs/07-roadmap-and-tasks.md).
3. Pilih model/effort yang sesuai menggunakan panduan [docs/06-model-effort-strategy.md](./docs/06-model-effort-strategy.md) (misalnya **Gemini Helium Low** untuk `LOW`, **Gemini Helium Medium** untuk `MEDIUM`, dan **Gemini Neon Medium/High** hanya untuk tiket `HIGH`).
4. Salin **Session Starter Prompt** dari `docs/06-model-effort-strategy.md` dan masukkan nomor tiket (mis. `T0.1`).