use anyhow::{Context as _, Result};
use rmcp::{
    ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
        ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    },
    service::RequestContext,
    serve_server,
    transport::io::stdio,
    RoleServer,
};
use tracing_subscriber::EnvFilter;

/// Minimal MCP server for RustFileReview.
struct FileReviewServer;

impl ServerHandler for FileReviewServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("filereview-mcp", env!("CARGO_PKG_VERSION")))
            .with_instructions("FileReview MCP server. Use `ping` to test connectivity.")
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, rmcp::ErrorData> {
        use serde_json::json;
        use std::sync::Arc;

        let schema = json!({
            "type": "object",
            "properties": {},
            "required": []
        });
        let schema_obj = match schema {
            serde_json::Value::Object(m) => Arc::new(m),
            _ => unreachable!(),
        };

        let ping_tool = Tool::new("ping", "Returns 'pong'. Use to verify the server is alive.", schema_obj);

        Ok(ListToolsResult {
            tools: vec![ping_tool],
            next_cursor: None,
            ..Default::default()
        })
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, rmcp::ErrorData> {
        match request.name.as_ref() {
            "ping" => {
                tracing::info!("ping called");
                let result = CallToolResult::success(vec![ContentBlock::text("pong")]);
                Ok(CallToolResponse::Complete(result))
            }
            other => {
                tracing::warn!(tool = other, "unknown tool requested");
                Err(rmcp::ErrorData::method_not_found::<rmcp::model::CallToolRequestMethod>())
            }
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    // CRITICAL: logs must go to stderr only — stdout is the JSON-RPC channel.
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();

    // Open the SQLite pool so it's ready for future tools.
    let db_path = dirs::data_dir()
        .context("could not determine data directory")?
        .join("filereview")
        .join("filereview.db");
    tracing::info!(path = %db_path.display(), "opening database");
    let _pool = filereview_core::db::open(&db_path)
        .with_context(|| format!("failed to open database at {}", db_path.display()))?;

    tracing::info!("starting filereview-mcp stdio server");

    let (stdin, stdout) = stdio();
    let running = serve_server(FileReviewServer, (stdin, stdout))
        .await
        .context("MCP server failed during initialize")?;

    running.waiting().await.context("MCP server error")?;

    tracing::info!("filereview-mcp server exiting");
    Ok(())
}
