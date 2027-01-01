---
name: rust-web-ssr
description: >-
  Use this skill whenever building or modifying AyoBantu web pages, Askama
  templates, HTMX partials, Tailwind CSS styling, Web Publik, Dashboard
  Manager, or Dashboard Admin inside crates/web.
---

# AyoBantu Rust Web SSR Conventions (`Axum + Askama + HTMX + Tailwind`)

## 1. Performance-First Architecture
- **Zero-WASM, Zero-SPA Bloat**: Semua halaman dirender di server oleh **Askama** (compile-time checked Rust templates) dan diperbarui parsial menggunakan **HTMX**. Target payload halaman publik **< 30 KB** (gzipped) dan TTFB **< 15 ms**.
- **Minimal JS Policy**: Gunakan vanilla JS super-ringan (< 3 KB total) **hanya** untuk interaksi murni lokal:
  1. Hitung mundur 15 menit pada `/bayar/[code]`.
  2. Stepper jumlah paket (`− 2 +`) + kalkulasi preview subtotal (server tetap menghitung total final!).
  3. Kontrol geser story slider di `/` yang wajib menghormati `@media (prefers-reduced-motion: reduce)`.
- **HTMX Patterns**:
  - Polling status pembayaran di `/bayar/[code]`: `hx-get="/bayar/{code}/status" hx-trigger="every 5s" hx-swap="outerHTML"` (hentikan polling dengan HTTP `286` saat `PAID`/`EXPIRED`).
  - Live refresh Dashboard Manager (status antar): `hx-get="/manager/partials/live-status" hx-trigger="every 30s"`.
  - Aksi verifikasi bukti (Setujui / Tolak dengan alasan) & batch pilih antrean: gunakan HTMX form swap + toast feedback tanpa full page reload.

## 2. Route Structure & Security
- **Web Publik (Guest-First)**: `/`, `/program/{slug}`, `/privasi`, `/syarat`, `/hapus-akun`. Tidak memerlukan login.
- **Web Nasabah (Login Google)**: `/bayar/{code}`, `/pesanan`, `/pesanan/{code}`. Jika belum login saat klik Bayar, arahkan ke modal/halaman login Google lalu kembali ke URL checkout.
- **Dashboard Manager (`/manager/*`)**: Wajib login role `manager` atau `admin` + **2FA TOTP terverifikasi**. Data otomatis tersaring `user_hospitals` untuk `manager`.
- **Dashboard Admin (`/admin/*`)**: Wajib login role `admin` + **2FA TOTP terverifikasi**.
- **Session & CSRF**:
  - Web memakai `HttpOnly`, `Secure`, `SameSite=Lax` session cookie (disimpan di Redis).
  - Semua form `POST`/`PATCH`/`DELETE` dan request HTMX mutasi wajib membawa CSRF token (hidden input atau header `X-CSRF-Token`).
  - Askama secara default melakukan HTML auto-escaping — **DILARANG** memakai filter `|safe` pada input pengguna (terutama `recipient_message` atau `reject_reason`).

## 3. Design Tokens (Extracted from Mockup PDF)
Selalu ikuti token warna & tipografi dari `docs/04-ui-ux-design-system.md`:
- Brand Navy Header: `#0B3D91` (`bg-brand-navy`) dengan pembatas bawah gelombang (*SVG wave divider*).
- Primary CTA Pill: `#FACC3B` (`bg-brand-yellow`) + teks `#111827` bold, `rounded-full`.
- Secondary Action Blue: `#1565C0` (`bg-brand-blue`) untuk stepper & badge checklist.
- Page Canvas: `#F0F6FC` (`bg-brand-surface`) + Card `#FFFFFF` (`rounded-2xl shadow-sm`).

## 4. Legal & Copywriting Guardrails
- **WAJIB CEK**: Tidak boleh ada kata `"donasi"`, `"sumbangan"`, `"berdonasi"`, atau `"nominal bebas"` di seluruh template `.html` maupun handler Web.
- Gunakan bahasa Indonesia yang jelas & transaksi jual-beli: *"Paket Air Penjaga Pasien"*, *"3 botol × 1,5 L · Rp30.000"*, *"Kirim 2 paket · Rp60.000"*, *"Foto serah terima (tanpa wajah pasien)"*.

## 5. Verification
```bash
cargo check -p ayobantu-web
cargo clippy -p ayobantu-web --all-targets -- -D warnings
cargo test -p ayobantu-web
# Audit copywriting anti-donasi:
! rg -i '\b(donasi|sumbangan|berdonasi)\b' crates/web/templates/
```
