---
name: rust-backend
description: >-
  Use this skill whenever creating, modifying, or testing Rust backend crates
  in AyoBantu (crates/domain, crates/db, crates/services, crates/api,
  crates/worker, crates/server) including Axum handlers, SQLx PostgreSQL
  queries/migrations, utoipa OpenAPI schemas, RBAC extractors, and Rust tests.
---

# AyoBantu Rust Backend Conventions

## 1. Cargo Workspace Boundaries (Strict Dependency Direction)
Urutan dependensi satu arah (dilarang circular dependency):
- `ayobantu-domain` (zero IO, pure Rust: `Rupiah(i64)`, enum FSM, error codes, shared DTOs)
- `ayobantu-db` → depends on `domain` (`sqlx::PgPool`, migrations, repositories, `SELECT ... FOR UPDATE`, `audit_logs`)
- `ayobantu-payment` → depends on `domain`, `db` (`PaymentGateway` trait, QRIS drivers, HMAC, reconciler)
- `ayobantu-services` → depends on `domain`, `db`, `payment` (Auth/JWKS/TOTP, Catalog, Content, Order, Distribution, Refund, Report CSV, S3, FCM)
- `ayobantu-api` → depends on `domain`, `services` (Axum `/api/v1`, RBAC extractors, `utoipa` OpenAPI, rate limit)
- `ayobantu-web` → depends on `domain`, `services` (Axum SSR + Askama + HTMX)
- `ayobantu-worker` → depends on `domain`, `db`, `payment`, `services` (background jobs)
- `ayobantu-server` → depends on `api`, `web`, `worker`, `services`, `db` (single binary wiring)

## 2. Domain Primitives & Invariants
- **Uang**: WAJIB gunakan newtype `Rupiah(i64)` di `crates/domain`. Dilarang memakai `f32`/`f64` untuk harga, subtotal, total, kode unik, refund, atau biaya. Total pesanan **selalu dihitung di server** (`packages.price * qty`).
- **Waktu**: Simpan sebagai `TIMESTAMPTZ` di PostgreSQL (`chrono::DateTime<Utc>` di Rust). Konversi ke WITA (`chrono_tz::Asia::Makassar`) **hanya** pada layer tampilan (Askama/CSV/notifikasi).
- **State Machine**: Gunakan enum Rust eksplisit (`OrderStatus`, `DistributionStatus`, `ProofStatus`, `RefundStatus`) dengan method `can_transition_to(&self, next) -> bool`. Tolak transisi ilegal dengan `ApiError::InvalidStateTransition`.
- **Error Handling**:
  - Gunakan `thiserror` untuk domain/service errors (`AppError`), `anyhow` hanya di `crates/server` / `crates/worker` startup.
  - Format JSON error REST API wajib seragam:
    ```json
    { "code": "QUOTA_EXCEEDED", "message": "...", "errors": {} }
    ```
  - Dilarang `unwrap()` / `expect()` di kode produksi (hanya diizinkan di `#[cfg(test)]`).

## 3. PostgreSQL & SQLx Best Practices
- Gunakan `sqlx::migrate!()` dengan migrasi SQL deterministik di `crates/db/migrations/` (format `YYYYMMDDHHMMSS_<desc>.sql`).
- Untuk operasi sensitif konkurensi (alokasi pesanan, pembaruan kuota RS, webhook pembayaran, refund):
  1. Buka transaksi eksplisit `let mut tx = pool.begin().await?;`.
  2. Kunci baris pesanan dengan `SELECT ... FROM orders WHERE id = $1 FOR UPDATE` (urutkan `ORDER BY id ASC` saat mengunci banyak pesanan untuk mencegah deadlock!).
  3. Kunci atau hitung kuota harian RS per tanggal WITA secara atomik di dalam transaksi yang sama.
  4. Tulis `audit_logs` (append-only) di dalam transaksi yang sama untuk setiap perubahan status dana, alokasi, verifikasi bukti, atau refund.
- Daftar koleksi wajib memakai **cursor pagination** (opaque base64 `(created_at, id)` atau `(sort_order, id)`), bukan `OFFSET` besar.

## 4. Axum, RBAC & OpenAPI (`utoipa`)
- Pisahkan autentikasi menjadi extractor eksplisit: `AuthUser` (login apa saja), `RequireCustomer`, `RequireCourier`, `RequireManager` (wajib 2FA aktif + scope `user_hospitals`), `RequireAdmin` (wajib 2FA aktif).
- Setiap handler di `crates/api` wajib memiliki anotasi `#[utoipa::path(...)]` dan DTO wajib derive `utoipa::ToSchema` agar `openapi.yaml` selalu 100% sinkron dengan Android.
- Terapkan header `Idempotency-Key` pada `POST /api/v1/orders` (unik per `(user_id, idempotency_key)`).
- Foto bukti disimpan di bucket S3 privat; API **hanya** mengembalikan presigned GET URL berumur pendek (mis. 15 menit), tidak pernah URL publik permanen.

## 5. Testing & Verification Commands
- Unit test cepat: `cargo test -p ayobantu-domain`
- Integration test PostgreSQL: gunakan `#[sqlx::test(migrations = "../db/migrations")]` untuk menguji transaksi, locking, dan constraint nyata.
- Gate wajib sebelum selesai:
  ```bash
  cargo fmt --check
  cargo clippy --workspace --all-targets -- -D warnings
  cargo test --workspace
  ```
