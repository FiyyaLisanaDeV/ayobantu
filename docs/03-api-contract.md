# 03 · Kontrak REST API (`/api/v1`), Rute Web SSR & Interface QRIS

> Seluruh endpoint JSON di `crates/api` WAJIB diberi anotasi `#[utoipa::path(...)]` agar `docs/api/openapi.yaml` tergenerasi otomatis sebagai kontrak resmi untuk klien Android Kotlin.

## 1. Konvensi Umum REST API (`/api/v1`)
- **Base URL**: `/api/v1`
- **Content-Type**: `application/json` (kecuali unggah bukti multipart `multipart/form-data` atau ekspor `.csv`).
- **Autentikasi API**: Header `Authorization: Bearer <token>` (Android & klien API).
- **Cursor Pagination**: Query `?cursor=<opaque_base64>&limit=20` (default `20`, max `100`). Format respons daftar:
  ```json
  {
    "data": [],
    "next_cursor": "eyJjcmVhdGVkX2F0Ijoi...",
    "has_more": true
  }
  ```
- **Format Galat Seragam**:
  ```json
  {
    "code": "QUOTA_EXCEEDED",
    "message": "Kuota harian RSUD Abunawas Kendari untuk tanggal tersebut sudah penuh.",
    "errors": {}
  }
  ```

### Daftar Error Code Standar (`crates/domain::ApiErrorCode`)
| HTTP | `code` | Keterangan |
| :---: | :--- | :--- |
| `400` | `VALIDATION_ERROR` | Input tidak valid (detail field ada di `errors`) |
| `401` | `UNAUTHENTICATED` | Token tidak ada / tidak valid / kedaluwarsa |
| `401` | `INVALID_WEBHOOK_SIGNATURE` | HMAC-SHA256 atau timestamp webhook QRIS tidak valid |
| `403` | `FORBIDDEN` | Peran tidak berhak atau di luar cakupan `user_hospitals` |
| `403` | `TOTP_REQUIRED` | Akun Manager/Admin belum mengaktifkan/verifikasi 2FA |
| `403` | `SELF_VERIFICATION_FORBIDDEN` | Petugas mencoba memverifikasi bukti miliknya sendiri |
| `404` | `NOT_FOUND` | Sumber daya tidak ditemukan (termasuk akses lintas pemilik/IDOR) |
| `409` | `IDEMPOTENCY_CONFLICT` | `Idempotency-Key` dipakai ulang dengan payload berbeda |
| `409` | `INVALID_STATE_TRANSITION` | Transisi status pesanan/pengantaran tidak sah |
| `409` | `ALLOCATION_EXCEEDS_QTY` | Total alokasi melebihi `orders.qty` |
| `409` | `QUOTA_EXCEEDED` | Total paket terjadwal melebihi `hospitals.daily_quota` |
| `409` | `AMOUNT_MISMATCH` | Nominal callback QRIS tidak cocok dengan `payments.amount` |
| `422` | `PAYMENT_UNIQUE_CODE_EXHAUSTED` | Tidak tersedia kode unik Rp1–999 untuk nominal ini saat ini |
| `429` | `RATE_LIMITED` | Melebihi batas permintaan |

## 2. Daftar Endpoint REST API (`/api/v1`)

### 2.1 Auth & Akun
| Method | Endpoint | Peran | Keterangan |
| :--- | :--- | :--- | :--- |
| `POST` | `/auth/google` | Publik | Body: `{ id_token, fcm_token?, platform? }`. Verifikasi Google JWKS, auto-register `customer`, return `{ token, user }`. |
| `POST` | `/auth/2fa/setup` | Manager/Admin | Generate TOTP secret + `otpauth://` URI. |
| `POST` | `/auth/2fa/verify` | Manager/Admin | Body: `{ code }`. Aktivasi atau verifikasi 2FA sesi berjalan. |
| `POST` | `/auth/logout` | Login | Cabut token aktif & hapus `device_tokens` terkait. |
| `GET` | `/me` | Login | Profil user, role, status 2FA, dan daftar `hospital_ids` (bila Manager/Courier). |
| `DELETE` | `/me` | Login | Hapus/anonimisasi akun sesuai syarat Play Store & UU PDP (riwayat finansial tetap tersimpan secara anonim). |
| `POST` | `/me/device-tokens` | Login | Daftarkan / perbarui token FCM perangkat. |

### 2.2 Publik (Tanpa Login)
| Method | Endpoint | Peran | Keterangan |
| :--- | :--- | :--- | :--- |
| `GET` | `/home` | Publik | Return `{ slides: StorySlide[], programs: ProgramCard[], stats: PublicStats }`. |
| `GET` | `/programs/{slug}` | Publik | Detail program, daftar `packages` aktif, slide program, dan statistik tersalurkan. |
| `GET` | `/hospitals` | Publik | Daftar RS aktif (`id`, `name`, `city`, `daily_quota`). |
| `GET` | `/stats` | Publik | Rekap publik `{ total_sold_packages, total_delivered_packages, active_hospitals }`. |

### 2.3 Pesanan & Pembayaran (Nasabah / Pemilik)
| Method | Endpoint | Peran | Keterangan |
| :--- | :--- | :--- | :--- |
| `POST` | `/orders` | Login | Header wajib `Idempotency-Key`. Body: `{ package_id, hospital_id?, qty, is_anonymous?, recipient_message? }`. Server hitung `unit_price` & `total`. Return `201` (atau `200` bila idempoten). |
| `GET` | `/orders` | Pemilik | Daftar riwayat pesanan milik user (cursor pagination). |
| `GET` | `/orders/{code}` | Pemilik | Detail pesanan, nota, status pembayaran, linimasa distribusi, dan presigned URL bukti serah (hanya jika `VERIFIED`). |
| `POST` | `/orders/{code}/payments` | Pemilik | Buat percobaan bayar QRIS (atau kembalikan payment `PENDING` yang belum kedaluwarsa). Return `{ payment_id, gateway_ref, amount, unique_code, qr_string, expired_at }`. |
| `GET` | `/orders/{code}/payment-status` | Pemilik | Cek status pembayaran terbaru langsung dari server (dipakai tombol *"Cek status pembayaran"*). |
| `GET` | `/orders/{code}/payments/qr.png` | Pemilik | Unduh gambar QRIS Dinamis PNG resolusi tinggi (untuk skenario bayar dari 1 HP via *Scan dari Galeri*). |
| `POST` | `/orders/{code}/payments/report-paid` | Pemilik | Pasang flag `customer_reported_paid_at = NOW()` (*"Saya Sudah Bayar, Bantu Cek"*, rate-limited) — **TIDAK PERNAH** mengubah status menjadi `PAID`. |
| `GET` | `/payments/{id}/events` | Pemilik | Stream **SSE (Server-Sent Events)** via Redis Pub/Sub untuk update instan layar bayar ke Nota Lunas (< 200 ms saat webhook diterima). |

### 2.4 Webhook Sistem QRIS & Relay HP Merchant
| Method | Endpoint | Peran | Keterangan |
| :--- | :--- | :--- | :--- |
| `POST` | `/webhooks/qris` | Sistem QRIS / Relay | Header: `X-QRIS-Signature` (HMAC-SHA256 hex) & `X-QRIS-Timestamp` (epoch seconds, ±300 dtk). Mendukung **Dual-Format Payload**: (A) `merchant_relay` dari `ayobantu-relay` (diparsing `notification_matcher.rs`) & (B) `structured_acquirer` (SNAP BI/PJP). Idempoten, balas `200 OK`. |
| `POST` | `/webhooks/qris/heartbeat` | Relay HP Merchant | Ping kesehatan setiap 2 menit (`{ device_id, listener_connected, battery_pct, app_version }`, bertanda tangan HMAC-SHA256) ke Redis `ayobantu:qris:relay:heartbeat` untuk watchdog 5 menit. |

### 2.5 Petugas Antar (`courier`)
| Method | Endpoint | Peran | Keterangan |
| :--- | :--- | :--- | :--- |
| `GET` | `/courier/tasks` | Courier | Daftar tugas pengantaran milik petugas (`SCHEDULED`, `IN_TRANSIT`, `REJECTED` perlu unggah ulang). Mendukung `?date=YYYY-MM-DD` (WITA). |
| `GET` | `/courier/tasks/{id}` | Courier | Detail tugas: RS, bangsal, total paket, daftar pesanan dialokasikan (tanpa data pasien; pesan penerima yang `APPROVED` saja). |
| `POST` | `/courier/tasks/{id}/start` | Courier | Ubah status `SCHEDULED → IN_TRANSIT`. |
| `POST` | `/courier/tasks/{id}/proofs` | Courier | `multipart/form-data`: `client_uuid` (UUID v4), `qty`, `received_by` (nama petugas bangsal), `captured_at` (ISO-8601 UTC), `photo` (JPEG/WebP ≤ 500 KB, server validasi + strip EXIF). Idempoten berdasarkan `client_uuid`. Ubah status distribusi → `HANDED_OVER`. |

### 2.6 Dashboard Manager (`manager` / `admin` + 2FA)
| Method | Endpoint | Peran | Keterangan |
| :--- | :--- | :--- | :--- |
| `GET` | `/manager/summary` | Manager+ | KPI Hari Ini: paket dibayar, belum dijadwalkan, dalam antar, menunggu verifikasi, mendekati/lewat SLA (>5d / >7d), bayar terlambat (`LATE_REVIEW`), status Relay QRIS. Tersaring `user_hospitals`. |
| `GET` | `/manager/queue` | Manager+ | Daftar pesanan `PAID` yang masih punya sisa qty belum dialokasikan, urut FIFO (`paid_at ASC`). Filter `?hospital_id=...&anywhere=true`. |
| `GET` | `/manager/distributions` | Manager+ | Kalender & daftar jadwal per RS/bangsal + sisa kuota harian. |
| `POST` | `/manager/distributions` | Manager+ | Buat jadwal & alokasi batch FIFO dalam 1 transaksi `SELECT ... FOR UPDATE`. Body: `{ ward_id, courier_id, scheduled_at, allocations: [{ order_id, qty }] }`. |
| `PATCH` | `/manager/distributions/{id}` | Manager+ | Ubah petugas, ubah waktu, atau batalkan (`CANCELLED` → kembalikan pesanan `ALLOCATED → PAID`). |
| `GET` | `/manager/couriers` | Manager+ | Daftar petugas di cakupan RS beserta beban tugas hari ini, selesai, dan ditolak. |
| `GET` | `/manager/proofs` | Manager+ | Antrean bukti `PENDING` dengan presigned URL foto berumur pendek. |
| `POST` | `/manager/proofs/{id}/verify` | Manager+ | Setujui bukti (`verified_by != uploaded_by`), perbarui `allocations.delivered_qty`, transisi order → `DELIVERED` (atau kembali `PAID` jika serah kurang), trigger FCM push ke nasabah. |
| `POST` | `/manager/proofs/{id}/reject` | Manager+ | Body: `{ reject_reason }`. Tolak bukti, ubah distribusi → `REJECTED`, kirim FCM push ke petugas untuk unggah ulang. |
| `GET` | `/manager/issues` | Manager+ | Daftar kendala: serah kurang, lewat SLA (>5d/>7d), pembayaran terlambat (`LATE_REVIEW`), mutasi tak cocok (`UNMATCHED`). |
| `GET` | `/manager/payments` | Manager+ | Console 5-tab pemilahan pembayaran (`?tab=action_needed\|pending\|paid\|expired`, `?source=...`, `?q=...`, cursor pagination) + status live Relay HP Merchant. |
| `POST` | `/manager/payments/{id}/manual-verify` | Manager+ | Cadangan verifikasi mutasi manual (wajib `mutation_ref` & `paid_amount`, dicatat di `audit_logs` + `confirmation_source='MANUAL_MANAGER'`). |
| `POST` | `/manager/payments/{id}/late-review` | Manager+ | Selesaikan `LATE_REVIEW`: `{ action: "ACCEPT_TO_QUEUE" \| "REJECT_TO_REFUND", reason }` (transaksional + `audit_logs`). |
| `GET/POST` | `/manager/payment-events/unmatched`, `/manager/payment-events/{id}/resolve` | Manager+ | Daftar & penyelesaian mutasi `UNMATCHED`/`AMOUNT_MISMATCH`: `{ action: "PAIR_TO_ORDER" \| "IGNORE_NON_PLATFORM" \| "MARK_REFUND", order_id?, note }`. |
| `POST` | `/manager/refunds` | Manager+ | Ajukan refund untuk qty belum diserahkan (`status = REQUESTED`). |

### 2.7 Dashboard Admin (`admin` + 2FA)
| Method | Endpoint | Peran | Keterangan |
| :--- | :--- | :--- | :--- |
| `CRUD` | `/admin/programs` | Admin | List, create, update, ubah status (`draft`/`coming_soon`/`active`/`closed`). |
| `CRUD` | `/admin/packages` | Admin | List, create, update harga/isi/status aktif. |
| `CRUD` | `/admin/hospitals` | Admin | List, create, update `daily_quota` & status aktif. |
| `CRUD` | `/admin/wards` | Admin | List, create, update bangsal per RS. |
| `CRUD` | `/admin/slides` | Admin | List, create, update urutan & gambar `story_slides`. |
| `CRUD` | `/admin/users` | Admin | List, ubah peran (`customer`/`courier`/`manager`/`admin`), tetapkan `user_hospitals`, nonaktifkan akun. |
| `GET/POST` | `/admin/refunds`, `/admin/refunds/{id}/approve` | Admin | Setujui refund + unggah bukti transfer manual (`transfer_proof`), ubah order → `REFUNDED` jika penuh & catat `REFUND_OUT` di ledger. |
| `CRUD` | `/admin/expenses` | Admin | Catat biaya usaha per program + unggah struk (S3 privat) & catat `EXPENSE_OUT` di ledger. |
| `GET` | `/admin/audit-logs` | Admin | Filter by `entity`, `action`, `actor_id`, rentang tanggal (cursor pagination). |
| `POST/GET` | `/custom-requests`, `/custom-requests/{id}/approve` | Nasabah | Kirim permintaan khusus (`NEW`), lihat daftar penawaran, dan setujui penawaran (`APPROVED` → otomatis buat `orders` `PENDING`). |
| `GET/POST` | `/admin/custom-requests`, `/admin/custom-requests/{id}/{quote,reject}` | Manager+ | Kelola permintaan khusus (split-view): kirim penawaran (`quoted_package_price`, `quoted_delivery_fee`, `quoted_cost_price`, `quote_expires_at`) atau tolak dengan alasan. |
| `GET` | `/admin/finance/summary` | Admin | Query `?from=YYYY-MM-DD&to=YYYY-MM-DD&program_id=`. Laporan Laba Rugi (P&L), Gross/Net Margin, *Unit Economics* per paket, dan Saldo Kas / Modal Kerja (semua integer `Rupiah(i64)`). |
| `GET` | `/admin/finance/reconciliation` | Admin | Query `?from=YYYY-MM-DD&to=YYYY-MM-DD`. Rekonsiliasi harian: `SUM(orders.total) + SUM(payments.unique_code) == SUM(payments.amount)` & net setelah MDR. |
| `GET` | `/admin/finance/transactions` | Admin | History Transaksi *append-only* (`financial_transactions`) dengan filter `direction`, `tx_type`, tanggal WITA, pencarian `q`, dan cursor pagination. |
| `POST` | `/admin/finance/capital` | Admin | Catat suntikan modal (`CAPITAL_IN`) atau penarikan modal (`CAPITAL_OUT`) + bukti transfer S3 privat + `audit_logs`. |
| `GET` | `/admin/reports/{orders,distributions,finance,transactions,pnl,reconciliation}.csv` | Admin | Streaming ekspor CSV (tanggal ditampilkan dalam WITA, nominal integer Rupiah). |

## 3. Rute Web SSR & HTMX Partials (`crates/web`)

| Area | Rute SSR Utama | Partial HTMX Kunci |
| :--- | :--- | :--- |
| **Web Publik** | `/`, `/cerita`, `/program/{slug}`, `/privasi`, `/syarat`, `/hapus-akun` | `/partials/home-stats` |
| **Web Nasabah** | `/login`, `/bayar/{code}`, `/pesanan`, `/pesanan/{code}`, `/permintaan-khusus` | SSE `/api/v1/payments/{id}/events` + fallback `GET /bayar/{code}/status` (`every 5s`, stop dengan HTTP `286` saat final) |
| **Dashboard Manager** | `/manager` (Ringkasan), `/manager/payments` (5-Tab Pembayaran & Rekonsiliasi), `/manager/pengantaran` (Kanban 4 kolom), `/manager/antrean`, `/manager/jadwal`, `/manager/petugas`, `/manager/verifikasi`, `/manager/kendala`, `/manager/laporan` | `GET /manager/partials/live-status` (`every 30s`), `POST /manager/verifikasi/{id}/approve`, `POST /manager/verifikasi/{id}/reject` |
| **Dashboard Admin** | `/admin/programs`, `/admin/packages`, `/admin/hospitals`, `/admin/wards`, `/admin/slides`, `/admin/users`, `/admin/payments`, `/admin/custom-requests`, `/admin/refunds`, `/admin/expenses`, `/admin/finance`, `/admin/finance/transactions`, `/admin/audit-logs` | Form modal `<dialog>` CRUD, split-view penawaran, kalkulator margin, & filter tabel HTMX |

## 4. Kontrak Integrasi Sistem QRIS Sendiri (`crates/payment`)

```rust
pub struct CreateChargeRequest {
    pub order_code: String,
    pub amount: Rupiah,          // sudah ditambah unique_code Rp1-999 (order.total + unique_code)
    pub expired_at: DateTime<Utc>,
}

pub struct ChargeResponse {
    pub gateway_ref: String,
    pub qr_string: String,
}

pub struct GatewayStatusResponse {
    pub status: GatewayPaymentStatus, // Pending | Paid | Expired | Failed
    pub paid_amount: Option<Rupiah>,
    pub paid_at: Option<DateTime<Utc>>,
    pub rrn: Option<String>,
}
```
- **Callback Signature**: `HMAC-SHA256(QRIS_WEBHOOK_SECRET, format!("{timestamp}.{raw_body}"))` dibandingkan dengan *constant-time comparison* (`subtle::ConstantTimeEq`).
- **Replay Window**: Tolak timestamp yang menyimpang > 300 detik dari waktu server UTC.
