# ADR-003: Sinkronisasi Bukti Petugas Offline-First (Room + WorkManager + `client_uuid`)

- **Status**: Accepted
- **Tanggal**: 2027-01-01

## Konteks
Petugas antar bekerja di dalam bangsal RSUD Abunawas Kendari yang sering memiliki sinyal seluler lemah atau terputus. Selain itu, UU PDP dan etika rumah sakit melarang penyimpanan data pasien dan foto wajah pasien.

## Keputusan
1. **Local-First Cache**: Daftar tugas hari ini disimpan di Room (`CachedTaskEntity`) sehingga petugas tetap dapat melihat detail bangsal dan jumlah paket tanpa koneksi internet.
2. **Camera-Only + Sanitization**: Foto bukti hanya diambil dari **CameraX** (bukan galeri) setelah menampilkan peringatan *"Tanpa wajah pasien"*, langsung dikompres menjadi JPEG **≤ 500 KB** dan seluruh metadata **EXIF dihapus** (di Android sebelum disimpan, lalu diverifikasi/dibersihkan ulang di server Rust sebagai *defense-in-depth*).
3. **Exactly-Once Sync via `client_uuid`**: Setiap bukti diberi `client_uuid` (UUID v4) di perangkat, disimpan ke Room (`PendingProofEntity`), dan diunggah oleh WorkManager (`ProofSyncWorker`) dengan constraint `NetworkType.CONNECTED` dan exponential backoff.
4. **Server Idempotency**: Kolom `delivery_proofs.client_uuid` memiliki constraint `UNIQUE`. Bila retry terjadi akibat putus sinyal setelah server menerima data, server mengembalikan `200 OK` dengan ID bukti yang sama tanpa membuat baris atau objek S3 ganda.

## Konsekuensi
- Bukti tetap aman walau aplikasi ditutup atau sinyal hilang di dalam gedung RSUD.
- File foto lokal di perangkat petugas otomatis dihapus segera setelah status sinkronisasi menjadi `SYNCED`.
