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
    DbPools, HospitalRepo, OrderRepo, PackageRepo, ProgramRepo, StatsRepo, StorySlideRepo,
    UserRepo, WardRepo, check_pg_health, check_redis_health,
};
use ayobantu_services::{
    AuthConfig, AuthService, GoogleTokenVerifier, HomeService, HospitalService, JwksGoogleVerifier,
    MockGoogleVerifier, OrderService, ProgramService, RedisAuthStore,
};
use ayobantu_web::{WebState, web_router};
use serde::Serialize;
use tokio::net::TcpListener;
use tokio::signal;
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
            home: home_service,
            orders: order_service,
        }))
        .merge(web_router(WebState { auth: auth_service }))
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

    tracing::info!("ayobantu-server stopped gracefully");
    Ok(())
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
