use anyhow::{Context as _, Result};
use rmcp::{serve_server, transport::io::stdio};
use std::sync::Arc;
use tracing_subscriber::EnvFilter;

use filereview_mcp::server::FileReviewServer;

#[tokio::main]
async fn main() -> Result<()> {
    // CRITICAL: logs must go to stderr only — stdout is the JSON-RPC channel.
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();

    // Open the SQLite pool.
    let db_path = dirs::data_dir()
        .context("could not determine data directory")?
        .join("filereview")
        .join("filereview.db");
    tracing::info!(path = %db_path.display(), "opening database");
    let pool = filereview_core::db::open(&db_path)
        .with_context(|| format!("failed to open database at {}", db_path.display()))?;

    tracing::info!("starting filereview-mcp stdio server");

    let server = FileReviewServer::new(Arc::new(pool));

    let (stdin, stdout) = stdio();
    let running = serve_server(server, (stdin, stdout))
        .await
        .context("MCP server failed during initialize")?;

    running.waiting().await.context("MCP server error")?;

    tracing::info!("filereview-mcp server exiting");
    Ok(())
}
