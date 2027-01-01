# 01 · Arsitektur Sistem Full-Rust & Infrastruktur — AyoBantu

## 1. Gambaran Besar Arsitektur

AyoBantu dibangun sebagai **Monorepo Full-Rust Modular Monolith + Android Kotlin**, dikompilasi menjadi satu binary produksi (`ayobantu-server`) untuk performa maksimal dan konsumsi sumber daya minimal di 1 VPS (4 vCPU, 8 GB RAM).

```mermaid
flowchart LR
    AND["Android APK (Kotlin Compose)"] -->|"JSON REST + Bearer"| SRV
    WEB["Browser (Publik, Manager, Admin)"] -->|"SSR HTML + HTMX + Cookie"| SRV
    QRIS["Sistem QRIS Sendiri"] -- "Webhook HMAC-SHA256" --> SRV

    subgraph SRV["ayobantu-server (Single Rust Binary)"]
        W["ayobantu-web (Askama + HTMX)"]
        A["ayobantu-api (Axum /api/v1 + utoipa)"]
        S["ayobantu-services (Business Modules)"]
        P["ayobantu-payment (PaymentGateway)"]
        D["ayobantu-domain (Rupiah, FSM, Rules)"]
        DB["ayobantu-db (SQLx PG + Locks)"]
    end

    SRV --> PG[("PostgreSQL 16")]
    SRV --> RD[("Redis 7")]
    SRV --> S3[("S3 Private Bucket")]
    WRK["ayobantu-worker (Tokio Jobs)"] --> PG
    WRK --> RD
    WRK --> FCM["Firebase Cloud Messaging"]
    WRK --> QRIS
```

### Mengapa Full-Rust (`Axum + SQLx + Askama + HTMX`)?
1. **Performa Nyata Tertinggi**: Template `Askama` dikompilasi menjadi kode Rust native (`Display`), menghasilkan TTFB < 15 ms dan payload HTML+CSS+HTMX < 30 KB (tanpa unduhan/hidrasi WASM 200–500 KB di jaringan 3G/4G Kendari).
2. **Efisiensi RAM VPS**: Server Rust hanya memakai ~30–60 MB RAM saat idle, menyisakan > 6 GB RAM bagi PostgreSQL (`shared_buffers` & cache halaman) dan Redis.
3. **Compile-Time Safety untuk Multi-Sesi Agent**: `rustc`, `SQLx` (validasi SQL), `Askama` (validasi template), dan `utoipa` (sinkronisasi OpenAPI) menangkap bug tipe, kolom DB, dan template sebelum runtime dalam hitungan detik.

## 2. Struktur Monorepo & Cargo Workspace

```text
ayobantu/
├── Cargo.toml                   # Cargo Workspace (Edition 2024, MSRV 1.85+)
├── AGENTS.md                    # Always-on root constitution (<4 KB)
├── .agents/skills/              # Progressive-disclosure agent skills
├── docs/                        # Dokumentasi spesifikasi, ADR, WBS & PROGRESS.md
│   └── api/openapi.yaml         # Generated otomatis dari crate ayobantu-api (utoipa)
├── crates/
│   ├── AGENTS.md                # Scoped Rust rules (disalin dari docs/templates/rust-AGENTS.md)
│   ├── domain/                  # Pure Rust: Rupiah(i64), FSM enums, error codes, shared DTOs
│   ├── db/                      # SQLx pool, migrations/, repos, SELECT FOR UPDATE, audit_logs
│   ├── payment/                 # PaymentGateway trait, OwnQrisGateway, MockQrisGateway, HMAC
│   ├── services/                # Auth (Google JWKS, TOTP), Catalog, Content, Order, Distribution, Refund, Report, S3, FCM
│   ├── api/                     # Axum REST /api/v1, RBAC extractors, rate limit, utoipa OpenAPI
│   ├── web/                     # Axum SSR + Askama templates + HTMX partials + Tailwind assets
│   ├── worker/                  # Background jobs: QRIS reconcile 10m, expiry 1m, SLA 5d/7d, FCM dispatch
│   └── server/                  # Binary entrypoint (HTTP server + optional embedded worker + graceful shutdown)
├── android/
│   ├── AGENTS.md                # Scoped Android rules (disalin dari docs/templates/android-AGENTS.md)
│   ├── app/                     # Entrypoint APK, Hilt graph, NavHost, FCM service
│   ├── core/                    # :core:network, :core:db (Room), :core:ui (Compose theme)
│   └── feature/                 # :feature:home, :feature:order, :feature:courier, :feature:account
└── infra/
    ├── Dockerfile               # Multi-stage build (cargo-chef + debian-slim/distroless)
    ├── docker-compose.yml       # Postgres 16, Redis 7, MinIO (local S3), server, worker
    ├── nginx/                   # Reverse proxy, TLS, gzip/brotli, upload size limit, security headers
    ├── scripts/                 # Backup PG harian ke S3 offsite, uji restore, export OpenAPI
    └── .github/workflows/       # CI: rust fmt/clippy/test, tailwind build, android unit test & lint
```

## 3. Batas Modul di `crates/services` (Modular Monolith)
Selaras dengan Tech Spec §3, logika bisnis dibagi menjadi 7 modul jelas dengan batas tanggung jawab tegas:
1. **`auth`**: Verifikasi Google ID Token via Google JWKS (cache key di memori/Redis), pembuatan akun otomatis (`role = customer`), manajemen sesi Web (Redis cookie) & token API Android (opaque SHA-256 hashed token di tabel/Redis), 2FA TOTP (`totp-rs`) untuk `manager`/`admin`, penghapusan akun (`/me`), manajemen `device_tokens`.
2. **`catalog`**: CRUD `programs` (campaign), `packages`, `hospitals`, `wards`; query katalog publik & rekap agregat.
3. **`content`**: CRUD `story_slides` (slide beranda & per program), moderasi `orders.recipient_message`.
4. **`order`**: Pembuatan pesanan idempoten (`Idempotency-Key`), kalkulasi harga server-side (`Rupiah(i64)`), pelacakan & nota nasabah, validasi kepemilikan anti-IDOR.
5. **`payment`**: Orkestrasi `PaymentGateway`, alokasi `unique_code` Rp1–999, proses webhook HMAC + `payment_events`, antrean tinjau pembayaran terlambat (`LATE_REVIEW`), verifikasi manual cadangan, pengajuan & persetujuan `refunds`.
6. **`distribution`**: Antrean FIFO, penjadwalan `distributions` + `allocations` dengan `SELECT ... FOR UPDATE` & kuota harian RS, aksi kurir (`start`, unggah `delivery_proofs` idempoten `client_uuid`), verifikasi/penolakan bukti (anti-self-verify), penanganan serah kurang & pembatalan.
7. **`report`**: Agregasi metrik Dashboard Hari Ini, SLA > 5 hari / > 7 hari, streaming ekspor CSV (`orders`, `distributions`, `finance`), pencatatan `expenses`, serta tampilan `audit_logs`.

## 4. Keamanan, Privasi & Autentikasi

| Aspek | Implementasi Rust |
| :--- | :--- |
| **Google Sign-In** | Verifikasi JWT RS256 menggunakan Google JWKS resmi (`aud == GOOGLE_CLIENT_ID`, `iss`, `exp`). Jangan pernah percaya email/sub mentah dari klien. |
| **Web Auth** | Session ID acak 256-bit di Redis, cookie `HttpOnly; Secure; SameSite=Lax`, plus proteksi CSRF (double-submit / synchronizer token per sesi) untuk seluruh POST/PATCH/DELETE & HTMX mutasi. |
| **Android API Auth** | Opaque bearer token (disimpan hash SHA-256 di DB/Redis), rotasi saat login, pencabutan otomatis + hapus `device_tokens` saat logout. |
| **2FA Manager & Admin** | TOTP (RFC 6238, `totp-rs`) + recovery codes terenkripsi. Extractor `RequireManager` & `RequireAdmin` menolak akses jika `totp_verified_in_session == false`. |
| **Rate Limiting** | Token-bucket berbasis Redis (`tower_governor` / custom Axum middleware) pada `/auth/google`, `POST /orders`, dan `/webhooks/qris`. |
| **Object Storage Privat** | Foto bukti serah & struk biaya disimpan di bucket S3 **privat** (tidak publik). Akses gambar hanya melalui **presigned GET URL berumur pendek (15 menit)** yang diverifikasi otorisasinya oleh server. Retensi foto: 12 bulan (kebijakan lifecycle bucket). |
| **Upload Hardening** | Batas ukuran unggah foto bukti maks 1 MB di Nginx & Axum (Android mengompres ≤ 500 KB), validasi magic bytes JPEG/WebP, dan verifikasi ulang/strip EXIF di server sebagai lapisan pertahanan kedua (*defense-in-depth*). |
| **Audit Trail** | Setiap perubahan status dana, alokasi, verifikasi bukti, refund, dan perubahan role wajib mencatat baris baru di `audit_logs` (*append-only*, tanpa endpoint update/delete). |

## 5. Lingkungan, Deployment Side-by-Side VPS & Operasional

Proyek ini akan di-deploy **langsung ke VPS produksi berjalan side-by-side bersama proyek lain**. Seluruh konfigurasi infra wajib memenuhi prinsip **Good Neighbor (Zero Conflict)**:

- **Lingkungan**: `local` (Docker Compose + `MockQrisGateway` + MinIO), `staging` (QRIS mode uji/sandbox), `production` (VPS produksi side-by-side).
- **Isolasi Port & Jaringan (Anti-Bentrok)**:
  - **DILARANG** mengekspos port default (`80`, `443`, `5432`, `6379`, `8080`, `9000`) ke `0.0.0.0`.
  - `ayobantu-server` hanya bind ke loopback **`127.0.0.1:${AYOBANTU_HTTP_PORT:-18080}:8080`** (di balik reverse proxy Nginx/Caddy host melalui vhost domain khusus, **tanpa** menyentuh konfigurasi global Nginx proyek lain).
  - PostgreSQL & Redis di produksi berjalan di internal Docker network `ayobantu_net` tanpa host port binding (atau mendukung **Mode Shared Host DB/Redis** via `DATABASE_URL` terpisah + prefix wajib `REDIS_KEY_PREFIX=ayobantu:`).
  - Di lingkungan lokal, port host memakai offset unik (`15432`, `16379`, `19000`, `19001`, `18080`) agar aman di mesin yang menjalankan proyek lain.
- **Isolasi Resource & Log Rotation (Docker Compose Produksi)**:
  - `COMPOSE_PROJECT_NAME=ayobantu`, semua container/volume/network berprefix `ayobantu_`.
  - Batas memori eksplisit agar tidak mengganggu proyek tetangga: `ayobantu-server` (`256m`), `ayobantu-worker` (`128m`), `ayobantu-postgres` (`1g`), `ayobantu-redis` (`256m`, `maxmemory 192mb allkeys-lru`).
  - Wajib `logging: driver: json-file` dengan `max-size: "10m"`, `max-file: "5"` pada setiap service agar disk VPS tidak penuh.
- **2 Mode Deployment Didukung Out-of-the-Box**:
  1. **Mode A — Self-Contained Compose (Direkomendasikan)**: `docker-compose.prod.yml` menjalankan `server` + `worker` + `postgres` + `redis` terisolasi penuh; Nginx host hanya menambah 1 file site `sites-available/ayobantu.conf` → `proxy_pass http://127.0.0.1:18080`.
  2. **Mode B — Shared Host DB/Redis**: Hanya menjalankan `server` + `worker` (Docker atau `systemd` single binary) yang terhubung ke PostgreSQL (database & role khusus `ayobantu`) dan Redis host (prefix `ayobantu:`).
- **Observabilitas**:
  - Structured JSON logging via `tracing` + `tracing-subscriber`.
  - Error tracking via **Sentry Rust SDK (`sentry`)**.
  - Endpoint `/healthz` (liveness) & `/readyz` (cek koneksi PostgreSQL + Redis) untuk uptime check eksternal.
  - Alarm otomatis (Telegram/Webhook/Sentry alert) jika webhook QRIS gagal, terjadi `AMOUNT_MISMATCH`, pembayaran masuk pasca-`EXPIRED`, atau worker queue menumpuk.
- **Backup & Recovery**:
  - `pg_dump --format=custom` harian via cron terenkripsi ke bucket S3 di luar VPS (*offsite*).
  - **Target RPO**: 24 jam · **Target RTO**: 4 jam.
  - Uji restore otomatis/terjadwal bulanan ke database staging untuk memastikan integritas dump.

## 6. Dependensi Crate Rust Rekomendasi (Teruji & Stabil)
- **Web & HTTP**: `axum`, `tower`, `tower-http` (compression, trace, cors, limit), `askama`, `askama_axum` (atau `askama` trait impl), `utoipa`, `utoipa-swagger-ui` (non-prod only).
- **Database & Cache**: `sqlx` (`runtime-tokio`, `tls-rustls`, `postgres`, `uuid`, `chrono`, `json`, `migrate`), `redis` / `deadpool-redis`.
- **Auth & Crypto**: `jsonwebtoken`, `totp-rs`, `hmac`, `sha2`, `subtle`, `rand`, `argon2` (untuk secret/recovery code), `base64`.
- **Domain & Utils**: `serde`, `serde_json`, `chrono`, `chrono-tz`, `uuid`, `thiserror`, `anyhow`, `csv`, `validator`.
- **Cloud & Infra**: `reqwest` (`rustls-tls` untuk Google JWKS, QRIS API, FCM HTTP v1), `aws-sdk-s3` (S3 & MinIO compatible), `tracing`, `tracing-subscriber`, `sentry`.
