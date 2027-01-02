//! Entrypoint binary for AyoBantu (wires API, Web SSR, and Worker).

mod config;

use std::sync::Arc;

use anyhow::{Context, Result};
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use ayobantu_api::{ApiState, api_router};
use ayobantu_db::{
    DbPools, HospitalRepo, OrderRepo, PackageRepo, PaymentRepo, ProgramRepo, StatsRepo,
    StorySlideRepo, UserRepo, WardRepo, check_pg_health, check_redis_health,
};
use ayobantu_payment::{
    DEFAULT_WEBHOOK_TOLERANCE_SECONDS, MockQrisGateway, OwnQrisConfig, OwnQrisGateway,
    PaymentGateway, UniqueCodeAllocatorConfig,
};
use ayobantu_services::{
    AuthConfig, AuthService, GoogleTokenVerifier, HomeService, HospitalService, JwksGoogleVerifier,
    MockGoogleVerifier, OrderService, PaymentService, PgCustomerPaymentStore, ProgramService,
    RedisAuthStore, RedisPaymentEventSubscriber, RedisWebhookRuntimeStore, WebhookService,
};
use ayobantu_web::{WebState, web_router};
use ayobantu_worker::{PaymentWorker, WorkerConfig};
use serde::Serialize;
use tokio::net::TcpListener;
use tokio::signal;
use tokio::sync::watch;
use tower_http::trace::TraceLayer;
use tracing_subscriber::EnvFilter;

use crate::config::ServerConfig;

#[derive(Clone)]
struct AppState {
    pools: DbPools,
}

#[derive(Debug, Serialize)]
struct HealthResponse {
    status: &'static str,
    service: &'static str,
}

#[derive(Debug, Serialize)]
struct ReadyResponse {
    status: &'static str,
    postgres: &'static str,
    redis: &'static str,
}

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv().ok();

    let cfg = ServerConfig::from_env()?;
    init_tracing(cfg.is_production());

    let pools = DbPools::from_config_lazy(&cfg.infra)
        .context("failed to initialize PostgreSQL/Redis pools")?;

    let auth_cfg = AuthConfig::from_env();
    if cfg.is_production() && auth_cfg.totp_encryption_key.is_none() {
        anyhow::bail!(
            "TOTP_ENCRYPTION_KEY must be a valid 32-byte base64 or 64-char hex key in production"
        );
    }
    if auth_cfg.totp_encryption_key.is_none() {
        tracing::warn!(
            "TOTP_ENCRYPTION_KEY is not set or invalid — 2FA TOTP setup/verify will fail until configured"
        );
    }
    let google_verifier: Arc<dyn GoogleTokenVerifier> = if auth_cfg.google_auth_mock_enabled {
        tracing::warn!("GOOGLE_AUTH_MOCK_ENABLED=true — using MockGoogleVerifier");
        Arc::new(MockGoogleVerifier)
    } else {
        Arc::new(JwksGoogleVerifier::new(
            auth_cfg.google_client_id.clone(),
            auth_cfg.google_jwks_url.clone(),
        ))
    };

    let auth_service = AuthService::new(
        auth_cfg,
        Arc::new(UserRepo::new(pools.pg.clone())),
        Arc::new(RedisAuthStore::new(pools.clone())),
        google_verifier,
    );
    let hospital_service = HospitalService::new(
        Arc::new(HospitalRepo::new(pools.pg.clone())),
        Arc::new(WardRepo::new(pools.pg.clone())),
    );
    let program_service = ProgramService::new(
        Arc::new(ProgramRepo::new(pools.pg.clone())),
        Arc::new(PackageRepo::new(pools.pg.clone())),
    );
    let home_service = HomeService::new(
        Arc::new(StorySlideRepo::new(pools.pg.clone())),
        Arc::new(StatsRepo::new(pools.pg.clone())),
    );
    let order_service = OrderService::new(Arc::new(OrderRepo::new(pools.pg.clone())));
    let (webhook_service, payment_service) = build_payment_and_webhook_services(
        &cfg,
        &pools,
        Arc::new(OrderRepo::new(pools.pg.clone())),
    )?;

    let worker_cfg = WorkerConfig::from_env();
    let (worker_shutdown_tx, worker_shutdown_rx) = watch::channel(false);
    let payment_worker = PaymentWorker::new(pools.pg.clone(), webhook_service.clone(), worker_cfg);
    let worker_handle = tokio::spawn(payment_worker.run(worker_shutdown_rx));

    let state = AppState { pools };
    let health_routes = Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .with_state(state);

    let app = health_routes
        .merge(api_router(ApiState {
            auth: auth_service.clone(),
            hospitals: hospital_service,
            programs: program_service,
            home: home_service.clone(),
            orders: order_service,
            payments: payment_service,
            webhooks: webhook_service,
        }))
        .merge(web_router(WebState {
            auth: auth_service,
            home: home_service,
        }))
        .layer(TraceLayer::new_for_http());

    let addr = cfg.socket_addr()?;
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("failed to bind listener on {addr}"))?;

    tracing::info!(
        env = %cfg.app_env,
        bind = %addr,
        redis_key_prefix = %cfg.infra.redis.key_prefix,
        "ayobantu-server listening"
    );

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("http server error")?;

    let _ = worker_shutdown_tx.send(true);
    if let Err(err) = worker_handle.await {
        tracing::warn!(error = %err, "payment background worker task join error");
    }

    tracing::info!("ayobantu-server stopped gracefully");
    Ok(())
}

fn build_payment_and_webhook_services(
    cfg: &ServerConfig,
    pools: &DbPools,
    orders: Arc<OrderRepo>,
) -> Result<(WebhookService, PaymentService)> {
    let qris_mode = std::env::var("QRIS_MODE").unwrap_or_else(|_| {
        if cfg.is_production() {
            "own_qris".into()
        } else {
            "mock".into()
        }
    });
    let tolerance_seconds = std::env::var("QRIS_WEBHOOK_TOLERANCE_SECONDS")
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .filter(|&v| v >= 0)
        .unwrap_or(DEFAULT_WEBHOOK_TOLERANCE_SECONDS);

    let webhook_secret = std::env::var("QRIS_WEBHOOK_SECRET")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let resolved_secret = match webhook_secret {
        Some(secret) => secret,
        None if cfg.is_production() => {
            anyhow::bail!("QRIS_WEBHOOK_SECRET wajib diisi di lingkungan production");
        }
        None => {
            tracing::warn!(
                "QRIS_WEBHOOK_SECRET tidak diset — memakai fallback lokal untuk development"
            );
            "dev-local-qris-webhook-secret".to_string()
        }
    };

    let static_payload = std::env::var("QRIS_STATIC_PAYLOAD")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let gateway: Arc<dyn PaymentGateway> = if qris_mode.eq_ignore_ascii_case("mock") {
        if cfg.is_production() {
            anyhow::bail!("QRIS_MODE=mock tidak diizinkan di lingkungan production");
        }
        tracing::warn!("QRIS_MODE=mock — memakai MockQrisGateway");
        Arc::new(MockQrisGateway::new(resolved_secret.clone()))
    } else if let Some(static_qris_payload) = static_payload {
        let own = OwnQrisGateway::new(OwnQrisConfig {
            static_qris_payload,
            api_base_url: std::env::var("QRIS_API_BASE_URL").ok(),
            api_key: std::env::var("QRIS_API_KEY").ok(),
            webhook_secret: resolved_secret.clone(),
            webhook_tolerance_seconds: tolerance_seconds,
        })
        .context("failed to initialize OwnQrisGateway")?;
        Arc::new(own)
    } else if cfg.is_production() {
        anyhow::bail!("QRIS_STATIC_PAYLOAD wajib diisi untuk OwnQrisGateway di production");
    } else {
        tracing::warn!(
            "QRIS_STATIC_PAYLOAD tidak diset — fallback ke MockQrisGateway untuk development"
        );
        Arc::new(MockQrisGateway::new(resolved_secret.clone()))
    };

    let payment_repo = PaymentRepo::new(pools.pg.clone());
    let webhook_service = WebhookService::new(
        gateway.clone(),
        resolved_secret,
        tolerance_seconds,
        Arc::new(payment_repo.clone()),
        Arc::new(RedisWebhookRuntimeStore::new(pools.clone())),
    );

    let allocator_cfg = UniqueCodeAllocatorConfig::from_env()
        .context("failed to load QRIS unique code allocator config")?;
    let payment_store = PgCustomerPaymentStore::new(payment_repo, allocator_cfg)
        .context("failed to initialize PgCustomerPaymentStore")?;
    let event_subscriber =
        RedisPaymentEventSubscriber::new(&cfg.infra.redis.redis_url, &cfg.infra.redis.key_prefix)
            .context("failed to initialize RedisPaymentEventSubscriber")?;

    let mdr_bps = std::env::var("QRIS_MDR_BPS")
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .filter(|&v| v >= 0)
        .unwrap_or(0);

    let payment_service = PaymentService::new(
        orders,
        Arc::new(payment_store),
        gateway,
        Arc::new(event_subscriber),
    )
    .with_mdr_bps(mdr_bps);

    Ok((webhook_service, payment_service))
}

async fn healthz() -> (StatusCode, Json<HealthResponse>) {
    (
        StatusCode::OK,
        Json(HealthResponse {
            status: "ok",
            service: "ayobantu-server",
        }),
    )
}

async fn readyz(State(state): State<AppState>) -> (StatusCode, Json<ReadyResponse>) {
    let (pg_res, redis_res) = tokio::join!(
        check_pg_health(&state.pools.pg),
        check_redis_health(&state.pools.redis)
    );

    let pg_ok = match pg_res {
        Ok(()) => true,
        Err(err) => {
            tracing::warn!(error = %err, "postgres readiness check failed");
            false
        }
    };

    let redis_ok = match redis_res {
        Ok(()) => true,
        Err(err) => {
            tracing::warn!(error = %err, "redis readiness check failed");
            false
        }
    };

    let status_code = if pg_ok && redis_ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };

    let status = if pg_ok && redis_ok { "ok" } else { "degraded" };

    (
        status_code,
        Json(ReadyResponse {
            status,
            postgres: if pg_ok { "ok" } else { "error" },
            redis: if redis_ok { "ok" } else { "error" },
        }),
    )
}

fn init_tracing(json_logs: bool) {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,ayobantu=debug,tower_http=debug"));

    if json_logs {
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .json()
            .init();
    } else {
        tracing_subscriber::fmt().with_env_filter(filter).init();
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(err) = signal::ctrl_c().await {
            tracing::error!(error = %err, "failed to install Ctrl+C handler");
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match signal::unix::signal(signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(err) => {
                tracing::error!(error = %err, "failed to install SIGTERM handler");
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => tracing::info!("received SIGINT, shutting down"),
        () = terminate => tracing::info!("received SIGTERM, shutting down"),
    }
}
