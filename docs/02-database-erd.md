# 02 · Model Data, ERD (20 Tabel PostgreSQL) & State Machine

> Skema ini mengonsolidasikan **12 tabel ERD v0.1**, **5 tabel tambahan Tech Spec v0.2**, serta **3 tabel baru dari 11-Board Mockup HTML & Modul Keuangan** (`order_items`, `custom_requests`, `financial_transactions`) ke dalam **20 tabel PostgreSQL 16** yang siap untuk migrasi `SQLx`.

## 1. Konvensi Database Wajib
- **Primary Key**: `UUID` (`gen_random_uuid()`, PostgreSQL `pgcrypto` / built-in PG 16) untuk semua tabel agar aman dari enumerasi ID publik (anti-IDOR) dan sinkron dengan `client_uuid`.
- **Uang**: `BIGINT` (integer Rupiah, dipetakan ke `Rupiah(i64)` di Rust). Selalu beri `CHECK (amount >= 0)` atau `> 0`.
- **Waktu**: `TIMESTAMPTZ` disimpan dalam **UTC**. Pengelompokan kuota harian per RS menggunakan tanggal lokal WITA (`(scheduled_at AT TIME ZONE 'Asia/Makassar')::date`).
- **Enum / Status**: Gunakan `TEXT` dengan `CHECK (...)` constraint eksplisit (lebih mudah dimigrasi daripada PostgreSQL `CREATE TYPE ... ENUM`, sekaligus dipetakan 1:1 ke enum Rust di `crates/domain`).

## 2. Diagram ERD (17 Tabel)

```mermaid
erDiagram
    programs ||--o{ programs : "parent_id"
    programs ||--o{ packages : "has"
    programs ||--o{ story_slides : "optional"
    programs ||--o{ expenses : "tracks"
    users ||--o{ orders : "places"
    users ||--o{ user_hospitals : "scoped_to"
    users ||--o{ device_tokens : "owns"
    users ||--o{ distributions : "courier_id"
    users ||--o{ delivery_proofs : "verified_by"
    users ||--o{ refunds : "requested_or_approved"
    users ||--o{ audit_logs : "actor_id"
    hospitals ||--o{ wards : "contains"
    hospitals ||--o{ user_hospitals : "assigned"
    hospitals ||--o{ orders : "optional_target"
    packages ||--o{ orders : "ordered_as"
    orders ||--o{ payments : "paid_via"
    orders ||--o{ allocations : "allocated_to"
    payments ||--o{ payment_events : "logs"
    payments ||--o{ refunds : "refunded_by"
    wards ||--o{ distributions : "destination"
    distributions ||--o{ allocations : "fulfills"
    distributions ||--o{ delivery_proofs : "evidenced_by"
```

## 3. Spesifikasi Lengkap 17 Tabel PostgreSQL

### 3.1 `users`
| Kolom | Tipe | Constraint / Keterangan |
| :--- | :--- | :--- |
| `id` | `UUID` | `PRIMARY KEY DEFAULT gen_random_uuid()` |
| `google_sub` | `TEXT` | `UNIQUE` (nullable hanya jika akun dihapus/dianonimkan) |
| `email` | `TEXT` | `NOT NULL UNIQUE` |
| `name` | `TEXT` | `NOT NULL` |
| `phone` | `TEXT` | `NULL` |
| `role` | `TEXT` | `NOT NULL DEFAULT 'customer' CHECK (role IN ('customer','courier','manager','admin'))` |
| `totp_secret_encrypted` | `TEXT` | `NULL` (wajib terisi untuk `manager`/`admin` sebelum akses dashboard) |
| `totp_enabled_at` | `TIMESTAMPTZ` | `NULL` |
| `is_active` | `BOOLEAN` | `NOT NULL DEFAULT TRUE` |
| `deleted_at` | `TIMESTAMPTZ` | `NULL` (soft-delete + anonimisasi PII saat `DELETE /api/v1/me`) |
| `created_at`, `updated_at` | `TIMESTAMPTZ` | `NOT NULL DEFAULT NOW()` |

### 3.2 `programs` (Representasi "campaign" di kode)
| Kolom | Tipe | Constraint / Keterangan |
| :--- | :--- | :--- |
| `id` | `UUID` | `PRIMARY KEY DEFAULT gen_random_uuid()` |
| `parent_id` | `UUID` | `NULL REFERENCES programs(id)` (hirarki `AyoBantu -> BantuJaga`) |
| `name` | `TEXT` | `NOT NULL` |
| `slug` | `TEXT` | `NOT NULL UNIQUE` |
| `summary` | `TEXT` | `NOT NULL DEFAULT ''` (ringkasan card etalase) |
| `description` | `TEXT` | `NOT NULL DEFAULT ''` |
| `cover_url` | `TEXT` | `NULL` |
| `sort_order` | `INTEGER` | `NOT NULL DEFAULT 0` |
| `status` | `TEXT` | `NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','coming_soon','active','closed'))` |
| `created_at`, `updated_at` | `TIMESTAMPTZ` | `NOT NULL DEFAULT NOW()` |

### 3.3 `packages`
| Kolom | Tipe | Constraint / Keterangan |
| :--- | :--- | :--- |
| `id` | `UUID` | `PRIMARY KEY DEFAULT gen_random_uuid()` |
| `program_id` | `UUID` | `NOT NULL REFERENCES programs(id)` |
| `name` | `TEXT` | `NOT NULL` (contoh: `Paket Air Penjaga Pasien`) |
| `contents` | `TEXT` | `NOT NULL` (contoh: `3 botol × 1,5 L`) |
| `price` | `BIGINT` | `NOT NULL CHECK (price > 0)` (harga jual, mis. Rp30.000 = `30000`) |
| `cost_price` | `BIGINT` | `NOT NULL DEFAULT 0 CHECK (cost_price >= 0)` (modal barang / HPP per paket, mis. `19000`) |
| `daily_stock` | `INTEGER` | `NULL CHECK (daily_stock IS NULL OR daily_stock >= 0)` (opsional stok harian paket, Board 10) |
| `is_active` | `BOOLEAN` | `NOT NULL DEFAULT TRUE` |
| `created_at`, `updated_at` | `TIMESTAMPTZ` | `NOT NULL DEFAULT NOW()` |

### 3.4 `story_slides`
| Kolom | Tipe | Constraint / Keterangan |
| :--- | :--- | :--- |
| `id` | `UUID` | `PRIMARY KEY DEFAULT gen_random_uuid()` |
| `program_id` | `UUID` | `NULL REFERENCES programs(id)` (`NULL` = slide beranda utama) |
| `title` | `TEXT` | `NOT NULL` |
| `body` | `TEXT` | `NOT NULL DEFAULT ''` |
| `image_url` | `TEXT` | `NULL` |
| `sort_order` | `INTEGER` | `NOT NULL DEFAULT 0` |
| `is_active` | `BOOLEAN` | `NOT NULL DEFAULT TRUE` |
| `created_at`, `updated_at` | `TIMESTAMPTZ` | `NOT NULL DEFAULT NOW()` |

### 3.5 `hospitals`
| Kolom | Tipe | Constraint / Keterangan |
| :--- | :--- | :--- |
| `id` | `UUID` | `PRIMARY KEY DEFAULT gen_random_uuid()` |
| `name` | `TEXT` | `NOT NULL` (pilot: `RSUD Abunawas Kendari`) |
| `city` | `TEXT` | `NOT NULL` (`Kendari`) |
| `address` | `TEXT` | `NOT NULL DEFAULT ''` |
| `daily_quota` | `INTEGER` | `NOT NULL CHECK (daily_quota >= 0)` (batas paket terjadwal per hari WITA) |
| `is_active` | `BOOLEAN` | `NOT NULL DEFAULT TRUE` |
| `created_at`, `updated_at` | `TIMESTAMPTZ` | `NOT NULL DEFAULT NOW()` |

### 3.6 `wards`
| Kolom | Tipe | Constraint / Keterangan |
| :--- | :--- | :--- |
| `id` | `UUID` | `PRIMARY KEY DEFAULT gen_random_uuid()` |
| `hospital_id` | `UUID` | `NOT NULL REFERENCES hospitals(id)` |
| `name` | `TEXT` | `NOT NULL` |
| `capacity` | `INTEGER` | `NOT NULL DEFAULT 0 CHECK (capacity >= 0)` |
| `is_active` | `BOOLEAN` | `NOT NULL DEFAULT TRUE` |
| `created_at`, `updated_at` | `TIMESTAMPTZ` | `NOT NULL DEFAULT NOW()` |

### 3.7 `user_hospitals`
| Kolom | Tipe | Constraint / Keterangan |
| :--- | :--- | :--- |
| `user_id` | `UUID` | `NOT NULL REFERENCES users(id) ON DELETE CASCADE` |
| `hospital_id` | `UUID` | `NOT NULL REFERENCES hospitals(id) ON DELETE CASCADE` |
| `created_at` | `TIMESTAMPTZ` | `NOT NULL DEFAULT NOW()` |
| *Constraint* | `PRIMARY KEY (user_id, hospital_id)` | Membatasi cakupan `manager` dan `courier` per RS |

### 3.8 `orders`
| Kolom | Tipe | Constraint / Keterangan |
| :--- | :--- | :--- |
| `id` | `UUID` | `PRIMARY KEY DEFAULT gen_random_uuid()` |
| `code` | `TEXT` | `NOT NULL UNIQUE` (format ringkas: `AB-YYMMDD-XXXXXX`) |
| `user_id` | `UUID` | `NOT NULL REFERENCES users(id)` |
| `package_id` | `UUID` | `NOT NULL REFERENCES packages(id)` |
| `hospital_id` | `UUID` | `NULL REFERENCES hospitals(id)` (`NULL` = *"di mana saja dibutuhkan"*, diisi saat alokasi) |
| `qty` | `INTEGER` | `NOT NULL CHECK (qty >= 1)` |
| `unit_price` | `BIGINT` | `NOT NULL CHECK (unit_price > 0)` (salinan `packages.price` saat pesan) |
| `total` | `BIGINT` | `NOT NULL CHECK (total = qty * unit_price)` (dihitung di server) |
| `is_anonymous` | `BOOLEAN` | `NOT NULL DEFAULT FALSE` |
| `recipient_message` | `TEXT` | `NULL` (maks 280 karakter, dimoderasi sebelum diteruskan) |
| `recipient_message_status` | `TEXT` | `NOT NULL DEFAULT 'NONE' CHECK (recipient_message_status IN ('NONE','PENDING_MODERATION','APPROVED','REJECTED'))` |
| `idempotency_key` | `TEXT` | `NOT NULL` (`UNIQUE (user_id, idempotency_key)`) |
| `status` | `TEXT` | `NOT NULL DEFAULT 'PENDING' CHECK (status IN ('PENDING','PAID','ALLOCATED','DELIVERED','EXPIRED','REFUNDED'))` |
| `paid_at` | `TIMESTAMPTZ` | `NULL` (dasar hitung SLA 5 hari / 7 hari) |
| `created_at`, `updated_at` | `TIMESTAMPTZ` | `NOT NULL DEFAULT NOW()` |

### 3.9 `payments`
| Kolom | Tipe | Constraint / Keterangan |
| :--- | :--- | :--- |
| `id` | `UUID` | `PRIMARY KEY DEFAULT gen_random_uuid()` |
| `order_id` | `UUID` | `NOT NULL REFERENCES orders(id)` |
| `gateway_ref` | `TEXT` | `NOT NULL UNIQUE` |
| `method` | `TEXT` | `NOT NULL DEFAULT 'QRIS' CHECK (method IN ('QRIS','VA'))` |
| `unique_code` | `INTEGER` | `NOT NULL DEFAULT 0 CHECK (unique_code BETWEEN 0 AND 999)` |
| `amount` | `BIGINT` | `NOT NULL CHECK (amount > 0)` (**`order.total + unique_code`**, contoh `Rp60.000 + Rp137 = Rp60.137`) |
| `mdr_fee` | `BIGINT` | `NOT NULL DEFAULT 0 CHECK (mdr_fee >= 0)` (biaya MDR QRIS dalam integer Rupiah) |
| `qr_string` | `TEXT` | `NULL` (payload EMVCo QRIS Dinamis hasil konversi `crates/payment::emvco`) |
| `status` | `TEXT` | `NOT NULL DEFAULT 'PENDING' CHECK (status IN ('PENDING','PAID','EXPIRED','LATE_REVIEW','FAILED'))` |
| `confirmation_source` | `TEXT` | `NULL CHECK (confirmation_source IN ('AUTO_RELAY','AUTO_WEBHOOK','AUTO_RECONCILE','MANUAL_MANAGER'))` *(migrasi aditif `T2.2`)* |
| `customer_reported_paid_at` | `TIMESTAMPTZ` | `NULL` (diisi tombol *"Saya Sudah Bayar, Bantu Cek"* — **tidak pernah** menyetel `PAID`; migrasi aditif `T2.2`) |
| `rrn` | `TEXT` | `NULL` (Retrieval Reference Number / nomor referensi mutasi dari bank/QRIS) |
| `expired_at` | `TIMESTAMPTZ` | `NOT NULL` (`created_at + 15 minutes`) |
| `paid_at` | `TIMESTAMPTZ` | `NULL` |
| `created_at`, `updated_at` | `TIMESTAMPTZ` | `NOT NULL DEFAULT NOW()` |

> **Partial Unique Index Wajib**:
> ```sql
> CREATE UNIQUE INDEX uq_payments_pending_amount
>   ON payments (amount)
>   WHERE status = 'PENDING';
> ```
> Ditambah indeks `idx_payments_amount_created_at ON payments (amount, created_at DESC)` untuk menegakkan cooldown 24 jam agar nominal+kode unik yang sama tidak dipakai ulang dalam 24 jam.

### 3.10 `payment_events`
| Kolom | Tipe | Constraint / Keterangan |
| :--- | :--- | :--- |
| `id` | `UUID` | `PRIMARY KEY DEFAULT gen_random_uuid()` |
| `payment_id` | `UUID` | `NULL REFERENCES payments(id)` (`NULL` jika mutasi tidak cocok / orphan untuk antrean tinjau) |
| `event_key` | `TEXT` | `NOT NULL UNIQUE` (idempotensi webhook) |
| `event_type` | `TEXT` | `NOT NULL` (`WEBHOOK`, `RELAY`, `RECONCILE`, `MANUAL_VERIFY`) |
| `payload` | `JSONB` | `NOT NULL` |
| `processing_status` | `TEXT` | `NOT NULL DEFAULT 'PROCESSED' CHECK (processing_status IN ('PROCESSED','DUPLICATE','AMOUNT_MISMATCH','LATE_REVIEW','UNMATCHED'))` |
| `resolved_at` | `TIMESTAMPTZ` | `NULL` (diisi saat Manager/Admin menyelesaikan `UNMATCHED`/`AMOUNT_MISMATCH`/`LATE_REVIEW`; migrasi aditif `T2.2`) |
| `resolved_by` | `UUID` | `NULL REFERENCES users(id)` |
| `resolution_note` | `TEXT` | `NULL` |
| `received_at` | `TIMESTAMPTZ` | `NOT NULL DEFAULT NOW()` |

### 3.11 `distributions`
| Kolom | Tipe | Constraint / Keterangan |
| :--- | :--- | :--- |
| `id` | `UUID` | `PRIMARY KEY DEFAULT gen_random_uuid()` |
| `ward_id` | `UUID` | `NOT NULL REFERENCES wards(id)` |
| `courier_id` | `UUID` | `NOT NULL REFERENCES users(id)` |
| `scheduled_at` | `TIMESTAMPTZ` | `NOT NULL` |
| `status` | `TEXT` | `NOT NULL DEFAULT 'SCHEDULED' CHECK (status IN ('SCHEDULED','IN_TRANSIT','HANDED_OVER','VERIFIED','REJECTED','CANCELLED'))` |
| `delivered_at` | `TIMESTAMPTZ` | `NULL` |
| `notes` | `TEXT` | `NULL` |
| `created_by` | `UUID` | `NOT NULL REFERENCES users(id)` |
| `created_at`, `updated_at` | `TIMESTAMPTZ` | `NOT NULL DEFAULT NOW()` |

### 3.12 `allocations`
| Kolom | Tipe | Constraint / Keterangan |
| :--- | :--- | :--- |
| `id` | `UUID` | `PRIMARY KEY DEFAULT gen_random_uuid()` |
| `order_id` | `UUID` | `NOT NULL REFERENCES orders(id)` |
| `distribution_id` | `UUID` | `NOT NULL REFERENCES distributions(id)` |
| `qty` | `INTEGER` | `NOT NULL CHECK (qty >= 1)` |
| `delivered_qty` | `INTEGER` | `NOT NULL DEFAULT 0 CHECK (delivered_qty >= 0 AND delivered_qty <= qty)` |
| `created_at`, `updated_at` | `TIMESTAMPTZ` | `NOT NULL DEFAULT NOW()` |
| *Constraint* | `UNIQUE (order_id, distribution_id)` | Satu pesanan tidak dialokasikan ganda ke pengantaran yang sama |

### 3.13 `delivery_proofs`
| Kolom | Tipe | Constraint / Keterangan |
| :--- | :--- | :--- |
| `id` | `UUID` | `PRIMARY KEY DEFAULT gen_random_uuid()` |
| `distribution_id` | `UUID` | `NOT NULL REFERENCES distributions(id)` |
| `client_uuid` | `UUID` | `NOT NULL UNIQUE` (idempotensi sinkronisasi offline Android) |
| `uploaded_by` | `UUID` | `NOT NULL REFERENCES users(id)` |
| `photo_key` | `TEXT` | `NOT NULL` (object key di bucket S3 privat, bukan URL publik) |
| `qty` | `INTEGER` | `NOT NULL CHECK (qty >= 1)` |
| `received_by` | `TEXT` | `NOT NULL` (nama petugas bangsal penerima, **bukan** nama pasien) |
| `captured_at` | `TIMESTAMPTZ` | `NOT NULL` |
| `status` | `TEXT` | `NOT NULL DEFAULT 'PENDING' CHECK (status IN ('PENDING','VERIFIED','REJECTED'))` |
| `reject_reason` | `TEXT` | `NULL` |
| `verified_by` | `UUID` | `NULL REFERENCES users(id)` (wajib `verified_by != uploaded_by`) |
| `verified_at` | `TIMESTAMPTZ` | `NULL` |
| `created_at` | `TIMESTAMPTZ` | `NOT NULL DEFAULT NOW()` |

### 3.14 `refunds`
| Kolom | Tipe | Constraint / Keterangan |
| :--- | :--- | :--- |
| `id` | `UUID` | `PRIMARY KEY DEFAULT gen_random_uuid()` |
| `order_id` | `UUID` | `NOT NULL REFERENCES orders(id)` |
| `payment_id` | `UUID` | `NOT NULL REFERENCES payments(id)` |
| `qty` | `INTEGER` | `NOT NULL CHECK (qty >= 1)` (hanya qty yang belum diserahkan) |
| `amount` | `BIGINT` | `NOT NULL CHECK (amount > 0)` (maksimal sebesar `payments.amount`) |
| `reason` | `TEXT` | `NOT NULL` |
| `status` | `TEXT` | `NOT NULL DEFAULT 'REQUESTED' CHECK (status IN ('REQUESTED','APPROVED','REJECTED','COMPLETED'))` |
| `requested_by` | `UUID` | `NOT NULL REFERENCES users(id)` |
| `approved_by` | `UUID` | `NULL REFERENCES users(id)` |
| `transfer_proof_key` | `TEXT` | `NULL` (bukti transfer manual di S3 privat) |
| `approved_at` | `TIMESTAMPTZ` | `NULL` |
| `completed_at` | `TIMESTAMPTZ` | `NULL` |
| `created_at`, `updated_at` | `TIMESTAMPTZ` | `NOT NULL DEFAULT NOW()` |

### 3.15 `expenses`
| Kolom | Tipe | Constraint / Keterangan |
| :--- | :--- | :--- |
| `id` | `UUID` | `PRIMARY KEY DEFAULT gen_random_uuid()` |
| `program_id` | `UUID` | `NOT NULL REFERENCES programs(id)` |
| `category` | `TEXT` | `NOT NULL` (mis. `AIR_MINERAL`, `TRANSPORT`, `OPERASIONAL`, `MDR`) |
| `description` | `TEXT` | `NOT NULL DEFAULT ''` |
| `amount` | `BIGINT` | `NOT NULL CHECK (amount > 0)` |
| `receipt_key` | `TEXT` | `NULL` (key S3 privat) |
| `spent_at` | `TIMESTAMPTZ` | `NOT NULL` |
| `created_by` | `UUID` | `NOT NULL REFERENCES users(id)` |
| `created_at` | `TIMESTAMPTZ` | `NOT NULL DEFAULT NOW()` |

### 3.16 `device_tokens`
| Kolom | Tipe | Constraint / Keterangan |
| :--- | :--- | :--- |
| `id` | `UUID` | `PRIMARY KEY DEFAULT gen_random_uuid()` |
| `user_id` | `UUID` | `NOT NULL REFERENCES users(id) ON DELETE CASCADE` |
| `token` | `TEXT` | `NOT NULL UNIQUE` |
| `platform` | `TEXT` | `NOT NULL DEFAULT 'android' CHECK (platform IN ('android','web'))` |
| `created_at`, `updated_at` | `TIMESTAMPTZ` | `NOT NULL DEFAULT NOW()` |

### 3.17 `audit_logs` (Append-Only)
| Kolom | Tipe | Constraint / Keterangan |
| :--- | :--- | :--- |
| `id` | `UUID` | `PRIMARY KEY DEFAULT gen_random_uuid()` |
| `actor_id` | `UUID` | `NULL REFERENCES users(id)` (`NULL` = sistem/worker/webhook) |
| `action` | `TEXT` | `NOT NULL` (mis. `PAYMENT_PAID`, `ALLOCATION_CREATED`, `PROOF_VERIFIED`, `REFUND_APPROVED`) |
| `entity` | `TEXT` | `NOT NULL` (nama tabel) |
| `entity_id` | `UUID` | `NOT NULL` |
| `before` | `JSONB` | `NULL` |
| `after` | `JSONB` | `NULL` |
| `created_at` | `TIMESTAMPTZ` | `NOT NULL DEFAULT NOW()` |

### 3.18 `order_items` (Multi-Paket & Snapshot HPP)
| Kolom | Tipe | Constraint / Keterangan |
| :--- | :--- | :--- |
| `id` | `UUID` | `PRIMARY KEY DEFAULT gen_random_uuid()` |
| `order_id` | `UUID` | `NOT NULL REFERENCES orders(id) ON DELETE CASCADE` |
| `package_id` | `UUID` | `NULL REFERENCES packages(id)` (`NULL` jika berasal dari `custom_requests`) |
| `item_name` | `TEXT` | `NOT NULL` (salinan nama paket/permintaan saat pesan) |
| `qty` | `INTEGER` | `NOT NULL CHECK (qty >= 1)` |
| `unit_price` | `BIGINT` | `NOT NULL CHECK (unit_price > 0)` (snapshot harga jual) |
| `unit_cost_price` | `BIGINT` | `NOT NULL DEFAULT 0 CHECK (unit_cost_price >= 0)` (snapshot modal/HPP saat pesan agar margin historis akurat) |
| `subtotal` | `BIGINT` | `NOT NULL CHECK (subtotal = qty * unit_price)` |
| `created_at` | `TIMESTAMPTZ` | `NOT NULL DEFAULT NOW()` |

### 3.19 `custom_requests` (Permintaan Khusus & Penawaran — Board 6 & 9)
| Kolom | Tipe | Constraint / Keterangan |
| :--- | :--- | :--- |
| `id` | `UUID` | `PRIMARY KEY DEFAULT gen_random_uuid()` |
| `code` | `TEXT` | `NOT NULL UNIQUE` (format `REQ-YYMMDD-XXXX`) |
| `user_id` | `UUID` | `NOT NULL REFERENCES users(id)` |
| `description` | `TEXT` | `NOT NULL` (*"Apa yang ingin dikirim?"*) |
| `qty` | `INTEGER` | `NOT NULL CHECK (qty >= 1)` |
| `hospital_id` | `UUID` | `NULL REFERENCES hospitals(id)` |
| `ward_note` | `TEXT` | `NOT NULL` (*"Rumah sakit dan bangsal"*) |
| `requested_delivery_date` | `DATE` | `NOT NULL` (*"Tanggal antar"*) |
| `quoted_package_price` | `BIGINT` | `NULL CHECK (quoted_package_price IS NULL OR quoted_package_price > 0)` |
| `quoted_delivery_fee` | `BIGINT` | `NULL CHECK (quoted_delivery_fee IS NULL OR quoted_delivery_fee >= 0)` |
| `quoted_cost_price` | `BIGINT` | `NULL CHECK (quoted_cost_price IS NULL OR quoted_cost_price >= 0)` (estimasi HPP untuk margin) |
| `quoted_total` | `BIGINT` | `NULL CHECK (quoted_total IS NULL OR quoted_total > 0)` |
| `quote_expires_at` | `TIMESTAMPTZ` | `NULL` (*"Berlaku sampai"*) |
| `status` | `TEXT` | `NOT NULL DEFAULT 'NEW' CHECK (status IN ('NEW','QUOTED','APPROVED','REJECTED','EXPIRED'))` |
| `reject_reason` | `TEXT` | `NULL` |
| `quoted_by` | `UUID` | `NULL REFERENCES users(id)` |
| `linked_order_id` | `UUID` | `NULL REFERENCES orders(id)` (terisi otomatis saat Nasabah menyetujui penawaran) |
| `created_at`, `updated_at` | `TIMESTAMPTZ` | `NOT NULL DEFAULT NOW()` |

### 3.20 `financial_transactions` (Append-Only Ledger / History Transaksi & Modal Kerja)
| Kolom | Tipe | Constraint / Keterangan |
| :--- | :--- | :--- |
| `id` | `UUID` | `PRIMARY KEY DEFAULT gen_random_uuid()` |
| `tx_code` | `TEXT` | `NOT NULL UNIQUE` (format `TX-YYMMDD-XXXXXX`) |
| `direction` | `TEXT` | `NOT NULL CHECK (direction IN ('IN','OUT'))` |
| `tx_type` | `TEXT` | `NOT NULL CHECK (tx_type IN ('REVENUE_ORDER','MDR_FEE','REFUND_OUT','EXPENSE_OUT','CAPITAL_IN','CAPITAL_OUT'))` |
| `amount` | `BIGINT` | `NOT NULL CHECK (amount > 0)` (integer `Rupiah(i64)`) |
| `program_id` | `UUID` | `NULL REFERENCES programs(id)` |
| `reference_type` | `TEXT` | `NOT NULL` (`'payment'`, `'refund'`, `'expense'`, `'capital'`) |
| `reference_id` | `UUID` | `NULL` |
| `description` | `TEXT` | `NOT NULL` |
| `proof_key` | `TEXT` | `NULL` (object key S3 privat untuk bukti modal/struk) |
| `occurred_at` | `TIMESTAMPTZ` | `NOT NULL` (UTC, ditampilkan WITA) |
| `created_by` | `UUID` | `NULL REFERENCES users(id)` (`NULL` = sistem/webhook) |
| `created_at` | `TIMESTAMPTZ` | `NOT NULL DEFAULT NOW()` |

## 4. Indeks Utama Wajib
```sql
CREATE INDEX idx_orders_status_hospital_created ON orders (status, hospital_id, created_at ASC);
CREATE INDEX idx_orders_user_created ON orders (user_id, created_at DESC);
CREATE INDEX idx_order_items_order_id ON order_items (order_id);
CREATE INDEX idx_custom_requests_status_created ON custom_requests (status, created_at DESC);
CREATE INDEX idx_custom_requests_user_created ON custom_requests (user_id, created_at DESC);
CREATE INDEX idx_financial_tx_occurred ON financial_transactions (occurred_at DESC, id DESC);
CREATE INDEX idx_financial_tx_type_dir ON financial_transactions (tx_type, direction, occurred_at DESC);
CREATE INDEX idx_distributions_courier_scheduled ON distributions (courier_id, scheduled_at ASC);
CREATE INDEX idx_distributions_ward_scheduled ON distributions (ward_id, scheduled_at ASC);
CREATE INDEX idx_allocations_order_id ON allocations (order_id);
CREATE INDEX idx_allocations_distribution_id ON allocations (distribution_id);
CREATE UNIQUE INDEX uq_payments_pending_amount ON payments (amount) WHERE status = 'PENDING';
CREATE INDEX idx_payments_amount_created ON payments (amount, created_at DESC);
CREATE INDEX idx_audit_logs_entity ON audit_logs (entity, entity_id, created_at DESC);
```

## 5. State Machine & 7 Aturan Bisnis Wajib

### State Machine Pesanan (`orders.status`)
```mermaid
stateDiagram-v2
    [*] --> PENDING
    PENDING --> PAID : Webhook / reconcile valid
    PENDING --> EXPIRED : Lewat 15 menit
    PAID --> ALLOCATED : Seluruh qty terjadwal
    ALLOCATED --> DELIVERED : Seluruh qty terverifikasi
    ALLOCATED --> PAID : Jadwal batal atau serah kurang
    PAID --> REFUNDED : Refund selesai
```

### State Machine Pengantaran (`distributions.status`)
```mermaid
stateDiagram-v2
    [*] --> SCHEDULED
    SCHEDULED --> IN_TRANSIT : Petugas mulai antar
    SCHEDULED --> CANCELLED : Manajer batalkan
    IN_TRANSIT --> HANDED_OVER : Petugas unggah bukti
    HANDED_OVER --> VERIFIED : Manajer setujui bukti
    HANDED_OVER --> REJECTED : Manajer tolak bukti
    REJECTED --> HANDED_OVER : Petugas unggah ulang bukti
```

### 7 Invariant Bisnis Wajib (Ditegakkan di `crates/services` & `crates/db`)
1. **Locking Alokasi**: Total alokasi aktif (dari distribusi non-`CANCELLED`) per pesanan ≤ `orders.qty`. Wajib kunci baris pesanan dengan `SELECT ... FROM orders WHERE id = ANY($1) ORDER BY id ASC FOR UPDATE`.
2. **Kuota Harian RS**: Total `allocations.qty` pada semua distribusi non-`CANCELLED` di suatu RS pada tanggal WITA yang sama ≤ `hospitals.daily_quota`.
3. **Pesanan "Di Mana Saja"**: Pesanan dengan `orders.hospital_id IS NULL` mendapat penetapan `hospital_id` saat dialokasikan ke bangsal RS tertentu (atau tetap bisa dialokasikan lintas RS sesuai bangsal tujuan; jika 100% ke 1 RS, `hospital_id` diperbarui).
4. **Kedaluwarsa 15 Menit**: `payments.expired_at = created_at + 15 menit`. Worker mengubah status `PENDING → EXPIRED` setelah lewat batas.
5. **Bayar Terlambat (Post-EXPIRED)**: Jika konfirmasi pembayaran valid masuk setelah `EXPIRED`, tandai `payments.status = 'LATE_REVIEW'` dan masukkan ke menu **Kendala** Dashboard Manager untuk ditinjau (dipenuhi manual atau diajukan refund).
6. **SLA Penyaluran**: Pesanan `PAID`/`ALLOCATED` dengan `NOW() - paid_at > 5 days` memicu peringatan kuning; `> 7 days` memicu eskalasi merah ke Admin.
7. **Refund Parsial**: Refund hanya dihitung untuk `qty` yang belum diserahkan (`orders.qty - total_verified_delivered_qty`), nilainya ≤ `payments.amount`, diajukan oleh Manajer dan disetujui + diunggah bukti transfer manual oleh Admin.
