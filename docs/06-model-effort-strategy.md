# 06 · Strategi Mapping Model, Effort & Efisiensi Kuota Mingguan

> Dokumen ini dirancang khusus untuk memaksimalkan **kuota mingguan** (jendela 5 jam & 7 hari di Antigravity maupun layanan AI coding lainnya) saat mengeksekusi **55 tiket atomik** proyek AyoBantu (Full-Rust + Android Kotlin Compose) lintas puluhan sesi.

---

## 1. Mengapa Arsitektur Full-Rust + Progressive Disclosure Sangat Hemat Kuota?

Pemborosan kuota mingguan biasanya terjadi karena 3 hal: **(a)** membaca konteks terlalu besar di setiap turn, **(b)** memakai model penalaran berat untuk tugas repetitif, dan **(c)** *debug loop* panjang karena error runtime yang telat ketahuan. Arsitektur proyek ini memotong ketiganya dari akar:

1. **Compiler Rust sebagai Validator Gratis**: `cargo check -p <crate>`, `clippy`, `SQLx` (validasi SQL), dan `Askama` (validasi template HTML) menangkap ~80% kesalahan tipe, nama kolom, dan sintaks dalam 1–3 detik — tanpa perlu membakar token model *High* untuk "review manual".
2. **Nol Beban Baca PDF**: Seluruh isi PRD, diagram ERD 17 tabel, dan 4 layar Mockup Android sudah ditranskripsi ke Markdown modular (`docs/00`–`05`).
3. **Progressive Disclosure**: Root `AGENTS.md` hanya ~3,5 KB (~850 token), dan aturan teknis per stack hidup di `.agents/skills/*` yang hanya dimuat saat relevan.
4. **Golden Pattern Replication**: 1 contoh acuan (*Golden Pattern*) dibangun di effort `MEDIUM`, lalu 4–6 modul identik direplikasi di effort `LOW` dengan tingkat akurasi sangat tinggi.

---

## 2. Distribusi 55 Tiket Berdasarkan Tier Effort

Dari total **55 tiket atomik** di [07-roadmap-and-tasks.md](./07-roadmap-and-tasks.md):

| Tier Effort | Jumlah Tiket | Persentase | Rekomendasi Model Antigravity | Alternatif Model Generik | Estimasi Beban Kuota Relatif |
| :--- | :---: | :---: | :--- | :--- | :---: |
| **Tier 1 · `LOW`** *(Fast Executor)* | **21 tiket** | **38,2%** | **Gemini Helium (`Low`)** *(fallback: Hydrogen `Low`)* | Flash / Lite / Small-Fast (`low`) | ~15–20% dari total kuota |
| **Tier 2 · `MEDIUM`** *(Core Builder)* | **26 tiket** | **47,3%** | **Gemini Helium (`Medium`)** *(workhorse utama)* atau **Gemini Neon (`Low`)** | Mid-tier / Balanced (`medium`) | ~50–55% dari total kuota |
| **Tier 3 · `HIGH`** *(Deep Architect)* | **8 tiket** | **14,5%** | **Gemini Neon (`Medium`/`High`)** atau **Orchestrator** *(Neon Planner + Helium Executor)* | Frontier Reasoning (`high`) | ~25–30% dari total kuota |
| **TOTAL** | **55 tiket** | **100%** | **85,5% tiket selesai di `LOW` + `MEDIUM`** | — | **Hemat ~45–60% dibanding semua pakai `HIGH`** |

> [!TIP]
> Jika Anda menggunakan paket **Free / AI Plus / Starter Quota** (tanpa Gemini Neon), gunakan **Gemini Helium (`High`)** untuk 8 tiket Tier 3, pecah implementasi dan penulisan test-nya menjadi 2 sesi terpisah, dan wajibkan lulus semua test konkurensi `QA-01`–`QA-10`.

---

## 3. Taksonomi Mapping 12 Jenis Tugas ke Model & Effort

Gunakan tabel keputusan ini setiap kali ada tiket baru, fitur tambahan, atau bugfix:

| # | Jenis Tugas | Tier | Model Antigravity | Alasan Teknis | Contoh di AyoBantu |
| :---: | :--- | :---: | :--- | :--- | :--- |
| 1 | **Migrasi SQLx & Seeder** dari DDL final `02-database-erd.md` | `LOW` | Helium `Low` | Skema 17 tabel, constraint, dan indeks sudah 100% eksplisit; `sqlx` memvalidasi langsung. | `T0.4`, `T0.5`, `T6.1` |
| 2 | **Struct Domain Murni & DTO `utoipa` / Kotlin** | `LOW` | Helium `Low` | Pemetaan 1:1 dari `02-database-erd.md` & `03-api-contract.md`; zero I/O, `rustc` cek langsung. | `T0.2`, `T4.2` |
| 3 | **CRUD Replikasi (Mengikuti *Golden Pattern*)** | `LOW` | Helium `Low` | Pola repository, handler, Askama table, & test sudah ada di *Golden Pattern* (`T1.4`, `T3.6`). | `T1.5`, `T1.6`, `T5.2`, `T5.4`, `T5.5`, `T5.6` |
| 4 | **Halaman Statis, Legal, Komponen UI Atomik, CSV** | `LOW` | Helium `Low` | Ruang lingkup sempit, tidak ada state lintas transaksi atau race condition. | `T1.8`, `T2.8`, `T3.8`, `T4.3`, `T5.3` |
| 5 | **Script Infra Sederhana, Config Rilis, Checklist, Doc** | `LOW` | Helium `Low` | Tugas deterministik & terverifikasi oleh shell/Gradle. | `T1.9`, `T4.9`, `T6.3`, `T6.5`, `T6.6` |
| 6 | **Scaffolding Workspace, Docker Compose & CI** | `MEDIUM` | Helium `Medium` | Menyatukan beberapa dependensi & versi crate/Gradle agar bersih sejak hari pertama. | `T0.1`, `T0.3`, `T0.6`, `T4.1` |
| 7 | **Golden Pattern Pertama (CRUD / SSR / Dashboard)** | `MEDIUM` | Helium `Medium` | Kualitas pola pertama menentukan kualitas 5+ tiket `LOW` yang menyalinnya. | `T1.4`, `T1.7`, `T3.6` |
| 8 | **Auth Google JWKS, RBAC Extractors, Session & CSRF** | `MEDIUM` | Helium `Medium` *(atau Neon `Low`)* | Membutuhkan ketelitian validasi token, cookie flags, dan scoping `user_hospitals`. | `T1.1`, `T1.2` |
| 9 | **Fitur Multi-File Ber-State (Web SSR+HTMX / Android MVVM / S3 / FCM / Worker)** | `MEDIUM` | Helium `Medium` | Melibatkan beberapa file/layer sekaligus (service + handler + template/Compose + test), tapi alurnya linear. | `T2.1`, `T2.4`–`T2.7`, `T3.2`–`T3.5`, `T3.7`, `T4.4`, `T4.5`, `T4.7`, `T4.8`, `T5.1`, `T6.2`, `T6.4` |
| 10 | **Zona Finansial Kritis (QRIS `unique_code`, HMAC Webhook, Rekonsiliasi)** | `HIGH` | Neon `Medium`/`High` | Risiko kerugian uang nyata, partial unique index collision, timing attack, dan *late payment*. | `T2.2`, `T2.3`, `T2.9` |
| 11 | **Konkurensi DB (`SELECT ... FOR UPDATE`), Kuota Harian, Offline Sync Android** | `HIGH` | Neon `Medium`/`High` *(atau Orchestrator)* | Rentan *deadlock*, *race condition*, *duplicate proof*, dan edge-case jaringan putus-nyambung. | `T3.1`, `T3.9`, `T4.6` |
| 12 | **Keamanan Kritis (2FA TOTP, Audit IDOR/Pen-Test, E2E Penuh)** | `HIGH` | Neon `Medium`/`High` | Memerlukan pemikiran adversarial (*threat modeling*) lintas seluruh endpoint & peran. | `T1.3`, `T5.7` |

---

## 4. Strategi Pacing Kuota Mingguan (Jendela 5 Jam & 7 Hari)

Agar kuota tidak habis di hari ke-2 dalam seminggu:

### Pola Ritme Mingguan yang Disarankan (Target 8–10 Tiket/Minggu)
- **Hari 1–2 (Pembangunan Pondasi / Zona Kritis)**: Kerjakan **1 tiket `HIGH`** (saat kuota segar) + **2 tiket `MEDIUM`** (*Golden Pattern*).
- **Hari 3–5 (Eksekusi Cepat Bervolume Tinggi)**: Kerjakan **3–4 tiket `LOW`** per jendela 5 jam (batch maksimal 2 tiket `LOW` dalam 1 sesi bila berada di crate yang sama, misalnya `T1.5` + `T1.6`).
- **Hari 6 (Integrasi & Verifikasi)**: Kerjakan **1–2 tiket `MEDIUM`** integrasi Web/Android + uji `cargo test --workspace`.
- **Cadangan 15% Kuota**: Sisakan ~15% kuota mingguan khusus untuk *escalation debugging* (jika terjadi error sulit).

### 7 Aturan Emas Penghematan Token & Kuota
1. **1 Sesi = 1 Tiket Atomik** *(kecuali batch maks 2–3 tiket `LOW` di crate yang sama)*. Sesi panjang (> 20 giliran) menggandakan biaya *cached/uncached input tokens* di setiap pesan baru. Mulai chat baru untuk tiket berikutnya!
2. **Jangan Pernah Minta "Baca Semua Docs"**: Selalu salin daftar `Konteks Wajib` dari tiket (rata-rata hanya 1–2 dokumen + 1 file *Golden Pattern*).
3. **Compile Sempit Dulu**: Instruksikan agent menjalankan `cargo check -p ayobantu-<crate>` (1–3 dtk) selama iterasi, dan baru menjalankan `cargo test --workspace` sekali sebelum selesai.
4. **2-Strike Escalation Circuit Breaker**:
   - Bila model `LOW` gagal menyelesaikan error `borrow checker`, `SQLx`, atau test yang sama sebanyak **2× percobaan**, **STOP segera** — jangan biarkan model `LOW` mengulang 8×!
   - Tutup sesi, catat pesan error eksak di `docs/PROGRESS.md`, lalu buka sesi baru dengan model **1 tingkat lebih tinggi** (`LOW → MEDIUM`, atau `MEDIUM → HIGH`).
5. **Manfaatkan `Orchestrator` Hanya untuk Perubahan Lintas-Crate Besar**: Jika suatu saat kontrak API berubah dan menyentuh `domain` + `db` + `services` + `api` + `web` + `android`, gunakan mode Orchestrator (Neon menyusun rencana, Helium mengeksekusi perubahan per modul).
6. **Hindari Menyisipkan Log Terminal Raksasa**: Saat eskalasi bug, tempel hanya 20–40 baris error compiler/test yang relevan, bukan seluruh log build ratusan baris.
7. **Wajib Ritual Handoff 5 Baris**: Setiap sesi berakhir dengan pembaruan `docs/PROGRESS.md` sehingga sesi berikutnya langsung mulai bekerja di giliran ke-1 tanpa eksplorasi ulang.

---

## 5. Template Prompt Siap Salin (Session Starter Prompts)

### A. Template Sesi `LOW` (Pakai Gemini Helium `Low`)
```text
Aktifkan skill `session-handoff` dan `rust-backend` (atau `rust-web-ssr` / `android-compose`).
Kerjakan tiket `T?.?` dari `docs/07-roadmap-and-tasks.md`.
Aturan hemat konteks:
1. Baca HANYA `docs/PROGRESS.md`, bagian tiket `T?.?`, file konteks wajib yang tercantum di tiket, dan file Golden Pattern yang dirujuk.
2. Ikuti pola Golden Pattern persis; jangan refactor file di luar ruang lingkup tiket.
3. Jalankan `cargo check -p <crate>` untuk loop cepat, lalu jalankan perintah verifikasi wajib tiket.
4. Jika gagal memperbaiki error yang sama 2x, STOP (2-Strike Rule) dan laporkan error eksak.
5. Setelah lulus semua test, perbarui `docs/PROGRESS.md` (status DONE + handoff 5 baris).
```

### B. Template Sesi `MEDIUM` (Pakai Gemini Helium `Medium` / Neon `Low`)
```text
Aktifkan skill `session-handoff` dan skill stack terkait (`rust-backend` / `rust-web-ssr` / `android-compose`).
Kerjakan tiket `T?.?` dari `docs/07-roadmap-and-tasks.md`.
1. Baca `docs/PROGRESS.md` dan hanya dokumen konteks yang tercantum pada tiket `T?.?`.
2. Implementasikan kode produksi yang bersih, idiomatik, bebas `unwrap()`, patuh pada semua Hard Guardrails di `AGENTS.md`, beserta automated test-nya.
3. Jika ini tiket Golden Pattern, pastikan struktur kode rapi & mudah direplikasi oleh sesi `LOW` berikutnya, lalu daftarkan path file-nya di tabel Golden Patterns `docs/PROGRESS.md`.
4. Jalankan seluruh gate verifikasi (`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test`) lalu tutup dengan update handoff di `docs/PROGRESS.md`.
```

### C. Template Sesi `HIGH` (Pakai Gemini Neon `Medium`/`High` atau Orchestrator)
```text
Aktifkan skill `session-handoff` + skill domain terkait (`qris-payment-integrity` / `rust-backend` / `android-compose`).
Kerjakan tiket kritikal `T?.?` dari `docs/07-roadmap-and-tasks.md`.
Ini zona risiko tinggi (uang / konkurensi / offline sync / keamanan):
1. Baca `docs/PROGRESS.md`, tiket `T?.?`, dan dokumen konteks wajib secara teliti.
2. Verifikasi semua edge case (race condition paralel, idempotensi, replay attack, amount mismatch, IDOR, deadlock ordering) sebelum menulis kode.
3. Implementasikan beserta test konkurensi/keamanan nyata (`#[sqlx::test]` dengan `tokio::join!` atau WorkManager retry test).
4. Pastikan seluruh gate verifikasi lulus 100%, lalu catat ringkasan arsitektur & *gotchas* di `docs/PROGRESS.md`.
```

### D. Template Eskalasi Bugfix (Setelah *2-Strike Rule*)
```text
Sesi sebelumnya berhenti via 2-Strike Rule pada tiket `T?.?`.
1. Baca catatan blocker terbaru di `docs/PROGRESS.md` dan file terkait saja.
2. Error eksak yang perlu diselesaikan:
   <tempel 15-30 baris error eksak di sini>
3. Cari akar masalahnya secara tuntas (jangan workaround sementara), perbaiki, jalankan gate verifikasi penuh, dan perbarui `docs/PROGRESS.md` ke DONE.
```
