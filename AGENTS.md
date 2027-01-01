---
description: Konstitusi utama, guardrails wajib, dan protokol sesi multi-agent untuk repositori AyoBantu (BantuJaga).
---

# AyoBantu · BantuJaga — Project Constitution (`AGENTS.md`)

**AyoBantu: BantuJaga** adalah platform jual-beli paket air mineral (3 botol × 1,5 L, Rp30.000) untuk diantar ke penjaga pasien di bangsal RSUD (pilot: **RSUD Abunawas Kendari**).

## 1. Tech Stack (Single Source of Truth)
- **Backend & Web (Full-Rust Cargo Workspace)**: Rust (Edition 2024), `Axum`, `SQLx` (PostgreSQL 16), `Askama` (compile-time SSR), `HTMX`, `Tailwind CSS`, `utoipa` (OpenAPI), `Redis` (session/rate-limit/queue), `Tokio` worker, S3-compatible private bucket, FCM HTTP v1.
- **Android**: Kotlin, Jetpack Compose, Hilt, Retrofit, Room, WorkManager, CameraX, Credential Manager (Google Sign-In), FCM. Satu APK untuk Nasabah & Petugas.
- **Infra**: Single Rust binary (`ayobantu-server`), Docker Compose di 1 VPS (4 vCPU, 8 GB), Nginx, GitHub Actions CI.

## 2. Hard Guardrails (NEVER Violate)
1. **Legal / Anti-PUB**: DILARANG memakai kata *"donasi"*, *"sumbangan"*, atau *"nominal bebas"* di UI copy, template Askama, pesan API, notifikasi, atau string Android. Selalu gunakan terminologi jual-beli (*paket, beli/kirim, nasabah, nota, refund*).
2. **Privasi Pasien (UU PDP)**: JANGAN PERNAH menyimpan data medis atau identitas pasien. Kamera petugas hanya dari kamera (bukan galeri), kompresi ≤ 500 KB, hapus EXIF, dan tampilkan pengingat *"tanpa wajah pasien"*.
3. **Integritas Uang & Waktu**: Semua nominal wajib integer Rupiah (`Rupiah(i64)`), harga & total **selalu dihitung di server**. Waktu disimpan **UTC** (`TIMESTAMPTZ`), ditampilkan **WITA** (`Asia/Makassar`).
4. **Integritas Pembayaran**: Status `PAID` **hanya** dari konfirmasi sistem QRIS terverifikasi (HMAC webhook / rekonsiliasi / verifikasi mutasi) — TIDAK PERNAH dari klaim/screenshot klien.
5. **Integritas Distribusi & RBAC**: Alokasi wajib pakai `SELECT ... FOR UPDATE` (total alokasi aktif ≤ `orders.qty`, total jadwal RS/hari ≤ `hospitals.daily_quota`). Petugas dilarang memverifikasi buktinya sendiri. Manajer & Admin wajib 2FA TOTP dan dibatasi `user_hospitals`.
6. **Guest-First**: Beranda Web & Android dapat diakses tanpa login; login Google diminta saat checkout/membayar.

## 3. Protokol Wajib Sesi Multi-Agent
Setiap sesi agent **WAJIB** mengikuti siklus hemat token berikut:
1. **Boot**: Baca `docs/PROGRESS.md` (cek status sprint, tiket siap kerja, dan catatan handoff terakhir).
2. **Claim**: Pilih **1 tiket atomik** (atau batch 2–3 tiket `LOW` di crate yang sama) dari `docs/07-roadmap-and-tasks.md`. Tandai `IN_PROGRESS` di `docs/PROGRESS.md`.
3. **Targeted Read**: Baca **HANYA** 1–3 file referensi yang tercantum di tiket + aktifkan skill relevan di `.agents/skills/`. **JANGAN** membaca seluruh folder `docs/`.
4. **Execute & Fast-Loop**: Gunakan `cargo check -p <crate>` (atau `./gradlew :module:compileDebugKotlin`) untuk feedback cepat. Terapkan **2-Strike Rule**: jika gagal 2× pada bug yang sama di effort `LOW`, stop & rekomendasikan eskalasi ke `MEDIUM`/`HIGH`.
5. **Verify**: Jalankan perintah verifikasi wajib pada tiket sebelum mengklaim selesai (`cargo clippy --workspace -- -D warnings`, `cargo test`, dll.).
6. **Handoff**: Perbarui status tiket ke `DONE` di `docs/PROGRESS.md` dan tambahkan 5 baris catatan handoff (tiket, file kunci, hasil verifikasi, *gotcha*, tiket berikutnya).

## 4. Peta Dokumentasi & Skills
- **Status & Keputusan**: `docs/PROGRESS.md` · `docs/OPEN_DECISIONS.md` · `docs/adr/`
- **Spesifikasi**: `docs/00-product-and-specs.md` · `docs/01-architecture.md` · `docs/02-database-erd.md` · `docs/03-api-contract.md` · `docs/04-ui-ux-design-system.md` · `docs/05-testing-and-qa.md` · `docs/08-qa-real-test-and-ux-flows.md`
- **Eksekusi & Kuota**: `docs/06-model-effort-strategy.md` · `docs/07-roadmap-and-tasks.md`
- **Skills (`.agents/skills/`)**: `session-handoff`, `rust-backend`, `rust-web-ssr`, `android-compose`, `qris-payment-integrity`
