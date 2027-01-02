//! `ayobantu-payment`: Sistem QRIS Sendiri AyoBantu (`T2.2`).
//!
//! Mencakup:
//! - [`emvco`]: Engine EMVCo Static-to-Dynamic QRIS + CRC-16/CCITT-FALSE & strategi kode unik (`Add` default `+Rp1–999`).
//! - [`notification_matcher`]: Parser anti-spoofing 7 aplikasi merchant QRIS resmi Indonesia.
//! - [`hmac`]: Verifikasi signature HMAC-SHA256 *constant-time* (`subtle`) + replay window ±300 detik.
//! - [`gateway`]: Trait [`PaymentGateway`], [`OwnQrisGateway`], & [`MockQrisGateway`].
//! - [`allocator`]: Alokator kode unik `+Rp1–999` dengan cooldown 24 jam & retry collision `23505` (maks 10×).

pub mod allocator;
pub mod emvco;
pub mod error;
pub mod gateway;
pub mod hmac;
pub mod notification_matcher;
pub mod qr_render;

pub use allocator::{
    AllocatePaymentParams, DEFAULT_COOLDOWN_HOURS, DEFAULT_MAX_COLLISION_RETRIES,
    PaymentAllocationStore, UniqueCodeAllocator, UniqueCodeAllocatorConfig,
};
pub use emvco::{
    DEFAULT_UNIQUE_CODE_MAX, DEFAULT_UNIQUE_CODE_MIN, DynamicQrisRequest, DynamicQrisResult,
    ParsedQris, QRIS_MAX_AMOUNT_IDR, QRIS_MIN_AMOUNT_IDR, SAMPLE_STATIC_QRIS, TlvField,
    UniqueCodeAllocation, UniqueCodeStrategy, allocate_unique_code_in_memory,
    convert_static_to_dynamic, crc16_ccitt_false, format_crc16_hex, parse_and_validate_qris,
    parse_tlv, serialize_tlv,
};
pub use error::PaymentError;
pub use gateway::{
    ChargeResponse, ConfirmationSource, CreateChargeRequest, GatewayPaymentStatus,
    GatewayStatusResponse, MockQrisGateway, OwnQrisConfig, OwnQrisGateway, PaymentGateway,
    VerifiedWebhookEvent, WebhookEventPayload,
};
pub use hmac::{
    DEFAULT_WEBHOOK_TOLERANCE_SECONDS, WebhookHeaders, compute_webhook_signature,
    verify_webhook_signature,
};
pub use notification_matcher::{
    MERCHANT_QRIS_APPS, MerchantQrisAppInfo, NEGATIVE_KEYWORDS, POSITIVE_KEYWORDS,
    ParsedMerchantNotification, RawMerchantNotification, extract_rupiah_amount_from_text,
    get_merchant_app_label, is_official_merchant_package, parse_merchant_payment_notification,
};
pub use qr_render::{
    DEFAULT_QR_PNG_MIN_SIZE_PX, DEFAULT_QR_QUIET_ZONE_MODULES, DEFAULT_QR_SVG_SIZE_PX,
    PNG_MAGIC_BYTES, render_qr_png, render_qr_png_with_min_size, render_qr_svg,
};
