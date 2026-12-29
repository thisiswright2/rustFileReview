use axum::{
    Router,
    http::header,
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use std::sync::Arc;
use tower_http::cors::CorsLayer;

use crate::routes;

const INDEX: &str = include_str!("../assets/index.html");
const APP_JS: &str = include_str!("../assets/app.js");
const APP_CSS: &str = include_str!("../assets/app.css");

#[derive(Clone)]
pub struct AppState {
    pub pool: Arc<filereview_core::db::DbPool>,
    pub tx: tokio::sync::broadcast::Sender<serde_json::Value>,
}

async fn serve_js() -> Response {
    (
        [(header::CONTENT_TYPE, "application/javascript")],
        APP_JS,
    )
        .into_response()
}

async fn serve_css() -> Response {
    ([(header::CONTENT_TYPE, "text/css")], APP_CSS).into_response()
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        // Static assets
        .route("/", get(|| async { Html(INDEX) }))
        .route("/app.js", get(serve_js))
        .route("/app.css", get(serve_css))
        // Stats
        .route("/api/stats", get(routes::get_stats))
        // Roots
        .route(
            "/api/roots",
            get(routes::list_roots)
                .post(routes::add_root)
                .delete(routes::remove_root),
        )
        // Scan
        .route("/api/scan", post(routes::post_scan))
        .route("/api/scan/events", get(routes::scan_events))
        // Query
        .route("/api/query", post(routes::post_query))
        // Duplicates
        .route("/api/duplicates", post(routes::post_duplicates))
        // Similar names
        .route("/api/similar-names", post(routes::post_similar_names))
        // File describe by id
        .route("/api/files/{id}", get(routes::get_file))
        // Annotate
        .route("/api/annotate", post(routes::post_annotate))
        // AI describe
        .route("/api/describe/generate", post(routes::describe_generate))
        .route("/api/describe/many", post(routes::describe_many))
        // Config
        .route(
            "/api/config",
            get(routes::config_get).post(routes::config_set),
        )
        // Quarantine
        .route(
            "/api/quarantine",
            post(routes::post_quarantine).get(routes::list_quarantine),
        )
        .route("/api/quarantine/restore", post(routes::post_restore))
        // Delete
        .route("/api/delete/prepare", post(routes::post_prepare_delete))
        .route("/api/delete/confirm", post(routes::post_delete_confirm))
        // CORS (loopback-only but wired for completeness)
        .layer(CorsLayer::permissive())
        .with_state(state)
}

/// Build a router backed by the given pool, with a no-op broadcast channel.
/// Primarily intended for integration tests; also available as a convenience for callers
/// that don't need the broadcast channel.
pub fn build_test_router(pool: Arc<filereview_core::db::DbPool>) -> Router {
    let (tx, _rx) = tokio::sync::broadcast::channel::<serde_json::Value>(64);
    let state = AppState { pool, tx };
    build_router(state)
}
