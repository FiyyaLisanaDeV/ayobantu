-- AyoBantu: BantuJaga — Initial PostgreSQL 16 Schema (20 Tables)
-- Source of truth: docs/02-database-erd.md (§3 & §4)

CREATE EXTENSION IF NOT EXISTS pgcrypto;

-- 3.1 users
CREATE TABLE users (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    google_sub TEXT UNIQUE,
    email TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    phone TEXT,
    role TEXT NOT NULL DEFAULT 'customer' CHECK (role IN ('customer','courier','manager','admin')),
    totp_secret_encrypted TEXT,
    totp_enabled_at TIMESTAMPTZ,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    deleted_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 3.2 programs
CREATE TABLE programs (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    parent_id UUID REFERENCES programs(id),
    name TEXT NOT NULL,
    slug TEXT NOT NULL UNIQUE,
    summary TEXT NOT NULL DEFAULT '',
    description TEXT NOT NULL DEFAULT '',
    cover_url TEXT,
    sort_order INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft','coming_soon','active','closed')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 3.3 packages
CREATE TABLE packages (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    program_id UUID NOT NULL REFERENCES programs(id),
    name TEXT NOT NULL,
    contents TEXT NOT NULL,
    price BIGINT NOT NULL CHECK (price > 0),
    cost_price BIGINT NOT NULL DEFAULT 0 CHECK (cost_price >= 0),
    daily_stock INTEGER CHECK (daily_stock IS NULL OR daily_stock >= 0),
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 3.4 story_slides
CREATE TABLE story_slides (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    program_id UUID REFERENCES programs(id),
    title TEXT NOT NULL,
    body TEXT NOT NULL DEFAULT '',
    image_url TEXT,
    sort_order INTEGER NOT NULL DEFAULT 0,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 3.5 hospitals
CREATE TABLE hospitals (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name TEXT NOT NULL,
    city TEXT NOT NULL,
    address TEXT NOT NULL DEFAULT '',
    daily_quota INTEGER NOT NULL CHECK (daily_quota >= 0),
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 3.6 wards
CREATE TABLE wards (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    hospital_id UUID NOT NULL REFERENCES hospitals(id),
    name TEXT NOT NULL,
    capacity INTEGER NOT NULL DEFAULT 0 CHECK (capacity >= 0),
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 3.7 user_hospitals
CREATE TABLE user_hospitals (
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    hospital_id UUID NOT NULL REFERENCES hospitals(id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (user_id, hospital_id)
);

-- 3.8 orders
CREATE TABLE orders (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code TEXT NOT NULL UNIQUE,
    user_id UUID NOT NULL REFERENCES users(id),
    package_id UUID NOT NULL REFERENCES packages(id),
    hospital_id UUID REFERENCES hospitals(id),
    qty INTEGER NOT NULL CHECK (qty >= 1),
    unit_price BIGINT NOT NULL CHECK (unit_price > 0),
    total BIGINT NOT NULL CHECK (total = qty * unit_price),
    is_anonymous BOOLEAN NOT NULL DEFAULT FALSE,
    recipient_message TEXT,
    recipient_message_status TEXT NOT NULL DEFAULT 'NONE'
        CHECK (recipient_message_status IN ('NONE','PENDING_MODERATION','APPROVED','REJECTED')),
    idempotency_key TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'PENDING'
        CHECK (status IN ('PENDING','PAID','ALLOCATED','DELIVERED','EXPIRED','REFUNDED')),
    paid_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (user_id, idempotency_key)
);

-- 3.9 payments
CREATE TABLE payments (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    order_id UUID NOT NULL REFERENCES orders(id),
    gateway_ref TEXT NOT NULL UNIQUE,
    method TEXT NOT NULL DEFAULT 'QRIS' CHECK (method IN ('QRIS','VA')),
    unique_code INTEGER NOT NULL DEFAULT 0 CHECK (unique_code BETWEEN 0 AND 999),
    amount BIGINT NOT NULL CHECK (amount > 0),
    mdr_fee BIGINT NOT NULL DEFAULT 0 CHECK (mdr_fee >= 0),
    qr_string TEXT,
    status TEXT NOT NULL DEFAULT 'PENDING'
        CHECK (status IN ('PENDING','PAID','EXPIRED','LATE_REVIEW','FAILED')),
    rrn TEXT,
    expired_at TIMESTAMPTZ NOT NULL,
    paid_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 3.10 payment_events
CREATE TABLE payment_events (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    payment_id UUID REFERENCES payments(id),
    event_key TEXT NOT NULL UNIQUE,
    event_type TEXT NOT NULL,
    payload JSONB NOT NULL,
    processing_status TEXT NOT NULL DEFAULT 'PROCESSED'
        CHECK (processing_status IN ('PROCESSED','DUPLICATE','AMOUNT_MISMATCH','LATE_REVIEW','UNMATCHED')),
    received_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 3.11 distributions
CREATE TABLE distributions (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    ward_id UUID NOT NULL REFERENCES wards(id),
    courier_id UUID NOT NULL REFERENCES users(id),
    scheduled_at TIMESTAMPTZ NOT NULL,
    status TEXT NOT NULL DEFAULT 'SCHEDULED'
        CHECK (status IN ('SCHEDULED','IN_TRANSIT','HANDED_OVER','VERIFIED','REJECTED','CANCELLED')),
    delivered_at TIMESTAMPTZ,
    notes TEXT,
    created_by UUID NOT NULL REFERENCES users(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 3.12 allocations
CREATE TABLE allocations (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    order_id UUID NOT NULL REFERENCES orders(id),
    distribution_id UUID NOT NULL REFERENCES distributions(id),
    qty INTEGER NOT NULL CHECK (qty >= 1),
    delivered_qty INTEGER NOT NULL DEFAULT 0 CHECK (delivered_qty >= 0 AND delivered_qty <= qty),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (order_id, distribution_id)
);

-- 3.13 delivery_proofs
CREATE TABLE delivery_proofs (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    distribution_id UUID NOT NULL REFERENCES distributions(id),
    client_uuid UUID NOT NULL UNIQUE,
    uploaded_by UUID NOT NULL REFERENCES users(id),
    photo_key TEXT NOT NULL,
    qty INTEGER NOT NULL CHECK (qty >= 1),
    received_by TEXT NOT NULL,
    captured_at TIMESTAMPTZ NOT NULL,
    status TEXT NOT NULL DEFAULT 'PENDING' CHECK (status IN ('PENDING','VERIFIED','REJECTED')),
    reject_reason TEXT,
    verified_by UUID REFERENCES users(id),
    verified_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CHECK (verified_by IS NULL OR verified_by <> uploaded_by)
);

-- 3.14 refunds
CREATE TABLE refunds (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    order_id UUID NOT NULL REFERENCES orders(id),
    payment_id UUID NOT NULL REFERENCES payments(id),
    qty INTEGER NOT NULL CHECK (qty >= 1),
    amount BIGINT NOT NULL CHECK (amount > 0),
    reason TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'REQUESTED'
        CHECK (status IN ('REQUESTED','APPROVED','REJECTED','COMPLETED')),
    requested_by UUID NOT NULL REFERENCES users(id),
    approved_by UUID REFERENCES users(id),
    transfer_proof_key TEXT,
    approved_at TIMESTAMPTZ,
    completed_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 3.15 expenses
CREATE TABLE expenses (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    program_id UUID NOT NULL REFERENCES programs(id),
    category TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    amount BIGINT NOT NULL CHECK (amount > 0),
    receipt_key TEXT,
    spent_at TIMESTAMPTZ NOT NULL,
    created_by UUID NOT NULL REFERENCES users(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 3.16 device_tokens
CREATE TABLE device_tokens (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token TEXT NOT NULL UNIQUE,
    platform TEXT NOT NULL DEFAULT 'android' CHECK (platform IN ('android','web')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 3.17 audit_logs (append-only)
CREATE TABLE audit_logs (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    actor_id UUID REFERENCES users(id),
    action TEXT NOT NULL,
    entity TEXT NOT NULL,
    entity_id UUID NOT NULL,
    before JSONB,
    after JSONB,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 3.18 order_items (multi-paket & snapshot HPP)
CREATE TABLE order_items (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    order_id UUID NOT NULL REFERENCES orders(id) ON DELETE CASCADE,
    package_id UUID REFERENCES packages(id),
    item_name TEXT NOT NULL,
    qty INTEGER NOT NULL CHECK (qty >= 1),
    unit_price BIGINT NOT NULL CHECK (unit_price > 0),
    unit_cost_price BIGINT NOT NULL DEFAULT 0 CHECK (unit_cost_price >= 0),
    subtotal BIGINT NOT NULL CHECK (subtotal = qty * unit_price),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 3.19 custom_requests (permintaan khusus & penawaran)
CREATE TABLE custom_requests (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code TEXT NOT NULL UNIQUE,
    user_id UUID NOT NULL REFERENCES users(id),
    description TEXT NOT NULL,
    qty INTEGER NOT NULL CHECK (qty >= 1),
    hospital_id UUID REFERENCES hospitals(id),
    ward_note TEXT NOT NULL,
    requested_delivery_date DATE NOT NULL,
    quoted_package_price BIGINT CHECK (quoted_package_price IS NULL OR quoted_package_price > 0),
    quoted_delivery_fee BIGINT CHECK (quoted_delivery_fee IS NULL OR quoted_delivery_fee >= 0),
    quoted_cost_price BIGINT CHECK (quoted_cost_price IS NULL OR quoted_cost_price >= 0),
    quoted_total BIGINT CHECK (quoted_total IS NULL OR quoted_total > 0),
    quote_expires_at TIMESTAMPTZ,
    status TEXT NOT NULL DEFAULT 'NEW'
        CHECK (status IN ('NEW','QUOTED','APPROVED','REJECTED','EXPIRED')),
    reject_reason TEXT,
    quoted_by UUID REFERENCES users(id),
    linked_order_id UUID REFERENCES orders(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 3.20 financial_transactions (append-only ledger)
CREATE TABLE financial_transactions (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tx_code TEXT NOT NULL UNIQUE,
    direction TEXT NOT NULL CHECK (direction IN ('IN','OUT')),
    tx_type TEXT NOT NULL
        CHECK (tx_type IN ('REVENUE_ORDER','MDR_FEE','REFUND_OUT','EXPENSE_OUT','CAPITAL_IN','CAPITAL_OUT')),
    amount BIGINT NOT NULL CHECK (amount > 0),
    program_id UUID REFERENCES programs(id),
    reference_type TEXT NOT NULL,
    reference_id UUID,
    description TEXT NOT NULL,
    proof_key TEXT,
    occurred_at TIMESTAMPTZ NOT NULL,
    created_by UUID REFERENCES users(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- 4. Mandatory Indexes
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
