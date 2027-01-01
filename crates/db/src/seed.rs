//! Idempotent development seeder (`T0.5`) for RSUD Abunawas Kendari & BantuJaga.
//!
//! Uses deterministic UUIDs and `ON CONFLICT DO NOTHING` so running [`seed_dev_data`]
//! multiple times never creates duplicate rows.

use sqlx::PgPool;

use crate::pool::DbError;

pub const DEV_SEED_SQL: &str = r#"
-- Programs: AyoBantu -> BantuJaga
INSERT INTO programs (id, parent_id, name, slug, summary, description, sort_order, status)
VALUES
    (
        '00000000-0000-4000-8000-000000000101',
        NULL,
        'AyoBantu',
        'ayobantu',
        'Platform jual-beli paket kebutuhan harian untuk diantar ke bangsal RSUD.',
        'AyoBantu memudahkan nasabah membeli paket barang fisik berkualitas dengan harga tetap dan bukti serah transparan.',
        0,
        'active'
    ),
    (
        '00000000-0000-4000-8000-000000000102',
        '00000000-0000-4000-8000-000000000101',
        'BantuJaga',
        'bantujaga',
        'Paket air mineral 3 botol × 1,5 L untuk penjaga pasien di bangsal RSUD.',
        'Beli dan kirim paket air mineral kemasan langsung ke penjaga pasien di RSUD Abunawas Kendari dengan bukti foto serah.',
        1,
        'active'
    )
ON CONFLICT DO NOTHING;

-- Package: Paket Air Penjaga Pasien (Rp30.000, modal Rp19.000, stok harian 50)
INSERT INTO packages (id, program_id, name, contents, price, cost_price, daily_stock, is_active)
VALUES (
    '00000000-0000-4000-8000-000000000201',
    '00000000-0000-4000-8000-000000000102',
    'Paket Air Penjaga Pasien',
    '3 botol × 1,5 L',
    30000,
    19000,
    50,
    TRUE
)
ON CONFLICT DO NOTHING;

-- Story slides (3 beranda slides — bebas kata terlarang anti-PUB)
INSERT INTO story_slides (id, program_id, title, body, sort_order, is_active)
VALUES
    (
        '00000000-0000-4000-8000-000000000301',
        NULL,
        'Temani Penjaga Pasien dengan Air Bersih',
        'Banyak keluarga menunggu di bangsal RSUD semalaman. Pesan paket air mineral 3 botol × 1,5 L untuk diantar langsung.',
        1,
        TRUE
    ),
    (
        '00000000-0000-4000-8000-000000000302',
        '00000000-0000-4000-8000-000000000102',
        'Harga Tetap, Nota Jelas, Tanpa Ribet',
        'Setiap paket seharga Rp30.000 lengkap dengan nota pembayaran resmi dan jaminan refund bila tidak terkirim.',
        2,
        TRUE
    ),
    (
        '00000000-0000-4000-8000-000000000303',
        '00000000-0000-4000-8000-000000000102',
        'Bukti Serah Langsung dari Bangsal',
        'Petugas kami mengantar paket ke RSUD Abunawas Kendari dan mengunggah foto serah terverifikasi tanpa menampilkan wajah pasien.',
        3,
        TRUE
    )
ON CONFLICT DO NOTHING;

-- Pilot hospital: RSUD Abunawas Kendari (daily_quota = 50)
INSERT INTO hospitals (id, name, city, address, daily_quota, is_active)
VALUES (
    '00000000-0000-4000-8000-000000000401',
    'RSUD Abunawas Kendari',
    'Kendari',
    'Jl. Brigjen Z.A. Sugianto No. 39, Kambu, Kota Kendari',
    50,
    TRUE
)
ON CONFLICT DO NOTHING;

-- 3 example wards (OD-02 default)
INSERT INTO wards (id, hospital_id, name, capacity, is_active)
VALUES
    ('00000000-0000-4000-8000-000000000501', '00000000-0000-4000-8000-000000000401', 'Bangsal Mawar', 20, TRUE),
    ('00000000-0000-4000-8000-000000000502', '00000000-0000-4000-8000-000000000401', 'Bangsal Melati', 20, TRUE),
    ('00000000-0000-4000-8000-000000000503', '00000000-0000-4000-8000-000000000401', 'Bangsal Anggrek', 20, TRUE)
ON CONFLICT DO NOTHING;

-- Dev users: admin, manager, courier, customer
INSERT INTO users (id, google_sub, email, name, role, is_active)
VALUES
    ('00000000-0000-4000-8000-000000000601', 'dev-google-admin', 'admin@ayobantu.local', 'Admin AyoBantu', 'admin', TRUE),
    ('00000000-0000-4000-8000-000000000602', 'dev-google-manager', 'manager@ayobantu.local', 'Manajer RSUD Abunawas', 'manager', TRUE),
    ('00000000-0000-4000-8000-000000000603', 'dev-google-courier', 'courier@ayobantu.local', 'Petugas Antar Abunawas', 'courier', TRUE),
    ('00000000-0000-4000-8000-000000000604', 'dev-google-customer', 'customer@ayobantu.local', 'Nasabah Uji', 'customer', TRUE)
ON CONFLICT DO NOTHING;

-- Scope manager & courier to RSUD Abunawas Kendari
INSERT INTO user_hospitals (user_id, hospital_id)
VALUES
    ('00000000-0000-4000-8000-000000000602', '00000000-0000-4000-8000-000000000401'),
    ('00000000-0000-4000-8000-000000000603', '00000000-0000-4000-8000-000000000401')
ON CONFLICT DO NOTHING;
"#;

/// Executes the embedded SQLx migrations in `crates/db/migrations/`.
pub async fn run_migrations(pool: &PgPool) -> Result<(), DbError> {
    sqlx::migrate!("./migrations")
        .run(pool)
        .await
        .map_err(|err| DbError::Postgres(sqlx::Error::Migrate(Box::new(err))))
}

/// Inserts development seed records idempotently using `ON CONFLICT DO NOTHING`.
pub async fn seed_dev_data(pool: &PgPool) -> Result<(), DbError> {
    sqlx::raw_sql(DEV_SEED_SQL).execute(pool).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const INITIAL_MIGRATION_SQL: &str =
        include_str!("../migrations/20270101000001_initial_schema.sql");

    #[test]
    fn initial_migration_defines_all_20_exact_tables() {
        let expected_tables = [
            "users",
            "programs",
            "packages",
            "story_slides",
            "hospitals",
            "wards",
            "user_hospitals",
            "orders",
            "payments",
            "payment_events",
            "distributions",
            "allocations",
            "delivery_proofs",
            "refunds",
            "expenses",
            "device_tokens",
            "audit_logs",
            "order_items",
            "custom_requests",
            "financial_transactions",
        ];

        assert_eq!(expected_tables.len(), 20);
        for table in expected_tables {
            let needle = format!("CREATE TABLE {table} (");
            assert!(
                INITIAL_MIGRATION_SQL.contains(&needle),
                "missing table definition: {table}"
            );
        }

        // Key columns & partial unique index required by docs/02-database-erd.md
        assert!(INITIAL_MIGRATION_SQL.contains("cost_price BIGINT NOT NULL DEFAULT 0"));
        assert!(INITIAL_MIGRATION_SQL.contains("daily_stock INTEGER"));
        assert!(INITIAL_MIGRATION_SQL.contains("mdr_fee BIGINT NOT NULL DEFAULT 0"));
        assert!(INITIAL_MIGRATION_SQL.contains(
            "CREATE UNIQUE INDEX uq_payments_pending_amount ON payments (amount) WHERE status = 'PENDING';"
        ));
    }

    #[test]
    fn dev_seed_contains_expected_records_and_no_forbidden_words() {
        let lower = DEV_SEED_SQL.to_lowercase();
        for forbidden in [
            "donasi",
            "sumbangan",
            "berdonasi",
            "sedekah",
            "nominal bebas",
        ] {
            assert!(
                !lower.contains(forbidden),
                "forbidden anti-PUB word found in seed SQL: {forbidden}"
            );
        }

        for required in [
            "RSUD Abunawas Kendari",
            "BantuJaga",
            "Paket Air Penjaga Pasien",
            "3 botol × 1,5 L",
            "30000",
            "19000",
            "Bangsal Mawar",
            "Bangsal Melati",
            "Bangsal Anggrek",
            "admin@ayobantu.local",
            "manager@ayobantu.local",
            "courier@ayobantu.local",
            "customer@ayobantu.local",
            "ON CONFLICT DO NOTHING",
        ] {
            assert!(
                DEV_SEED_SQL.contains(required),
                "missing required seed value: {required}"
            );
        }
    }
}
