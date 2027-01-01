---
description: Aturan spesifik direktori android/ untuk pengembangan Android Kotlin Jetpack Compose AyoBantu. Salin ke android/AGENTS.md saat T4.1.
---

# Android Rules (`android/AGENTS.md`)

- **Minimum SDK**: API 26 (Android 8.0), Kotlin + Jetpack Compose + Hilt + Retrofit + Room + WorkManager + CameraX + Credential Manager + FCM.
- **Guest-First**: Beranda & detail program dapat dibuka tanpa login; Google Sign-In diminta saat checkout/bayar atau dari menu Akun.
- **Pembayaran**: Barang fisik dibayar lewat QRIS (JANGAN gunakan Google Play Billing). Status `PAID` selalu diambil dari server (`GET /api/v1/orders/{code}/payment-status`).
- **Kamera & Offline Petugas**: Wajib CameraX langsung (tanpa galeri), tampilkan pengingat *"Tanpa wajah pasien"*, kompres JPEG ≤ 500 KB, hapus seluruh EXIF, simpan Room dengan `client_uuid` (UUID v4), dan sinkronkan via WorkManager.
- **Privasi & Legal**: Jangan simpan data pasien; dilarang kata *"donasi"* / *"sumbangan"* di `strings.xml`; sediakan menu **Hapus Akun** (`DELETE /api/v1/me`).
- Aktifkan skill `android-compose` saat mengerjakan modul di direktori ini.
