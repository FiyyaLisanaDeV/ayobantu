-- =============================================================================
-- AyoBantu · BantuJaga — Additive Payment Triage Fields (`T2.2`)
-- Reference: docs/02-database-erd.md §3.9–3.10 & ADR-002
-- =============================================================================

-- 3.9 payments: confirmation source & customer-reported paid timestamp
-- Note: customer_reported_paid_at is informational only and NEVER sets status = 'PAID'.
ALTER TABLE payments
    ADD COLUMN confirmation_source TEXT
        CHECK (confirmation_source IN ('AUTO_RELAY', 'AUTO_WEBHOOK', 'AUTO_RECONCILE', 'MANUAL_MANAGER')),
    ADD COLUMN customer_reported_paid_at TIMESTAMPTZ;

-- 3.10 payment_events: operational triage resolution fields for UNMATCHED/AMOUNT_MISMATCH/LATE_REVIEW
ALTER TABLE payment_events
    ADD COLUMN resolved_at TIMESTAMPTZ,
    ADD COLUMN resolved_by UUID REFERENCES users(id),
    ADD COLUMN resolution_note TEXT;

-- Partial indexes supporting 5-tab /manager/payments & /admin/payments triage queues
CREATE INDEX idx_payments_customer_reported_triage
    ON payments (customer_reported_paid_at DESC)
    WHERE customer_reported_paid_at IS NOT NULL AND status <> 'PAID';

CREATE INDEX idx_payments_late_review_triage
    ON payments (updated_at DESC)
    WHERE status = 'LATE_REVIEW';

CREATE INDEX idx_payment_events_unresolved_triage
    ON payment_events (processing_status, received_at DESC)
    WHERE resolved_at IS NULL
      AND processing_status IN ('UNMATCHED', 'AMOUNT_MISMATCH', 'LATE_REVIEW');

CREATE INDEX idx_payments_order_status
    ON payments (order_id, status);
