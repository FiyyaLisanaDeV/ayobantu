//! Embedded static asset handlers for single-binary deployment (`/static/*` & `/favicon.ico`).

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

const APP_CSS: &str = include_str!("../static/app.css");
const HTMX_JS: &str = include_str!("../static/htmx.min.js");
const BOTTLES_3_SVG: &str = include_str!("../static/icons/bottles-3.svg");
const BOTTLE_1_SVG: &str = include_str!("../static/icons/bottle-1.svg");
const WAVE_DIVIDER_SVG: &str = include_str!("../static/icons/wave-divider.svg");

const CACHE_PUBLIC_7D: &str = "public, max-age=604800";

fn asset_response(content_type: &'static str, body: &'static str) -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, CACHE_PUBLIC_7D),
        ],
        body,
    )
        .into_response()
}

/// `GET /static/app.css` — Board 11 stylesheet with Modern Web Guidance tokens.
pub async fn app_css() -> Response {
    asset_response("text/css; charset=utf-8", APP_CSS)
}

/// `GET /static/htmx.min.js` — Local HTMX runtime (zero CDN dependency).
pub async fn htmx_js() -> Response {
    asset_response("application/javascript; charset=utf-8", HTMX_JS)
}

/// `GET /static/icons/bottles-3.svg` — Hero 3-bottle illustration.
pub async fn bottles_3_svg() -> Response {
    asset_response("image/svg+xml; charset=utf-8", BOTTLES_3_SVG)
}

/// `GET /static/icons/bottle-1.svg` — Single-bottle icon used in showcase and favicon.
pub async fn bottle_1_svg() -> Response {
    asset_response("image/svg+xml; charset=utf-8", BOTTLE_1_SVG)
}

/// `GET /static/icons/wave-divider.svg` — Brand navy to surface wave divider SVG.
pub async fn wave_divider_svg() -> Response {
    asset_response("image/svg+xml; charset=utf-8", WAVE_DIVIDER_SVG)
}

/// `GET /favicon.ico` — Serves the single-bottle SVG icon (closes QA Finding F-04).
pub async fn favicon() -> Response {
    asset_response("image/svg+xml; charset=utf-8", BOTTLE_1_SVG)
}
