# ADR-001: Monorepo Full-Rust (`Axum + SQLx + Askama SSR + HTMX`) & Android Kotlin

- **Status**: Accepted
- **Tanggal**: 2027-01-01
- **Pengganti dari**: Usulan awal Tech Spec v0.2 (Laravel + Next.js)

## Konteks
AyoBantu menargetkan performa sangat cepat (*buka sampai bayar < 2 menit*, jaringan seluler RSUD Abunawas Kendari yang tidak selalu stabil), efisiensi biaya infrastruktur (1 VPS 4 vCPU / 8 GB RAM untuk API, Web Publik, Dashboard Manager, Dashboard Admin, PostgreSQL, dan Redis), serta pengerjaan multi-sesi oleh AI agent dengan kuota mingguan terbatas.

## Keputusan
1. **Backend & Web sepenuhnya menggunakan Rust** dalam satu **Cargo Workspace Modular Monolith** (8 crate: `domain`, `db`, `payment`, `services`, `api`, `web`, `worker`, `server`) dikompilasi menjadi single binary `ayobantu-server`.
2. **Web Layer menggunakan `Axum + Askama (Compile-Time SSR) + HTMX + Tailwind CSS`** (dipilih di atas Leptos/Dioxus WASM untuk performa nyata tertinggi).
3. **Kontrak Android** dijamin sinkron otomatis melalui `utoipa` OpenAPI generator di `crates/api`.
4. **Aplikasi Android** tetap **Kotlin + Jetpack Compose** (multi-modul, Room, WorkManager, CameraX, Credential Manager, FCM).

## Alasan & Trade-Off
- **Performa**: `Askama` mengompilasi template HTML menjadi kode Rust native (TTFB < 15 ms, payload halaman publik < 30 KB tanpa unduhan/hidrasi WASM 200–500 KB). RAM proses server hanya ~30–60 MB sehingga > 6 GB RAM tersedia bagi PostgreSQL & Redis.
- **Efisiensi Kuota Multi-Sesi Agent**: `rustc`, `clippy`, `SQLx`, dan `Askama` bertindak sebagai validator gratis pada waktu kompilasi (1–3 dtk via `cargo check -p <crate>`), sehingga 85%+ tiket dapat dikerjakan pada model effort `LOW`/`MEDIUM`.
- **Trade-off**: Interaksi klien kompleks (seperti countdown & stepper) menggunakan vanilla JS super-ringan (< 3 KB) alih-alih komponen WASM. Ini sangat kecil dan sesuai untuk ruang lingkup AyoBantu.
