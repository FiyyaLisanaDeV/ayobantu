---
name: session-handoff
description: >-
  Use this skill at the start and end of every AyoBantu development session to
  pick the next atomic ticket from docs/PROGRESS.md and docs/07-roadmap-and-tasks.md,
  enforce token-saving targeted reads, apply the 2-Strike Escalation Rule, run
  mandatory verification gates, and record a concise 5-line handoff entry.
---

# AyoBantu Multi-Session Handoff Protocol

Ikuti prosedur ini secara disiplin agar setiap sesi agent berjalan deterministik, bebas konflik, dan hemat kuota mingguan.

## 1. Session Boot (Maksimal 2 Tool Calls)
1. Baca `docs/PROGRESS.md` untuk melihat:
   - Sprint aktif & tiket `TODO` berikutnya yang seluruh dependensinya sudah `DONE`.
   - Daftar *Golden Pattern* file acuan yang sudah tersedia.
   - Catatan handoff sesi terakhir (cek apakah ada *gotcha* atau blocker).
2. Jika user menyebutkan ID tiket (mis. `T1.3`), baca **hanya** bagian tiket tersebut di `docs/07-roadmap-and-tasks.md`.
3. Periksa kolom **Effort Tier** tiket (`LOW`, `MEDIUM`, `HIGH`). Jika sesi ini berjalan di model `LOW` namun tiket bertanda `HIGH`, peringatkan user sebelum menulis kode.

## 2. Claim & Targeted Context Loading
1. Ubah status tiket menjadi `IN_PROGRESS` di `docs/PROGRESS.md` (opsional di akhir sesi bila 1 sesi langsung selesai, wajib di awal bila tiket panjang).
2. Baca **HANYA** daftar dokumen di bagian `Konteks Wajib` pada tiket + 1 *Golden Pattern* file jika diminta.
3. Aktifkan **hanya** skill yang relevan dengan lapisan tiket:
   - Backend Rust / DB / Worker → `rust-backend`
   - Web SSR / Askama / HTMX / Tailwind → `rust-web-ssr`
   - Pembayaran QRIS / Webhook / Rekonsiliasi → `qris-payment-integrity`
   - Android Kotlin / Compose / Room / CameraX → `android-compose`
4. **DILARANG** membaca seluruh folder `docs/` atau melakukan pencarian repo besar-besaran bila lokasi file sudah tercantum di tiket.

## 3. Execution & 2-Strike Escalation Rule
1. Jalankan loop verifikasi paling sempit terlebih dahulu:
   - Rust: `cargo check -p <target-crate>` (1–3 detik), baru `cargo test -p <target-crate>`.
   - Android: `./gradlew :<module>:compileDebugKotlin` → `./gradlew :<module>:testDebugUnitTest`.
2. **2-Strike Escalation Circuit Breaker**:
   - Jika pada effort `LOW` Anda gagal memperbaiki error compiler/borrow-checker/SQLx/test yang sama dalam **2 percobaan berturut-turut**, **HENTIKAN** percobaan berulang.
   - Catat akar masalah & pesan error eksak di `docs/PROGRESS.md` sebagai `BLOCKED (Escalate to MEDIUM/HIGH)`, lalu laporkan singkat ke user agar sesi berikutnya mengambil alih dengan model effort lebih tinggi.

## 4. Mandatory Verification Gate (Sebelum Klaim DONE)
Jangan tandai tiket `DONE` sebelum seluruh perintah verifikasi pada tiket lulus 100%:
- Rust crate berubah: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, dan `cargo test -p <crate>` (atau `--workspace`).
- UI/Copy berubah: pastikan nol kata terlarang (`donasi`, `sumbangan`, `nominal bebas`).
- OpenAPI berubah: perbarui snapshot `docs/api/openapi.yaml` bila sudah tersedia.

## 5. Session End Handoff (Maksimal 5 Baris di `docs/PROGRESS.md`)
Perbarui `docs/PROGRESS.md`:
1. Ubah status tiket menjadi `DONE` dan perbarui persentase Sprint.
2. Jika tiket ini membuat *Golden Pattern* baru (mis. CRUD pertama atau layar Compose pertama), daftarkan path file-nya di tabel *Golden Patterns*.
3. Tambahkan 1 entri ringkas di bagian **Handoff Log** dengan format:
   ```markdown
   - **[YYYY-MM-DD] T?.? (DONE · Effort: LOW/MED/HIGH)**
     - **Files**: `<file1>`, `<file2>`
     - **Verified**: `<exact command & pass count>`
     - **Notes/Gotchas**: `<1 kalimat penting atau None>`
     - **Next Suggested**: `T?.?` (Effort: `<tier>`)
   ```
