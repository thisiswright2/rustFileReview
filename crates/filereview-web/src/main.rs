use anyhow::Result;
use axum::{
    Router,
    http::header,
    response::{Html, IntoResponse, Response},
    routing::get,
};
use std::path::PathBuf;
use std::sync::Arc;
use tracing_subscriber::EnvFilter;

// tower-http will be used for CORS in later tasks (11.2+).
#[allow(unused_imports)]
use tower_http::cors::CorsLayer;

const INDEX: &str = include_str!("../assets/index.html");
const APP_JS: &str = include_str!("../assets/app.js");
const APP_CSS: &str = include_str!("../assets/app.css");

#[derive(Clone)]
struct AppState {
    #[allow(dead_code)]
    pool: Arc<filereview_core::db::DbPool>,
}

fn db_path() -> Result<PathBuf> {
    let base = dirs::data_dir().ok_or_else(|| anyhow::anyhow!("no data dir"))?;
    Ok(base.join("filereview/filereview.db"))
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

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let path = db_path()?;
    tracing::info!("opening database at {}", path.display());
    let pool = filereview_core::db::open(&path)?;

    let state = AppState {
        pool: Arc::new(pool),
    };

    let app = Router::new()
        .route("/", get(|| async { Html(INDEX) }))
        .route("/app.js", get(serve_js))
        .route("/app.css", get(serve_css))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:4280").await?;
    tracing::info!("listening on http://127.0.0.1:4280");
    axum::serve(listener, app).await?;
    Ok(())
}
