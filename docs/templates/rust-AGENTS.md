---
description: Aturan spesifik direktori crates/ untuk pengembangan backend dan web SSR Rust AyoBantu. Salin ke crates/AGENTS.md saat T0.1.
---

# Rust Workspace Rules (`crates/AGENTS.md`)

- **Kompilasi Cepat**: Gunakan `cargo check -p ayobantu-<crate>` saat iterasi; jalankan `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` sebelum menandai tiket `DONE`.
- **Dilarang `unwrap()` / `expect()`** di kode produksi (hanya boleh di `#[cfg(test)]`).
- **Uang & Waktu**: Gunakan `ayobantu_domain::Rupiah(i64)` (dilarang `f32`/`f64`) dan `chrono::DateTime<Utc>` (konversi WITA hanya di layer tampilan/CSV).
- **Konkurensi DB**: Kunci baris pesanan dengan `ORDER BY id ASC FOR UPDATE` dalam transaksi SQLx untuk mencegah deadlock & over-allocation.
- **Template Askama**: Jangan gunakan filter `|safe` pada input pengguna; pastikan nol kata *"donasi"* / *"sumbangan"* di seluruh template.
- **OpenAPI**: Setiap handler `crates/api` wajib memiliki anotasi `#[utoipa::path(...)]`.
- Aktifkan skill `rust-backend`, `rust-web-ssr`, atau `qris-payment-integrity` sesuai crate yang dikerjakan.
