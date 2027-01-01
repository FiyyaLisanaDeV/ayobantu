# 07 · Master Roadmap & Backlog Tiket Atomik (Sprint 0–6)

> Total: **60 tiket atomik** — dirancang agar **1 tiket = 1 sesi agent** (sekitar 15–45 menit eksekusi fokus).
> Distribusi Effort: **24 `LOW` (40,0%)** · **28 `MEDIUM` (46,7%)** · **8 `HIGH` (13,3%)** → **86,7% pada `LOW` + `MEDIUM`**.

## Peta Dependensi Tingkat Sprint

```mermaid
flowchart LR
    S0["Sprint 0: Foundation & DB (T0.1-T0.6)"] --> S1["Sprint 1: Auth, Master & Home (T1.1-T1.9)"]
    S1 --> S2["Sprint 2: Order, QRIS & Custom Req (T2.1-T2.10)"]
    S2 --> S3["Sprint 3: Distribusi, Kanban & Manager (T3.1-T3.10)"]
    S2 --> S4["Sprint 4: Android Nasabah & Petugas (T4.1-T4.10)"]
    S3 --> S4
    S3 --> S5["Sprint 5: Admin, Finance/Margin & QA (T5.1-T5.9)"]
    S4 --> S5
    S5 --> S6["Sprint 6: Pilot RSUD & Rilis (T6.1-T6.6)"]
```

---

## Sprint 0 · Fondasi Monorepo Rust, Database & CI (Target: Minggu 1)

### `T0.1` · Scaffold Cargo Workspace (8 Crates) + Scoped `AGENTS.md` + Tailwind/HTMX Base
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: Root, `crates/*` · **Dep**: `-`
- **Konteks Wajib**: `docs/01-architecture.md`, `docs/templates/rust-AGENTS.md`
- **Deliverables**:
  - `Cargo.toml` workspace (Edition 2024) dengan 8 member crate: `domain`, `db`, `payment`, `services`, `api`, `web`, `worker`, `server`.
  - Salin `docs/templates/rust-AGENTS.md` ke `crates/AGENTS.md`.
  - Setup Tailwind CSS CLI config (tokens warna Board 11) + aset statis lokal `htmx.min.js` di `crates/web/static/`.
  - `.env.example` lengkap untuk `local`/`staging`/`production`.
- **Verifikasi**: `cargo check --workspace`

### `T0.2` · Implementasi `crates/domain` (Rupiah, FSM Enums, Error Codes)
- **Effort**: `LOW` (Helium `Low`) · **Target**: `crates/domain` · **Dep**: `T0.1`
- **Konteks Wajib**: `docs/02-database-erd.md` §1 & §5, `docs/03-api-contract.md` §1
- **Deliverables**:
  - Newtype `Rupiah(i64)` (aritmetika aman `checked_mul`/`checked_sub`, format `"Rp30.000"`, `serde`, `utoipa::ToSchema`).
  - Enum FSM + `can_transition_to()`: `UserRole`, `ProgramStatus`, `OrderStatus`, `PaymentStatus`, `DistributionStatus`, `ProofStatus`, `RefundStatus`, `MessageModerationStatus`, `CustomRequestStatus`, `TxDirection`, `FinancialTxType`.
  - Struct `ApiErrorResponse { code, message, errors }` & enum `ApiErrorCode`.
  - Helper zona waktu `to_wita(DateTime<Utc>)` dan `wita_date(DateTime<Utc>)`.
  - Unit test lengkap untuk semua transisi valid & ilegal.
- **Verifikasi**: `cargo test -p ayobantu-domain && cargo clippy -p ayobantu-domain -- -D warnings`

### `T0.3` · Docker Compose Side-by-Side (Port Non-Bentrok) + Pool `crates/db` + Healthcheck `crates/server`
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `infra/`, `crates/db`, `crates/server` · **Dep**: `T0.1`
- **Konteks Wajib**: `docs/01-architecture.md` §5
- **Deliverables**:
  - `infra/docker-compose.yml` (lokal, prefix `ayobantu_`, bind `127.0.0.1` port non-bentrok: PG `15432`, Redis `16379`, MinIO `19000`/`19001`) + `infra/docker-compose.prod.yml` (produksi side-by-side: PG/Redis internal network tanpa host port, `ayobantu-server` bind `127.0.0.1:${AYOBANTU_HTTP_PORT:-18080}:8080`, `mem_limit` & log rotation `10m × 5`).
  - Pool `sqlx::PgPool` + `deadpool_redis` (dengan `REDIS_KEY_PREFIX=ayobantu:`) + konfigurasi tervalidasi dari env.
  - Binary `ayobantu-server` dengan `GET /healthz` & `GET /readyz` (cek PG + Redis) dan graceful shutdown.
- **Verifikasi**: `cargo check -p ayobantu-server && docker compose -f infra/docker-compose.yml config && docker compose -f infra/docker-compose.prod.yml config`

### `T0.4` · Migrasi SQLx untuk Seluruh 20 Tabel PostgreSQL & Indeks
- **Effort**: `LOW` (Helium `Low`) · **Target**: `crates/db/migrations/` · **Dep**: `T0.3`
- **Konteks Wajib**: `docs/02-database-erd.md` (seluruh §3 & §4)
- **Deliverables**:
  - File migrasi SQL deterministik untuk 20 tabel (`users`, `programs`, `packages` + `cost_price`/`daily_stock`, `story_slides`, `hospitals`, `wards`, `user_hospitals`, `orders`, `order_items`, `custom_requests`, `payments` + `mdr_fee`, `payment_events`, `distributions`, `allocations`, `delivery_proofs`, `refunds`, `expenses`, `financial_transactions`, `device_tokens`, `audit_logs`).
  - Semua `CHECK` constraint, `UNIQUE`, composite index, dan partial unique index `uq_payments_pending_amount`.
  - Test migrasi berjalan bersih pada database kosong.
- **Verifikasi**: `cargo test -p ayobantu-db`

### `T0.5` · Seeder Data Awal Pengembangan (RSUD Abunawas + BantuJaga)
- **Effort**: `LOW` (Helium `Low`) · **Target**: `crates/db` · **Dep**: `T0.4`
- **Konteks Wajib**: `docs/00-product-and-specs.md` §1, `docs/OPEN_DECISIONS.md`
- **Deliverables**:
  - Binary/subcommand seeder idempoten: `RSUD Abunawas Kendari` (`daily_quota = 50`, 3 bangsal contoh), program `AyoBantu → BantuJaga`, paket `Paket Air Penjaga Pasien` (`3 botol × 1,5 L`, `30000`), 3 `story_slides` beranda, serta akun dev (`admin`, `manager`, `courier`, `customer`).
- **Verifikasi**: `cargo test -p ayobantu-db`

### `T0.6` · GitHub Actions CI + Multi-Stage `Dockerfile` + Site-Only Nginx Vhost
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `.github/workflows/`, `infra/` · **Dep**: `T0.4`
- **Konteks Wajib**: `docs/01-architecture.md` §5, `docs/05-testing-and-qa.md` §1
- **Deliverables**:
  - `.github/workflows/ci.yml`: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (dengan PostgreSQL 16 + Redis 7 service), plus step audit kata terlarang anti-donasi.
  - Multi-stage `infra/Dockerfile` (`cargo-chef` caching) menghasilkan image slim < 80 MB.
  - `infra/nginx/ayobantu.conf` (**site-only vhost** untuk `/etc/nginx/sites-available/ayobantu.conf` agar tidak mengganggu proyek lain di VPS: domain khusus, TLS headers, gzip/brotli, `client_max_body_size 2M`, `proxy_pass http://127.0.0.1:18080`).
- **Verifikasi**: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings`

---

## Sprint 1 · Auth, RBAC, Master Data & Beranda Web Publik (Target: Minggu 2–3)

### `T1.1` · Modul `auth` — Google JWKS Verification, API Bearer Token & Web Session + CSRF
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `crates/services`, `crates/api`, `crates/web` · **Dep**: `T0.4`
- **Konteks Wajib**: `docs/01-architecture.md` §4, `docs/03-api-contract.md` §2.1
- **Deliverables**:
  - Verifier Google ID Token (RS256 via Google JWKS + cache + mock verifier untuk `local`/test).
  - Auto-create user `role = customer` pada login pertama (`google_sub` unik).
  - `POST /api/v1/auth/google` (issue opaque bearer token hash SHA-256 di Redis/DB).
  - Web session cookie (`HttpOnly; Secure; SameSite=Lax`) di Redis + middleware proteksi CSRF untuk seluruh mutasi Web/HTMX.
  - Rate limiting pada `/auth/google`.
- **Verifikasi**: `cargo test -p ayobantu-services auth && cargo test -p ayobantu-api auth`

### `T1.2` · RBAC Axum Extractors, Scoping `user_hospitals`, Logout & Hapus Akun (`/me`)
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `crates/api`, `crates/services` · **Dep**: `T1.1`
- **Konteks Wajib**: `docs/00-product-and-specs.md` §5, `docs/03-api-contract.md` §2.1
- **Deliverables**:
  - Extractors: `AuthUser`, `RequireCustomer`, `RequireCourier`, `RequireManager` (memuat `scoped_hospital_ids` dari `user_hospitals`), `RequireAdmin`.
  - Endpoint `GET /api/v1/me`, `POST /api/v1/auth/logout` (cabut token + hapus `device_tokens`), `DELETE /api/v1/me` (soft-delete + anonimisasi PII sesuai UU PDP & Play Store).
- **Verifikasi**: `cargo test -p ayobantu-api rbac`

### `T1.3` · 2FA TOTP Wajib untuk Manager/Admin & Append-Only `audit_logs` Writer
- **Effort**: `HIGH` (Neon `Medium`) · **Target**: `crates/db`, `crates/services`, `crates/api` · **Dep**: `T1.2`
- **Konteks Wajib**: `docs/01-architecture.md` §4, `docs/02-database-erd.md` §3.1 & §3.17, `docs/03-api-contract.md` §2.1
- **Deliverables**:
  - Enkripsi secret TOTP (AES-GCM/envelope key dari env), endpoint `POST /api/v1/auth/2fa/setup` & `POST /api/v1/auth/2fa/verify` + halaman setup/verifikasi 2FA di Web.
  - Enforcement ketat: `RequireManager` & `RequireAdmin` menolak dengan `403 TOTP_REQUIRED` jika sesi belum lolos 2FA.
  - Helper transaksional `AuditLogRepo::record(tx, actor_id, action, entity, entity_id, before, after)` (append-only).
- **Verifikasi**: `cargo test -p ayobantu-api totp && cargo test -p ayobantu-db audit`

### `T1.4` · *Golden Pattern CRUD* — `hospitals` & `wards` (DB + Service + API + Test)
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `crates/db`, `crates/services`, `crates/api` · **Dep**: `T1.3`
- **Konteks Wajib**: `docs/02-database-erd.md` §3.5–3.6, `docs/03-api-contract.md` §2.2 & §2.7
- **Deliverables**:
  - *Golden Pattern* untuk seluruh modul CRUD berikutnya: repository SQLx dengan cursor pagination, service + audit log, handler Axum beranotasi `#[utoipa::path]`.
  - Endpoint `GET /api/v1/hospitals` (publik) + CRUD `/api/v1/admin/hospitals` & `/api/v1/admin/wards`.
  - Integration test `#[sqlx::test]` lengkap (happy path, validasi `daily_quota`, RBAC 403).
  - Daftarkan file acuan ke tabel *Golden Patterns* di `docs/PROGRESS.md`.
- **Verifikasi**: `cargo test -p ayobantu-api hospitals`

### `T1.5` · CRUD `programs` & `packages` (Replikasi *Golden Pattern* `T1.4`)
- **Effort**: `LOW` (Helium `Low`) · **Target**: `crates/db`, `crates/services`, `crates/api` · **Dep**: `T1.4`
- **Konteks Wajib**: `docs/02-database-erd.md` §3.2–3.3, file Golden Pattern `T1.4`
- **Deliverables**:
  - CRUD `/api/v1/admin/programs` & `/api/v1/admin/packages` + publik `GET /api/v1/programs/{slug}` (termasuk jumlah paket tersalurkan).
  - Anotasi `utoipa` & integration test mengikuti `T1.4`.
- **Verifikasi**: `cargo test -p ayobantu-api programs`

### `T1.6` · CRUD `story_slides` + Publik `/home` & `/stats` + Export `openapi.yaml`
- **Effort**: `LOW` (Helium `Low`) · **Target**: `crates/db`, `crates/services`, `crates/api`, `docs/api/` · **Dep**: `T1.5`
- **Konteks Wajib**: `docs/02-database-erd.md` §3.4, `docs/03-api-contract.md` §2.2, file Golden Pattern `T1.4`
- **Deliverables**:
  - CRUD `/api/v1/admin/slides` + publik `GET /api/v1/home` (slide aktif + campaign aktif + rekap) & `GET /api/v1/stats`.
  - Subcommand/test export `docs/api/openapi.yaml` otomatis dari `utoipa::OpenApi`.
- **Verifikasi**: `cargo test -p ayobantu-api home`

### `T1.7` · *Golden Pattern Web SSR* — Base Layout Askama + Tailwind Tokens + Beranda `/`
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `crates/web` · **Dep**: `T1.6`
- **Konteks Wajib**: `docs/04-ui-ux-design-system.md` §1 & §4, `.agents/skills/rust-web-ssr/SKILL.md`
- **Deliverables**:
  - Base layout Askama (`base.html`), SVG wave header, ilustrasi 3 botol air, header/navigasi, dan sistem toast HTMX.
  - Halaman publik `/` (tanpa login): Story slider (dapat digeser + patuh `prefers-reduced-motion`), card etalase BantuJaga, rekap paket terjual & tersalurkan.
  - Daftarkan sebagai *Golden Pattern Web SSR* di `docs/PROGRESS.md`.
- **Verifikasi**: `cargo test -p ayobantu-web home`

### `T1.8` · Halaman Legal Web (`/privasi`, `/syarat`, `/hapus-akun`) & Modal Login Google
- **Effort**: `LOW` (Helium `Low`) · **Target**: `crates/web` · **Dep**: `T1.7`
- **Konteks Wajib**: `docs/04-ui-ux-design-system.md` §2 (Layar A1) & §4, file Golden Pattern `T1.7`
- **Deliverables**:
  - Halaman `/privasi` (UU PDP & tanpa data pasien), `/syarat` (jual-beli air mineral, nota & refund), `/hapus-akun` (alur konfirmasi hapus akun terautentikasi — wajib Play Store).
  - Halaman/modal `/login` sesuai Mockup Halaman 1 (*"Seteguk segar untuk yang setia menjaga"* + *"Lanjutkan dengan Google"*).
- **Verifikasi**: `cargo test -p ayobantu-web legal`

### `T1.9` · Verifikasi & Audit Integrasi Sprint 1
- **Effort**: `LOW` (Helium `Low`) · **Target**: Workspace · **Dep**: `T1.8`
- **Konteks Wajib**: `docs/05-testing-and-qa.md` §1–2
- **Deliverables**:
  - Lengkapi test akses publik tanpa login, validasi token Google, audit nol kata terlarang di seluruh `crates/web/templates/`, dan update `docs/api/openapi.yaml`.
- **Verifikasi**: `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`

---

## Sprint 2 · Pesanan, Sistem QRIS Sendiri, Webhook & Checkout Web (Target: Minggu 4–5)

### `T2.1` · Modul `order` Backend (Harga Server-Side, `Idempotency-Key`, Anti-IDOR)
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `crates/db`, `crates/services`, `crates/api` · **Dep**: `T1.6`
- **Konteks Wajib**: `docs/02-database-erd.md` §3.8, `docs/03-api-contract.md` §2.3
- **Deliverables**:
  - `POST /api/v1/orders` (wajib header `Idempotency-Key` unik per user; hitung `unit_price` & `total` di server; generator `code` unik `AB-YYMMDD-XXXXXX`; dukungan `hospital_id = NULL`, `is_anonymous`, `recipient_message` → `PENDING_MODERATION`; rate limit).
  - `GET /api/v1/orders` (cursor pagination, hanya milik user) & `GET /api/v1/orders/{code}` (balas `404` bila milik user lain).
- **Verifikasi**: `cargo test -p ayobantu-api orders`

### `T2.2` · `crates/payment` — Port Modul QRIS `GO-PoS` (EMVCo + Matcher), `PaymentGateway` & Penambahan Kode Unik `+Rp1–999`
- **Effort**: `HIGH` (Neon `Medium`/`High`) · **Target**: `crates/payment`, `crates/db` · **Dep**: `T2.1`
- **Konteks Wajib**: `docs/02-database-erd.md` §3.9–3.10, `docs/03-api-contract.md` §4, `docs/adr/ADR-002-qris-own-gateway-unique-code.md`, `.agents/skills/qris-payment-integrity/SKILL.md`
- **Deliverables**:
  - Migrasi SQL aditif `payment_triage_fields` (`payments.{confirmation_source, customer_reported_paid_at}` + `payment_events.{resolved_at, resolved_by, resolution_note}`).
  - Port `emvco.rs` dari `GO-PoS/crates/pos-core/src/qris.rs` (`crc16_ccitt_false`, `parse_tlv`, `convert_static_to_dynamic`, `UniqueCodeStrategy::Add { min, max }`, batas BI `<= Rp10.000.000` pada `payable_amount`) & port `notification_matcher.rs` (7 app merchant resmi Indonesia) ke Rust murni.
  - Trait `PaymentGateway` + `OwnQrisGateway` + `MockQrisGateway`.
  - Alokator penambahan `unique_code` (`amount = order.total + unique_code`, rentang `QRIS_UNIQUE_CODE_MIN..=MAX` default `1..=999`): cooldown 24 jam, partial unique index `uq_payments_pending_amount`, retry collision `23505` (maks 10×) → `PAYMENT_UNIQUE_CODE_EXHAUSTED`.
- **Verifikasi**: `cargo test -p ayobantu-payment`

### `T2.3` · Webhook Dual-Format `POST /api/v1/webhooks/qris` + Heartbeat Relay (HMAC-SHA256, Idempoten & `LATE_REVIEW`)
- **Effort**: `HIGH` (Neon `Medium`/`High`) · **Target**: `crates/payment`, `crates/api`, `crates/services` · **Dep**: `T2.2`
- **Konteks Wajib**: `.agents/skills/qris-payment-integrity/SKILL.md`, `docs/03-api-contract.md` §2.4
- **Deliverables**:
  - Ekstraksi raw bytes body + verifikasi HMAC-SHA256 *constant-time* (`subtle`) + replay window ±300 dtk + rate limit.
  - Mendukung dual-format (`merchant_relay` lewat `notification_matcher.rs` & `structured_acquirer` siap SNAP BI) + endpoint `POST /api/v1/webhooks/qris/heartbeat` (tulis Redis `ayobantu:qris:relay:heartbeat`).
  - Pipeline transaksi tunggal: `INSERT INTO payment_events ... ON CONFLICT (event_key) DO NOTHING`, `SELECT ... FOR UPDATE`, validasi `paid_amount == payment.amount` (`AMOUNT_MISMATCH` / `UNMATCHED`), transisi `PENDING → PAID` (+ publish Redis Pub/Sub `ayobantu:payment:paid:{id}`) atau `EXPIRED → LATE_REVIEW`, tulis `audit_logs`, selalu balas `200 OK` pada duplikat.
- **Verifikasi**: `cargo test -p ayobantu-api webhook`

### `T2.4` · `crates/worker` — Job Kedaluwarsa 15 Menit, Rekonsiliasi 10 Menit & Relay Heartbeat Watchdog 5 Menit
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `crates/worker`, `crates/payment` · **Dep**: `T2.3`
- **Konteks Wajib**: `docs/02-database-erd.md` §5, `.agents/skills/qris-payment-integrity/SKILL.md` §4
- **Deliverables**:
  - Loop scheduler Tokio dengan advisory lock PostgreSQL (aman bila restart/multi-instance).
  - Expiry job (tiap 1 menit): ubah `payments` & `orders` `PENDING` lewat `expired_at` menjadi `EXPIRED`.
  - Reconciliation job (tiap 10 menit): cek `PaymentGateway::get_status()` untuk payment `PENDING` / baru `EXPIRED`, proses lewat pipeline idempoten yang sama dengan webhook.
  - Relay Heartbeat Watchdog: cek `ayobantu:qris:relay:heartbeat`; bila `listener_connected == false` atau ping > 5 menit, kirim alert operasional.
- **Verifikasi**: `cargo test -p ayobantu-worker payment`

### `T2.5` · Endpoint Pembayaran Nasabah (`/payments`, `/qr.png`, `/report-paid`, SSE `/events`) & QR Generator
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `crates/api`, `crates/services` · **Dep**: `T2.2`
- **Konteks Wajib**: `docs/03-api-contract.md` §2.3
- **Deliverables**:
  - `POST /api/v1/orders/{code}/payments` (reuse payment `PENDING` aktif atau buat baru dengan `+unique_code`), `GET /api/v1/orders/{code}/payment-status`, `GET /api/v1/orders/{code}/payments/qr.png` (unduh PNG untuk skenario 1 HP), `POST /api/v1/orders/{code}/payments/report-paid` (hanya set `customer_reported_paid_at`, rate-limited, **tidak pernah** set `PAID`), dan SSE `GET /api/v1/payments/{id}/events` (Redis Pub/Sub).
  - Helper render `qr_string` menjadi SVG & PNG tajam di server untuk Web SSR & Android.
- **Verifikasi**: `cargo test -p ayobantu-api payments`

### `T2.6` · Web SSR `/program/{slug}` (Form Pesan Sesuai Mockup A2)
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `crates/web` · **Dep**: `T1.8`, `T2.1`
- **Konteks Wajib**: `docs/04-ui-ux-design-system.md` §2 (Layar A2) & §4, file Golden Pattern `T1.7`
- **Deliverables**:
  - Halaman detail program & form pemesanan: kartu harga `3 botol × 1,5 L · Rp30.000`, pemilih RS + *"Di mana saja dibutuhkan"*, stepper `− 2 +` (vanilla JS ringan), opsi `is_anonymous` & `recipient_message`, tombol pill kuning *"Kirim N paket · Rp..."*.
  - Guest-first: bila belum login saat submit, simpan draft di session & arahkan ke `/login?next=...` lalu lanjutkan otomatis.
- **Verifikasi**: `cargo test -p ayobantu-web program_order`

### `T2.7` · Web SSR `/bayar/{code}` (QRIS + Kode Unik, Unduh PNG, SSE Instan & HTMX Fallback)
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `crates/web` · **Dep**: `T2.5`, `T2.6`
- **Konteks Wajib**: `docs/04-ui-ux-design-system.md` §2 (Layar A3) & §4, `.agents/skills/rust-web-ssr/SKILL.md`
- **Deliverables**:
  - Header navy + rincian transparan (`Subtotal + Kode unik verifikasi = Total dibayar`, mis. `Rp60.137`) + tombol **Salin Nominal** + countdown `Selesaikan dalam 14:59` (`tabular-nums`).
  - Kartu QR SVG + tombol **Simpan Gambar QRIS (PNG)** + SSE `/api/v1/payments/{id}/events` dengan fallback HTMX polling `GET /bayar/{code}/status` (`every 5s`, stop dengan HTTP `286` & redirect/swap otomatis ke `/pesanan/{code}` saat `PAID`).
  - Tombol sekunder **"Saya Sudah Bayar, Bantu Cek"** (+ tautan WA CS dari `SUPPORT_WHATSAPP_NUMBER`); tombol VA disembunyikan saat `PAYMENT_VA_ENABLED=false`.
- **Verifikasi**: `cargo test -p ayobantu-web pay`

### `T2.8` · Web SSR `/pesanan` & `/pesanan/{code}` (Riwayat, Nota & Linimasa Bukti)
- **Effort**: `LOW` (Helium `Low`) · **Target**: `crates/web` · **Dep**: `T2.7`
- **Konteks Wajib**: `docs/04-ui-ux-design-system.md` §2 (Layar A4) & §4, file Golden Pattern `T1.7`
- **Deliverables**:
  - Daftar `/pesanan` dengan cursor pagination & badge status.
  - Detail `/pesanan/{code}` sesuai Mockup Halaman 4: header status, kartu linimasa 3 centang biru (WITA), kartu foto bukti serah (*"tanpa wajah pasien"*), nota transaksi cetak-ramah, tombol *"Kirim lagi"*.
- **Verifikasi**: `cargo test -p ayobantu-web orders_tracking`

### `T2.9` · Suite Uji Konkurensi & Integritas Pembayaran (`QA-01`, `QA-05`, `QA-06`, `QA-07`, `QA-08`)
- **Effort**: `HIGH` (Neon `Medium`/`High`) · **Target**: `crates/payment`, `crates/api` · **Dep**: `T2.3`, `T2.4`, `T2.5`
- **Konteks Wajib**: `docs/05-testing-and-qa.md` §2 (`QA-01`, `QA-05`, `QA-06`, `QA-07`, `QA-08`)
- **Deliverables**:
  - Test paralel (`tokio::join!`) webhook duplikat, penolakan HMAC/timestamp, `AMOUNT_MISMATCH`, pembayaran pasca-`EXPIRED` masuk `LATE_REVIEW`, alokasi 5 kode unik paralel + cooldown 24 jam, dan anti-IDOR lintas nasabah.
- **Verifikasi**: `cargo test -p ayobantu-payment && cargo test -p ayobantu-api --test '*payment*' --test '*webhook*' --test '*idor*'`

### `T2.10` · Modul Backend Permintaan Khusus (`custom_requests` + Penawaran + Konversi ke `orders`)
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `crates/db`, `crates/services`, `crates/api` · **Dep**: `T2.1`
- **Konteks Wajib**: `docs/02-database-erd.md` §3.19, `docs/03-api-contract.md` §2.7
- **Deliverables**:
  - Endpoint Nasabah `POST/GET /api/v1/custom-requests` & `POST /api/v1/custom-requests/{id}/approve` (validasi belum kedaluwarsa, buat `orders` + `order_items` dengan snapshot `quoted_cost_price` dalam 1 transaksi).
  - Endpoint Admin/Manager `GET /api/v1/admin/custom-requests`, `POST .../quote`, `POST .../reject` + worker auto-expire penawaran lewat `quote_expires_at`.
- **Verifikasi**: `cargo test -p ayobantu-api custom_requests`

---

## Sprint 3 · Distribusi, API Petugas & Dashboard Manager 7 Menu (Target: Minggu 6–7)

### `T3.1` · Engine Alokasi FIFO & Penjadwalan (`SELECT ... FOR UPDATE` + Kuota Harian RS)
- **Effort**: `HIGH` (Neon `Medium`/`High`) · **Target**: `crates/db`, `crates/services`, `crates/api` · **Dep**: `T2.1`, `T1.4`
- **Konteks Wajib**: `docs/02-database-erd.md` §3.11–3.12 & §5, `docs/03-api-contract.md` §2.6
- **Deliverables**:
  - `POST /api/v1/manager/distributions`: transaksi mengunci baris `orders` (`ORDER BY id ASC FOR UPDATE`), validasi cakupan `user_hospitals`, validasi total alokasi aktif ≤ `orders.qty`, validasi total paket terjadwal per RS per tanggal WITA ≤ `hospitals.daily_quota`, tetapkan `hospital_id` bila pesanan *"di mana saja"*, transisi `PAID → ALLOCATED` bila seluruh qty terjadwal, catat `audit_logs`.
  - `PATCH /api/v1/manager/distributions/{id}`: ubah petugas/jam atau batalkan (`CANCELLED` → kembalikan pesanan `ALLOCATED → PAID`).
- **Verifikasi**: `cargo test -p ayobantu-api distributions`

### `T3.2` · Layanan Storage S3 Privat (Upload Validation, Strip EXIF Server-Side & Presigned URL)
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `crates/services` · **Dep**: `T0.3`
- **Konteks Wajib**: `docs/01-architecture.md` §4, `.agents/skills/rust-backend/SKILL.md` §4
- **Deliverables**:
  - Wrapper `StorageService` (`aws-sdk-s3` kompatibel MinIO & S3 produksi).
  - Validasi magic bytes JPEG/WebP, batas ukuran ≤ 1 MB, pembersihan metadata EXIF di server (*defense-in-depth*), upload ke bucket privat.
  - Generator presigned GET URL berumur pendek (15 menit) untuk bukti serah, struk biaya, dan bukti refund.
- **Verifikasi**: `cargo test -p ayobantu-services storage`

### `T3.3` · API Petugas Antar (`/courier/tasks`, `/start`, `/proofs` Idempoten `client_uuid`)
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `crates/api`, `crates/services` · **Dep**: `T3.1`, `T3.2`
- **Konteks Wajib**: `docs/02-database-erd.md` §3.13, `docs/03-api-contract.md` §2.5
- **Deliverables**:
  - `GET /api/v1/courier/tasks` & `GET /api/v1/courier/tasks/{id}` (hanya tugas milik petugas tersebut).
  - `POST /api/v1/courier/tasks/{id}/start` (`SCHEDULED → IN_TRANSIT`).
  - `POST /api/v1/courier/tasks/{id}/proofs` multipart dengan idempotensi `client_uuid` (retry balas `200` dengan bukti existing tanpa menggandakan file/baris DB), ubah distribusi → `HANDED_OVER`.
- **Verifikasi**: `cargo test -p ayobantu-api courier`

### `T3.4` · Engine Verifikasi & Penolakan Bukti (Anti-Self-Verify & Serah Kurang)
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `crates/services`, `crates/api` · **Dep**: `T3.3`
- **Konteks Wajib**: `docs/02-database-erd.md` §3.12–3.13 & §5, `docs/03-api-contract.md` §2.6
- **Deliverables**:
  - `POST /api/v1/manager/proofs/{id}/verify`: cek `user_hospitals`, tolak `403 SELF_VERIFICATION_FORBIDDEN` bila `verified_by == uploaded_by`, perbarui `allocations.delivered_qty` secara FIFO proporsional, transisi order → `DELIVERED` bila lunas diserahkan atau kembali `PAID` bila **serah kurang**, tulis `audit_logs`, antrekan notifikasi FCM ke nasabah.
  - `POST /api/v1/manager/proofs/{id}/reject`: wajib `reject_reason`, distribusi → `REJECTED`, antrekan notifikasi FCM ke petugas.
- **Verifikasi**: `cargo test -p ayobantu-api proof_verify`

### `T3.5` · API Dashboard Manager (`/summary`, `/queue`, `/couriers`, `/issues`, `/manual-verify`) + Worker SLA
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `crates/api`, `crates/services`, `crates/worker` · **Dep**: `T3.4`
- **Konteks Wajib**: `docs/03-api-contract.md` §2.6, `docs/02-database-erd.md` §5 (#6)
- **Deliverables**:
  - Endpoint KPI `GET /manager/summary`, antrean FIFO `GET /manager/queue`, beban petugas `GET /manager/couriers`, daftar kendala `GET /manager/issues`, dan verifikasi manual cadangan `POST /manager/payments/{id}/manual-verify` (wajib referensi mutasi + `audit_logs`).
  - Worker SLA (tiap 1 jam): deteksi pesanan `PAID`/`ALLOCATED` > 5 hari (peringatan) dan > 7 hari (eskalasi admin).
- **Verifikasi**: `cargo test -p ayobantu-api manager && cargo test -p ayobantu-worker sla`

### `T3.6` · *Golden Pattern Dashboard* — Layout Sidebar + `/manager` (Hari Ini 30s Live) & `/manager/antrean`
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `crates/web` · **Dep**: `T3.5`, `T1.7`
- **Konteks Wajib**: `docs/04-ui-ux-design-system.md` §5, `.agents/skills/rust-web-ssr/SKILL.md`
- **Deliverables**:
  - Layout sidebar Dashboard (`manager`/`admin` + guard 2FA).
  - `/manager` (Hari Ini): 5 KPI klikable, prioritas item merah di atas, blok status antar auto-refresh `hx-trigger="every 30s"`.
  - `/manager/antrean`: tabel FIFO multi-select → drawer/modal **"Buat Jadwal"** (pilih bangsal, petugas, jam WITA; tampilkan error `QUOTA_EXCEEDED` dengan jelas).
  - Daftarkan sebagai *Golden Pattern Dashboard* di `docs/PROGRESS.md`.
- **Verifikasi**: `cargo test -p ayobantu-web manager_home`

### `T3.7` · Dashboard Manager SSR: `/manager/pengantaran` (Kanban 4 Kolom), `/jadwal`, `/petugas` & `/verifikasi`
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `crates/web` · **Dep**: `T3.6`
- **Konteks Wajib**: `docs/04-ui-ux-design-system.md` §5, file Golden Pattern `T3.6`
- **Deliverables**:
  - `/manager/pengantaran` (Board 8 Kanban 4 kolom: `Dibayar`, `Dijadwalkan`, `Diantar`, `Perlu verifikasi`) + `/manager/jadwal` (progress bar sisa `daily_quota`), `/manager/petugas`, dan `/manager/verifikasi` (presigned URL, tombol Setujui/Tolak HTMX).
- **Verifikasi**: `cargo test -p ayobantu-web manager_ops`

### `T3.8` · Dashboard Manager SSR: `/manager/payments` (5-Tab Triage & Rekonsiliasi), `/kendala` & `/laporan`
- **Effort**: `LOW` (Helium `Low`) · **Target**: `crates/web` · **Dep**: `T3.7`
- **Konteks Wajib**: `docs/04-ui-ux-design-system.md` §5, file Golden Pattern `T3.6`
- **Deliverables**:
  - `/manager/payments`: banner status live Relay QRIS (*Aktif* / *Offline > 5m*) + 5 tab pemilahan (*Perlu Tindakan*: `Dilaporkan Nasabah`, `LATE_REVIEW`, `UNMATCHED`, `AMOUNT_MISMATCH`; *Menunggu Bayar*; *Lunas* filter Otomatis vs Manual; *Kedaluwarsa*; *Rekonsiliasi Harian* `Subtotal + Kode Unik = Total Uang Masuk` + ekspor `reconciliation.csv`), semua aksi wajib 2FA + RRN + `audit_logs`.
  - `/manager/kendala`: tab Serah Kurang, Lewat SLA (>5d/>7d), serta tombol *Ajukan Refund*.
  - `/manager/laporan`: metrik tersalurkan per RS/bangsal, ketepatan SLA ≤ 7 hari, tombol ekspor CSV.
- **Verifikasi**: `cargo test -p ayobantu-web manager_issues`

### `T3.9` · Suite Uji Konkurensi Distribusi & Keamanan RBAC (`QA-02`, `QA-03`, `QA-04`, `QA-09`)
- **Effort**: `HIGH` (Neon `Medium`/`High`) · **Target**: `crates/api` · **Dep**: `T3.4`, `T3.5`
- **Konteks Wajib**: `docs/05-testing-and-qa.md` §2 (`QA-02`, `QA-03`, `QA-04`, `QA-09`)
- **Deliverables**:
  - Test `tokio::join!` 2 manajer mengalokasikan pesanan sama (`qty=3`, masing-masing minta `2` → tepat 1 sukses, 1 `409 ALLOCATION_EXCEEDS_QTY`).
  - Test `tokio::join!` race condition `daily_quota` RS (`409 QUOTA_EXCEEDED`).
  - Test retry bukti kurir 3× dengan `client_uuid` sama → hanya 1 baris DB.
  - Test scoping `user_hospitals`, penolakan tanpa 2FA, dan anti-self-verification.
- **Verifikasi**: `cargo test -p ayobantu-api --test '*concurrency*' --test '*rbac*' --test '*courier*'`

### `T3.10` · Web SSR Cerita Pembuka (`/cerita`), Form `/permintaan-khusus` & Admin Split-View Penawaran
- **Effort**: `LOW` (Helium `Low`) · **Target**: `crates/web` · **Dep**: `T2.10`, `T3.6`
- **Konteks Wajib**: `docs/04-ui-ux-design-system.md` §5, file Golden Pattern `T1.7` & `T3.6`
- **Deliverables**:
  - Halaman publik `/cerita` (Board 0), form nasabah `/permintaan-khusus` (Board 6), dan halaman split-view `/admin/custom-requests` (Board 9: daftar permintaan + panel *Buat penawaran*).
- **Verifikasi**: `cargo test -p ayobantu-web custom_requests`

---

## Sprint 4 · Aplikasi Android Kotlin Jetpack Compose & FCM (Target: Minggu 8–9)

### `T4.1` · Scaffold Multi-Modul Android + Hilt + Material 3 Theme (Design Tokens Mockup)
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `android/` · **Dep**: `T1.6`
- **Konteks Wajib**: `docs/04-ui-ux-design-system.md` §1, `docs/templates/android-AGENTS.md`, `.agents/skills/android-compose/SKILL.md`
- **Deliverables**:
  - Proyek Gradle Kotlin DSL (`minSdk = 26`): `:app`, `:core:network`, `:core:db`, `:core:ui`, `:feature:home`, `:feature:order`, `:feature:courier`, `:feature:account`.
  - Salin `docs/templates/android-AGENTS.md` ke `android/AGENTS.md`.
  - Compose Material 3 theme sesuai palet Mockup (`#0B3D91`, `#FACC3B`, `#1565C0`, `#F0F6FC`).
- **Verifikasi**: `cd android && ./gradlew :app:compileDebugKotlin`

### `T4.2` · Implementasi `:core:network` (Retrofit, DTO OpenAPI, Auth & Idempotency Interceptor)
- **Effort**: `LOW` (Helium `Low`) · **Target**: `android/core/network` · **Dep**: `T4.1`, `T3.5`
- **Konteks Wajib**: `docs/03-api-contract.md`, `docs/api/openapi.yaml`
- **Deliverables**:
  - Interface Retrofit & Kotlinx Serialization DTOs untuk seluruh endpoint Nasabah, Publik, Auth, dan Petugas.
  - EncryptedSharedPreferences/DataStore token store + Bearer interceptor + `Idempotency-Key` generator + mapper `ApiErrorResponse`.
- **Verifikasi**: `cd android && ./gradlew :core:network:testDebugUnitTest`

### `T4.3` · Komponen UI Reusable di `:core:ui` (Sesuai Mockup PDF)
- **Effort**: `LOW` (Helium `Low`) · **Target**: `android/core/ui` · **Dep**: `T4.1`
- **Konteks Wajib**: `docs/04-ui-ux-design-system.md` §1–2
- **Deliverables**:
  - Composable reusable: `WaveHeader`, `BottleHeroIllustration` (3 botol air), `YellowPillButton`, `QtyStepper` (`− N +`), `OrderStatusTimeline`, `RupiahFormatter`, `WitaDateFormatter`.
- **Verifikasi**: `cd android && ./gradlew :core:ui:testDebugUnitTest`

### `T4.4` · Android `:feature:home` & `:feature:account` (Beranda Publik, Google Credential Manager, Role Routing, Hapus Akun)
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `android/feature/home`, `android/feature/account`, `android/app` · **Dep**: `T4.2`, `T4.3`
- **Konteks Wajib**: `docs/04-ui-ux-design-system.md` §2 (Layar A0, A1, A5)
- **Deliverables**:
  - Beranda publik tanpa login (story slider respek *reduce motion*, rekap publik, card BantuJaga).
  - Sign-In Gate Google (Layar A1 Mockup) menggunakan Android Credential Manager.
  - Root NavHost memisahkan navigasi `customer` vs `courier` secara otomatis setelah login.
  - Menu Akun: Logout (hapus FCM token via API) & Hapus Akun (`DELETE /api/v1/me` dengan dialog konfirmasi ganda).
- **Verifikasi**: `cd android && ./gradlew :feature:home:testDebugUnitTest :feature:account:testDebugUnitTest`

### `T4.5` · Android `:feature:order` — Layar Pesan (A2), Bayar QRIS (A3), Lacak & Bukti (A4), Riwayat (A5)
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `android/feature/order` · **Dep**: `T4.4`
- **Konteks Wajib**: `docs/04-ui-ux-design-system.md` §2 (Layar A2–A5)
- **Deliverables**:
  - Layar A2 Pemesanan (pilih RS / *"Di mana saja"*, stepper qty, opsi anonim & pesan, CTA kuning dinamis, sign-in gate bila guest).
  - Layar A3 Pembayaran QRIS (render QR bitmap dari `qr_string`, info kode unik, countdown 15 menit, tombol **"Cek status pembayaran"** yang selalu fetch dari server).
  - Layar A4 Pelacakan (linimasa 3 centang biru, gambar bukti Coil dari presigned URL, tombol *"Kirim lagi"*) & Layar A5 Riwayat + Nota.
- **Verifikasi**: `cd android && ./gradlew :feature:order:testDebugUnitTest`

### `T4.6` · Android Offline-First Sync Engine (`:core:db` Room + WorkManager `ProofSyncWorker`)
- **Effort**: `HIGH` (Neon `Medium`/`High`) · **Target**: `android/core/db`, `android/feature/courier` · **Dep**: `T4.2`, `T3.3`
- **Konteks Wajib**: `.agents/skills/android-compose/SKILL.md` §2, `docs/05-testing-and-qa.md` (`QA-04`)
- **Deliverables**:
  - Room DB: `CachedTaskEntity` (cache tugas hari ini saat offline) & `PendingProofEntity` (`client_uuid`, `distribution_id`, `local_photo_path`, `qty`, `received_by`, `captured_at`, `sync_state`, `retry_count`).
  - `ProofSyncWorker` (HiltWorker + WorkManager `NetworkType.CONNECTED` + exponential backoff) mengunggah ke `POST /api/v1/courier/tasks/{id}/proofs` dengan `client_uuid` idempoten, tangani `200`/`201` sebagai sukses, hapus file lokal pasca-sync, dan kelola status gagal permanen vs sementara.
- **Verifikasi**: `cd android && ./gradlew :core:db:testDebugUnitTest :feature:courier:testDebugUnitTest`

### `T4.7` · Android `:feature:courier` — Tugas Hari Ini, Detail & CameraX Capture (≤500KB + Strip EXIF)
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `android/feature/courier` · **Dep**: `T4.6`, `T4.3`
- **Konteks Wajib**: `docs/04-ui-ux-design-system.md` §3, `.agents/skills/android-compose/SKILL.md` §2
- **Deliverables**:
  - Layar Tugas Hari Ini (Room-backed + indikator badge antrean offline) & Detail Tugas (tombol *"Mulai Antar"*).
  - Layar Kamera bukti: CameraX langsung (**tanpa galeri**), overlay pengingat mencolok **"Tanpa wajah pasien"**, `ImageSanitizer` (kompresi JPEG ≤ 500 KB + strip total EXIF), input jumlah diserahkan & nama petugas bangsal → enqueue ke `T4.6`.
- **Verifikasi**: `cd android && ./gradlew :feature:courier:testDebugUnitTest`

### `T4.8` · Integrasi Firebase Cloud Messaging (FCM Push Backend + Android)
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `crates/services`, `crates/worker`, `android/app` · **Dep**: `T3.4`, `T4.4`
- **Konteks Wajib**: `docs/01-architecture.md` §3 & §5, `docs/03-api-contract.md` §2.1
- **Deliverables**:
  - Client FCM HTTP v1 di `crates/services` + worker dispatch notifikasi (bukti diverifikasi → Nasabah; bukti ditolak / tugas baru → Petugas).
  - `POST /api/v1/me/device-tokens` + `FirebaseMessagingService` di Android + pembersihan token otomatis saat logout/invalid token.
- **Verifikasi**: `cargo test -p ayobantu-worker fcm && cd android && ./gradlew :app:compileDebugKotlin`

### `T4.9` · Suite Unit Test Android (`ImageSanitizerTest`, `ProofSyncWorkerTest`) & CI Android Job
- **Effort**: `LOW` (Helium `Low`) · **Target**: `android/`, `.github/workflows/` · **Dep**: `T4.7`, `T4.8`
- **Konteks Wajib**: `docs/05-testing-and-qa.md` §2 (`QA-04`, `QA-10`)
- **Deliverables**:
  - Test `ImageSanitizerTest` (verifikasi foto dummy ber-EXIF GPS menjadi ≤ 500 KB & nol tag EXIF).
  - Test `ProofSyncWorkerTest` (simulasi network failure lalu retry dengan `client_uuid` sama).
  - Tambah job Android (`./gradlew testDebugUnitTest assembleDebug` + audit anti-donasi `strings.xml`) di `.github/workflows/ci.yml`.
- **Verifikasi**: `cd android && ./gradlew testDebugUnitTest assembleDebug`

### `T4.10` · Android Layar Cerita Pembuka (Board 0), Multi-Paket & Form Permintaan Khusus (Board 6)
- **Effort**: `LOW` (Helium `Low`) · **Target**: `android/feature/home`, `android/feature/order` · **Dep**: `T4.5`, `T2.10`
- **Konteks Wajib**: `docs/04-ui-ux-design-system.md` §3
- **Deliverables**:
  - Layar Cerita Pembuka tanpa login, pemilih multi-paket di Layar A2, dan layar Form Permintaan Khusus + persetujuan penawaran.
- **Verifikasi**: `cd android && ./gradlew :feature:home:testDebugUnitTest :feature:order:testDebugUnitTest`

---

## Sprint 5 · Dashboard Admin, Keuangan/Margin, Refund & Hardening (Target: Minggu 10–11)

### `T5.1` · Workflow Refund Penuh (Ajukan Manajer → Setujui Admin + Bukti Transfer S3)
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `crates/db`, `crates/services`, `crates/api` · **Dep**: `T3.4`, `T3.2`
- **Konteks Wajib**: `docs/02-database-erd.md` §3.14 & §5 (#7), `docs/03-api-contract.md` §2.6–2.7
- **Deliverables**:
  - `POST /api/v1/manager/refunds`: validasi `qty <= orders.qty - verified_delivered_qty` & `amount <= payments.amount`.
  - `POST /api/v1/admin/refunds/{id}/approve` (terima upload bukti transfer manual ke S3 privat), ubah status refund → `COMPLETED`, ubah order → `REFUNDED` bila seluruh sisa qty di-refund, catat `REFUND_OUT` di ledger & `audit_logs`.
- **Verifikasi**: `cargo test -p ayobantu-api refunds`

### `T5.2` · Modul Biaya (`expenses`) & API Viewer `audit_logs`
- **Effort**: `LOW` (Helium `Low`) · **Target**: `crates/db`, `crates/services`, `crates/api` · **Dep**: `T3.2`, `T1.3`
- **Konteks Wajib**: `docs/02-database-erd.md` §3.15 & §3.17, `docs/03-api-contract.md` §2.7, file Golden Pattern `T1.4`
- **Deliverables**:
  - CRUD `/api/v1/admin/expenses` (dengan upload struk S3 privat + catat `EXPENSE_OUT` di ledger) + `GET /api/v1/admin/audit-logs` (filter `entity`, `action`, `actor_id`, rentang tanggal, cursor pagination).
- **Verifikasi**: `cargo test -p ayobantu-api expenses audit_logs`

### `T5.3` · Ekspor CSV Streaming Admin & Moderasi Pesan Penerima
- **Effort**: `LOW` (Helium `Low`) · **Target**: `crates/services`, `crates/api` · **Dep**: `T5.1`, `T5.2`, `T5.8`
- **Konteks Wajib**: `docs/03-api-contract.md` §2.7, `docs/02-database-erd.md` §3.8
- **Deliverables**:
  - Streaming CSV `GET /api/v1/admin/reports/{orders,distributions,finance,transactions,pnl}.csv` (nominal integer Rupiah, waktu WITA, formula CSV injection sanitized).
  - Endpoint moderasi `orders.recipient_message` (`APPROVED` / `REJECTED`) oleh Manajer/Admin sebelum pesan tampil ke petugas.
- **Verifikasi**: `cargo test -p ayobantu-api reports`

### `T5.4` · Dashboard Admin SSR: CRUD `programs`, `packages` (+ HPP & Stok Harian) & `story_slides`
- **Effort**: `LOW` (Helium `Low`) · **Target**: `crates/web` · **Dep**: `T3.6`, `T1.6`
- **Konteks Wajib**: `docs/04-ui-ux-design-system.md` §5, file Golden Pattern `T3.6`
- **Deliverables**:
  - Halaman `/admin/programs`, `/admin/packages` (kolom Harga Jual, Modal HPP, Margin/Paket, Stok harian, Status), `/admin/slides` dengan modal `<dialog>` HTMX.
- **Verifikasi**: `cargo test -p ayobantu-web admin_catalog`

### `T5.5` · Dashboard Admin SSR: CRUD `hospitals`, `wards` & `users` (+ `user_hospitals`)
- **Effort**: `LOW` (Helium `Low`) · **Target**: `crates/web` · **Dep**: `T5.4`
- **Konteks Wajib**: `docs/04-ui-ux-design-system.md` §5, file Golden Pattern `T3.6`
- **Deliverables**:
  - Halaman `/admin/hospitals` (termasuk edit `daily_quota`), `/admin/wards`, dan `/admin/users` (kelola role, penugasan multi-RS `user_hospitals`, status aktif & 2FA).
- **Verifikasi**: `cargo test -p ayobantu-web admin_users`

### `T5.6` · Dashboard Admin SSR: `/admin/refunds`, `/admin/expenses`, `/admin/audit-logs` & `/admin/reports`
- **Effort**: `LOW` (Helium `Low`) · **Target**: `crates/web` · **Dep**: `T5.1`, `T5.2`, `T5.3`, `T5.5`
- **Konteks Wajib**: `docs/04-ui-ux-design-system.md` §5, file Golden Pattern `T3.6`
- **Deliverables**:
  - Halaman persetujuan refund (+ upload bukti transfer), pencatatan biaya usaha, tampilan `audit_logs` dengan diff `before`/`after`, serta tombol unduh laporan CSV.
- **Verifikasi**: `cargo test -p ayobantu-web admin_finance`

### `T5.8` · Backend Ledger `financial_transactions`, Modal Usaha, Laporan P&L & Analisis Margin API
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `crates/db`, `crates/services`, `crates/api` · **Dep**: `T5.1`, `T5.2`
- **Konteks Wajib**: `docs/02-database-erd.md` §3.18 & §3.20, `docs/03-api-contract.md` §2.7
- **Deliverables**:
  - Writer transaksional *append-only* `financial_transactions` pada event `PAYMENT_PAID` (`REVENUE_ORDER` + `MDR_FEE`), `REFUND_COMPLETED` (`REFUND_OUT`), `EXPENSE_CREATED` (`EXPENSE_OUT`), dan `POST /api/v1/admin/finance/capital` (`CAPITAL_IN`/`CAPITAL_OUT`).
  - `GET /api/v1/admin/finance/summary` (Laba Rugi P&L, Gross/Net Margin basis points, *Unit Economics* per paket, Saldo Kas/Modal Kerja — semua integer `Rupiah(i64)`).
  - `GET /api/v1/admin/finance/transactions` (History Transaksi cursor pagination + filter WITA).
- **Verifikasi**: `cargo test -p ayobantu-api finance`

### `T5.9` · Dashboard Admin SSR: `/admin/finance` (P&L, Modal & Margin) & `/admin/finance/transactions`
- **Effort**: `LOW` (Helium `Low`) · **Target**: `crates/web` · **Dep**: `T5.8`, `T5.6`
- **Konteks Wajib**: `docs/04-ui-ux-design-system.md` §5, file Golden Pattern `T3.6`
- **Deliverables**:
  - Halaman `/admin/finance`: 4 kartu KPI keuangan, rincian P&L, kalkulator/tabel *Unit Economics* per paket (peringatan margin < 15%), dan modal `<dialog>` *Catat Modal / Biaya*.
  - Halaman `/admin/finance/transactions`: tabel History Transaksi dengan filter Masuk/Keluar/Tipe, pencarian kode, saldo kas berjalan, serta tombol ekspor `transactions.csv` & `pnl.csv`.
- **Verifikasi**: `cargo test -p ayobantu-web admin_finance_ledger`

### `T5.7` · Audit Keamanan Menyeluruh & Suite E2E Otomatis 8-Langkah
- **Effort**: `HIGH` (Neon `Medium`/`High`) · **Target**: `crates/api`, `crates/web`, `tests/` · **Dep**: `T5.9`, `T4.10`
- **Konteks Wajib**: `docs/05-testing-and-qa.md` §2–3 (seluruh `QA-01` s.d. `QA-10` & E2E 8-langkah)
- **Deliverables**:
  - Audit keamanan & test penetrasi otomatis: IDOR semua endpoint, CSRF bypass check, rate-limit check, 2FA bypass check, XSS check pada `recipient_message`/`reject_reason`, dan upload file non-gambar/EXIF check.
  - Test E2E penuh (Publik → Pesan → QRIS `MockQrisGateway` → Webhook → Jadwal Manager → Bukti Offline Kurir → Verifikasi → Notifikasi → Serah Kurang → Refund → Laporan Keuangan/Ledger → CSV).
- **Verifikasi**: `cargo test --workspace`

---

## Sprint 6 · Pilot RSUD Abunawas Kendari, Operasional & Rilis Publik (Target: Minggu 12–14)

### `T6.1` · Konfigurasi & Seeder Produksi Pilot RSUD Abunawas Kendari
- **Effort**: `LOW` (Helium `Low`) · **Target**: `crates/db`, `infra/` · **Dep**: `T5.7`
- **Konteks Wajib**: `docs/OPEN_DECISIONS.md`
- **Deliverables**:
  - Seeder produksi idempoten menggunakan daftar bangsal aktual & `daily_quota` final RSUD Abunawas Kendari (berdasarkan `docs/OPEN_DECISIONS.md`).
- **Verifikasi**: `cargo test -p ayobantu-db seed`

### `T6.2` · Observabilitas Produksi (Sentry Rust & Android, JSON Logs, Alarm Webhook/Queue)
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `crates/server`, `crates/worker`, `android/app` · **Dep**: `T5.7`
- **Konteks Wajib**: `docs/01-architecture.md` §5
- **Deliverables**:
  - Integrasi Sentry (PII scrubbing aktif), structured JSON `tracing`, dan notifier alarm (webhook/Telegram) untuk kegagalan callback QRIS, `AMOUNT_MISMATCH`, `LATE_REVIEW`, dan SLA > 7 hari.
- **Verifikasi**: `cargo check --workspace`

### `T6.3` · Script Backup PostgreSQL Offsite & Uji Restore (RPO 24j / RTO 4j)
- **Effort**: `LOW` (Helium `Low`) · **Target**: `infra/scripts/` · **Dep**: `T0.3`
- **Konteks Wajib**: `docs/01-architecture.md` §5
- **Deliverables**:
  - `infra/scripts/backup-pg.sh` (`pg_dump --format=custom` + enkripsi + upload ke S3 offsite + retensi).
  - `infra/scripts/restore-verify.sh` (uji restore bulanan ke DB sementara + validasi jumlah baris) & contoh cron/systemd timer.
- **Verifikasi**: `bash -n infra/scripts/backup-pg.sh && bash -n infra/scripts/restore-verify.sh`

### `T6.4` · Deployment Staging, Integrasi QRIS Sandbox & Benchmark Performa
- **Effort**: `MEDIUM` (Helium `Medium`) · **Target**: `infra/`, `crates/payment` · **Dep**: `T6.1`, `T6.2`, `T6.3`
- **Konteks Wajib**: `docs/00-product-and-specs.md` §2, `docs/01-architecture.md` §5
- **Deliverables**:
  - Deploy ke server `staging` (Docker Compose + Nginx HTTPS), uji koneksi `OwnQrisGateway` mode sandbox/acquirer nyata.
  - Jalankan benchmark beban ringan (`oha`/`wrk`/`k6`): verifikasi API p95 < 50 ms & Web TTFB < 15 ms, payload `/` < 30 KB.
- **Verifikasi**: Laporan hasil benchmark & verifikasi staging dicatat di `docs/PROGRESS.md`

### `T6.5` · Kesiapan Google Play Store (Signing, R8, Data Safety & Build AAB)
- **Effort**: `LOW` (Helium `Low`) · **Target**: `android/` · **Dep**: `T4.9`, `T1.8`
- **Konteks Wajib**: `.agents/skills/android-compose/SKILL.md` §3, `docs/05-testing-and-qa.md` §4
- **Deliverables**:
  - Konfigurasi release signing via env (tanpa commit keystore), aturan ProGuard/R8 (Retrofit/Serialization/Room/Hilt), dokumen isian Data Safety Play Console, verifikasi link `/privasi`, `/syarat`, `/hapus-akun`.
- **Verifikasi**: `cd android && ./gradlew bundleRelease` *(dengan keystore/env staging)*

### `T6.6` · Uji Lapangan RSUD Abunawas & Verifikasi Gerbang Rilis Publik
- **Effort**: `LOW` (Helium `Low`) · **Target**: `docs/` · **Dep**: `T6.4`, `T6.5`
- **Konteks Wajib**: `docs/05-testing-and-qa.md` §4, `docs/OPEN_DECISIONS.md`
- **Deliverables**:
  - Checklist eksekusi uji lapangan sinyal lemah di RSUD Abunawas Kendari (min 5 pengantaran simulasi) dan verifikasi final seluruh 6 syarat **Gerbang Rilis Publik** (MoU, NIB, Dinsos, QRIS otomatis, QA-01–10 lulus, backup/restore lulus).
- **Verifikasi**: Seluruh item checklist tercentang di `docs/PROGRESS.md` sebelum produksi dibuka untuk publik.
