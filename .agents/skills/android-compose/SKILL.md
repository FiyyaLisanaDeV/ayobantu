---
name: android-compose
description: >-
  Use this skill whenever building, modifying, or testing the AyoBantu Android
  app (Kotlin, Jetpack Compose, Hilt, Retrofit, Room, WorkManager, CameraX,
  Credential Manager, FCM) under android/.
---

# AyoBantu Android Kotlin & Jetpack Compose Conventions

## 1. Module & Architecture Layout
- **Minimum SDK**: Android 8.0 (API 26), Target SDK terbaru.
- **Single APK, Role-Based Navigation**: Setelah login, routing otomatis memisahkan tampilan `customer` (Nasabah) dan `courier` (Petugas Antar). Beranda Nasabah tetap dapat dibuka tanpa login (*guest-first*).
- **Multi-Module Structure**:
  - `:app` — Application class, Hilt graph, NavHost root, FCM service.
  - `:core:network` — Retrofit + OkHttp + Kotlinx Serialization DTOs (mirror `docs/api/openapi.yaml`), Bearer auth interceptor, `Idempotency-Key` header helper.
  - `:core:db` — Room database (cache tugas petugas + antrean bukti serah offline `PendingProofEntity` dengan `client_uuid`).
  - `:core:ui` — Compose Material 3 theme (`#0B3D91`, `#FACC3B`, `#1565C0`, `#F0F6FC`), wave header composable, bottle illustration, stepper, timeline, format Rupiah & WITA.
  - `:feature:home` — Story slider (respek *reduce motion*), campaign cards, rekap publik.
  - `:feature:order` — Detail paket, form pesan (pilih RS / "di mana saja", qty, pesan penerima, opsi anonim), Google Credential Manager sign-in gate, layar QRIS + countdown + tombol "Cek status pembayaran" (selalu fetch dari server!), riwayat & pelacakan bukti serah.
  - `:feature:courier` — Daftar tugas hari ini (Room-backed), detail tugas, mulai antar, CameraX proof capture & WorkManager sync status indicator.
  - `:feature:account` — Profil, logout (hapus FCM token via API), hapus akun (`DELETE /api/v1/me` — wajib Play Store).

## 2. Offline-First Courier Proof Sync (CRITICAL)
Petugas antar bekerja di bangsal RSUD dengan sinyal lemah/putus-putus:
1. Daftar tugas hari ini disimpan di Room agar tetap terbuka saat offline.
2. Saat petugas mengambil foto bukti:
   - **Wajib CameraX langsung** — **JANGAN** sediakan picker galeri.
   - Tampilkan banner/overlay mencolok **"Tanpa wajah pasien"** sebelum tombol shutter.
   - Kompres gambar ke JPEG **≤ 500 KB** dan **hapus seluruh metadata EXIF** (GPS, model perangkat, timestamp kamera) sebelum disimpan ke internal app storage.
3. Buat `client_uuid` (UUID v4) di klien, simpan ke tabel Room `pending_proofs`, lalu enqueue `OneTimeWorkRequest` (WorkManager) dengan `NetworkType.CONNECTED` dan exponential backoff.
4. Worker mengirim `client_uuid` ke `POST /api/v1/courier/tasks/{id}/proofs`. Server menjamin idempotensi lewat unique constraint `delivery_proofs.client_uuid` sehingga retry saat sinyal buruk **tidak pernah menggandakan bukti**.
5. Hapus file lokal sementara setelah status sync `SYNCED`.

## 3. Payment, Privacy & Play Store Compliance
- Status pembayaran `PAID` **wajib** dibaca dari `GET /api/v1/orders/{code}` — jangan pernah menandai lunas dari state lokal.
- Barang fisik (air mineral) dibayar lewat QRIS — **JANGAN** integrasikan Google Play Billing.
- Sediakan alur **Hapus Akun** yang nyata dan mudah ditemukan di `:feature:account`.
- **DILARANG** memakai kata `"donasi"` atau `"sumbangan"` di `strings.xml` maupun teks Compose.

## 4. Verification Commands
```bash
./gradlew :core:ui:testDebugUnitTest :feature:order:testDebugUnitTest :feature:courier:testDebugUnitTest
./gradlew assembleDebug
# Audit copywriting anti-donasi:
! rg -i '\b(donasi|sumbangan|berdonasi)\b' android/
```
