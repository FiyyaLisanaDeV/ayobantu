//! OpenAPI 3.1 schema generation (`utoipa::OpenApi`) for AyoBantu REST API (`/api/v1`).

use utoipa::OpenApi;

use ayobantu_domain::{
    ApiErrorCode, ApiErrorResponse, MessageModerationStatus, OrderStatus, PaymentStatus, Rupiah,
};

use crate::home::{
    CreateStorySlideRequest, HomeResponse, ProgramCard, PublicStatsResponse,
    StorySlideListResponse, StorySlideResponse, UpdateStorySlideRequest,
};
use crate::hospitals::{
    AdminHospitalListResponse, CreateHospitalRequest, CreateWardRequest, HospitalResponse,
    PublicHospitalItem, PublicHospitalListResponse, UpdateHospitalRequest, UpdateWardRequest,
    WardListResponse, WardResponse,
};
use crate::orders::{
    CreateOrderRequest, OrderDetailResponse, OrderItemResponse, OrderListResponse, OrderResponse,
};
use crate::payments::{
    CreatePaymentResponse, PaymentStatusResponse, PaymentStreamEvent, ReportPaidResponse,
};
use crate::programs::{
    AdminProgramListResponse, CreatePackageRequest, CreateProgramRequest, PackageListResponse,
    PackageResponse, ProgramResponse, PublicPackageItem, PublicProgramDetailResponse,
    PublicStorySlideItem, UpdatePackageRequest, UpdateProgramRequest,
};
use crate::webhooks::{QrisWebhookResponse, RelayHeartbeatRequest, RelayHeartbeatResponse};

/// Central OpenAPI specification for AyoBantu REST API.
#[derive(OpenApi)]
#[openapi(
    info(
        title = "AyoBantu · BantuJaga API",
        version = "0.1.0",
        description = "Kontrak REST API untuk platform jual-beli paket air mineral penjaga pasien RSUD."
    ),
    paths(
        crate::hospitals::list_public_hospitals,
        crate::hospitals::admin_list_hospitals,
        crate::hospitals::admin_get_hospital,
        crate::hospitals::admin_create_hospital,
        crate::hospitals::admin_update_hospital,
        crate::hospitals::admin_delete_hospital,
        crate::hospitals::admin_list_wards,
        crate::hospitals::admin_get_ward,
        crate::hospitals::admin_create_ward,
        crate::hospitals::admin_update_ward,
        crate::hospitals::admin_delete_ward,
        crate::programs::get_public_program,
        crate::programs::admin_list_programs,
        crate::programs::admin_get_program,
        crate::programs::admin_create_program,
        crate::programs::admin_update_program,
        crate::programs::admin_delete_program,
        crate::programs::admin_list_packages,
        crate::programs::admin_get_package,
        crate::programs::admin_create_package,
        crate::programs::admin_update_package,
        crate::programs::admin_delete_package,
        crate::home::get_public_home,
        crate::home::get_public_stats,
        crate::home::admin_list_slides,
        crate::home::admin_get_slide,
        crate::home::admin_create_slide,
        crate::home::admin_update_slide,
        crate::home::admin_delete_slide,
        crate::orders::create_order,
        crate::orders::list_orders,
        crate::orders::get_order,
        crate::payments::create_order_payment,
        crate::payments::get_order_payment_status,
        crate::payments::download_order_qr_png,
        crate::payments::report_order_payment_paid,
        crate::payments::payment_events_sse,
        crate::webhooks::qris_webhook,
        crate::webhooks::qris_relay_heartbeat,
    ),
    components(schemas(
        ApiErrorCode,
        ApiErrorResponse,
        OrderStatus,
        PaymentStatus,
        MessageModerationStatus,
        Rupiah,
        PublicHospitalItem,
        PublicHospitalListResponse,
        HospitalResponse,
        AdminHospitalListResponse,
        CreateHospitalRequest,
        UpdateHospitalRequest,
        WardResponse,
        WardListResponse,
        CreateWardRequest,
        UpdateWardRequest,
        PublicStorySlideItem,
        PublicPackageItem,
        ProgramResponse,
        PublicProgramDetailResponse,
        AdminProgramListResponse,
        CreateProgramRequest,
        UpdateProgramRequest,
        PackageResponse,
        PackageListResponse,
        CreatePackageRequest,
        UpdatePackageRequest,
        ProgramCard,
        PublicStatsResponse,
        HomeResponse,
        StorySlideResponse,
        StorySlideListResponse,
        CreateStorySlideRequest,
        UpdateStorySlideRequest,
        CreateOrderRequest,
        OrderItemResponse,
        OrderResponse,
        OrderDetailResponse,
        OrderListResponse,
        CreatePaymentResponse,
        PaymentStatusResponse,
        ReportPaidResponse,
        PaymentStreamEvent,
        QrisWebhookResponse,
        RelayHeartbeatRequest,
        RelayHeartbeatResponse,
    ))
)]
pub struct ApiDoc;

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn export_openapi_yaml_and_check_anti_pub() {
        let spec = ApiDoc::openapi();
        let Ok(content) = serde_json::to_string_pretty(&spec) else {
            panic!("serialize openapi spec");
        };
        let lower = content.to_ascii_lowercase();
        for forbidden in [
            concat!("don", "asi"),
            concat!("sum", "bangan"),
            concat!("berdon", "asi"),
            concat!("nominal ", "bebas"),
        ] {
            assert!(
                !lower.contains(forbidden),
                "forbidden anti-PUB term found in OpenAPI spec: {forbidden}"
            );
        }

        let out_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/api/openapi.yaml");
        if let Some(parent) = out_path.parent()
            && let Err(err) = std::fs::create_dir_all(parent)
        {
            panic!("create docs/api directory: {err}");
        }
        if let Err(err) = std::fs::write(&out_path, format!("{content}\n")) {
            panic!("write openapi.yaml: {err}");
        }
    }
}
