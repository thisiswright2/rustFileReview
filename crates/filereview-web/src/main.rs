use anyhow::Result;
use std::path::PathBuf;
use tokio::sync::broadcast;
use tracing_subscriber::EnvFilter;

use filereview_web::app::{AppState, build_router};

fn db_path() -> Result<PathBuf> {
    let base = dirs::data_dir().ok_or_else(|| anyhow::anyhow!("no data dir"))?;
    Ok(base.join("filereview/filereview.db"))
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

    let (tx, _rx) = broadcast::channel::<serde_json::Value>(64);
    let state = AppState {
        pool: std::sync::Arc::new(pool),
        tx,
    };

    let app = build_router(state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:4280").await?;
    tracing::info!("listening on http://127.0.0.1:4280");
    axum::serve(listener, app).await?;
    Ok(())
}
