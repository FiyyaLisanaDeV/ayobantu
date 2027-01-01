# ADR-004: Model RBAC 5 Peran, Scoping `user_hospitals`, 2FA Wajib & Anti-Self-Verify

- **Status**: Accepted
- **Tanggal**: 2027-01-01

## Konteks
AyoBantu mengelola transaksi uang, pengantaran fisik, dan persetujuan refund yang rentan terhadap kesalahan operasional, akses lintas-RS, maupun konflik kepentingan bila petugas bisa memverifikasi buktinya sendiri.

## Keputusan
1. Sistem menetapkan **5 peran**: `public` (tanpa login), `customer` (default login Google pertama), `courier`, `manager`, dan `admin`.
2. **Scoping RS (`user_hospitals`)**: Seluruh query & mutasi Dashboard Manager otomatis difilter pada daftar `hospital_id` yang ditetapkan untuk user tersebut. `admin` memiliki akses seluruh RS.
3. **2FA TOTP Wajib**: Extractor Axum `RequireManager` dan `RequireAdmin` menolak permintaan dengan `403 TOTP_REQUIRED` apabila 2FA belum diaktifkan atau belum diverifikasi pada sesi aktif.
4. **Pemisahan Tugas (*Segregation of Duties*)**:
   - **Verifikasi Bukti**: `delivery_proofs.verified_by != delivery_proofs.uploaded_by` ditegakkan di service & database (`403 SELF_VERIFICATION_FORBIDDEN`).
   - **Refund**: `manager` hanya dapat mengajukan (`REQUESTED`); hanya `admin` yang dapat menyetujui & mengunggah bukti transfer (`COMPLETED`).
5. **Anti-IDOR**: Seluruh akses pesanan oleh `customer` memfilter `WHERE code = $1 AND user_id = $2` dan mengembalikan `404 NOT_FOUND` bila tidak cocok.

## Konsekuensi
- Seluruh aksi sensitif tercatat di `audit_logs` (append-only) bersama `actor_id`, `before`, dan `after`.
- Pengujian otomatis (`QA-08` & `QA-09`) wajib menguji seluruh batasan RBAC ini pada setiap run CI.
