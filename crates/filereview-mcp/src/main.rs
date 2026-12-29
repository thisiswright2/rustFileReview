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
use serde::Deserialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing_subscriber::EnvFilter;

/// Minimal MCP server for RustFileReview.
struct FileReviewServer {
    pool: Arc<filereview_core::db::DbPool>,
}

/// Build an `Arc<serde_json::Map>` from a JSON object literal.
fn obj_schema(json: Value) -> Arc<serde_json::Map<String, Value>> {
    match json {
        Value::Object(m) => Arc::new(m),
        _ => unreachable!(),
    }
}

// ── Argument structs ────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct PathArgs {
    path: String,
}

#[derive(Deserialize)]
struct ScanArgs {
    root: Option<String>,
    gc: Option<bool>,
}

#[derive(Deserialize)]
struct QueryArgs {
    where_sql: String,
    limit: Option<i64>,
}

#[derive(Deserialize)]
struct FindDuplicatesArgs {
    min_size_bytes: Option<i64>,
}

#[derive(Deserialize)]
struct FindSimilarNamesArgs {
    root: Option<String>,
}

#[derive(Deserialize)]
struct DescribeFileArgs {
    path: String,
    depth: Option<String>,
}

#[derive(Deserialize)]
struct AnnotateFileArgs {
    path: String,
    description: String,
}

#[derive(Deserialize)]
struct QuarantineFilesArgs {
    paths: Vec<String>,
    reason: Option<String>,
}

#[derive(Deserialize)]
struct RestoreFromQuarantineArgs {
    batch_id: String,
}

#[derive(Deserialize)]
struct ListQuarantineArgs {
    active_only: Option<bool>,
}

#[derive(Deserialize)]
struct PrepareDeleteArgs {
    paths: Vec<String>,
}

#[derive(Deserialize)]
struct DeleteFilesArgs {
    confirm_token: String,
}

#[derive(Deserialize)]
struct GenerateDescriptionArgs {
    path: String,
}

#[derive(Deserialize)]
struct DescribeManyArgs {
    where_sql: String,
    limit: Option<usize>,
}

// ── Helper: convert an anyhow/core error into rmcp::ErrorData ───────────────

fn internal<E: std::fmt::Display>(e: E) -> rmcp::ErrorData {
    rmcp::ErrorData::internal_error(format!("{e}"), None)
}

impl ServerHandler for FileReviewServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("filereview-mcp", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "FileReview MCP server. Provides file indexing, search, duplicate detection, \
                 and similarity analysis tools.",
            )
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, rmcp::ErrorData> {
        use serde_json::json;

        let no_args = obj_schema(json!({"type":"object","properties":{},"required":[]}));
        let path_schema = obj_schema(json!({
            "type": "object",
            "properties": {"path": {"type": "string"}},
            "required": ["path"]
        }));

        let tools = vec![
            // ── existing ──────────────────────────────────────────────────
            Tool::new(
                "ping",
                "Returns 'pong'. Use to verify the server is alive.",
                no_args.clone(),
            ),
            // ── new ───────────────────────────────────────────────────────
            Tool::new(
                "list_scan_roots",
                "Return all registered scan roots.",
                no_args.clone(),
            ),
            Tool::new(
                "add_scan_root",
                "Register a directory as a scan root. path must be inside $HOME or /Volumes/.",
                path_schema.clone(),
            ),
            Tool::new(
                "remove_scan_root",
                "Unregister a scan root by path.",
                path_schema.clone(),
            ),
            Tool::new(
                "scan",
                "Scan one root (pass root) or all registered roots (omit root). \
                 gc (default true) removes DB rows for files that no longer exist.",
                obj_schema(json!({
                    "type": "object",
                    "properties": {
                        "root": {"type": "string"},
                        "gc":   {"type": "boolean"}
                    },
                    "required": []
                })),
            ),
            Tool::new(
                "query",
                "Query the file index with a SQL WHERE clause. \
                 Example: where_sql=\"extension = 'pdf' AND size_bytes > 1048576\"",
                obj_schema(json!({
                    "type": "object",
                    "properties": {
                        "where_sql": {"type": "string"},
                        "limit":     {"type": "integer"}
                    },
                    "required": ["where_sql"]
                })),
            ),
            Tool::new(
                "find_duplicates",
                "Find files with identical content (SHA-256). \
                 min_size_bytes (default 0) skips small files.",
                obj_schema(json!({
                    "type": "object",
                    "properties": {
                        "min_size_bytes": {"type": "integer"}
                    },
                    "required": []
                })),
            ),
            Tool::new(
                "find_similar_names",
                "Find files whose names look like variants of the same document \
                 (e.g. report.pdf / report (1).pdf / report_final.pdf). \
                 Optionally restrict to a root path.",
                obj_schema(json!({
                    "type": "object",
                    "properties": {
                        "root": {"type": "string"}
                    },
                    "required": []
                })),
            ),
            Tool::new(
                "stats",
                "Return high-level DB statistics: total files, bytes indexed, files hashed.",
                no_args.clone(),
            ),
            Tool::new(
                "describe_file",
                "Extract format-specific metadata from a file. depth='peek' (default) runs the \
                 extractor and caches the result. depth='ai' also returns a content snippet \
                 (up to 32KB) for an LLM to summarize.",
                obj_schema(json!({
                    "type": "object",
                    "properties": {
                        "path":  {"type": "string"},
                        "depth": {"type": "string"}
                    },
                    "required": ["path"]
                })),
            ),
            Tool::new(
                "annotate_file",
                "Store a free-text description of a file in its database row (ai_description column).",
                obj_schema(json!({
                    "type": "object",
                    "properties": {
                        "path":        {"type": "string"},
                        "description": {"type": "string"}
                    },
                    "required": ["path", "description"]
                })),
            ),
            Tool::new(
                "quarantine_files",
                "Move files to a per-volume quarantine folder. Reversible — use restore_from_quarantine \
                 with the returned batch_id. Hard-coded excludes (e.g., /System, ~/Library) are enforced \
                 as safety errors.",
                obj_schema(json!({
                    "type": "object",
                    "properties": {
                        "paths":  {"type": "array", "items": {"type": "string"}},
                        "reason": {"type": "string"}
                    },
                    "required": ["paths"]
                })),
            ),
            Tool::new(
                "restore_from_quarantine",
                "Move previously-quarantined files back to their original paths using the batch_id \
                 from quarantine_files.",
                obj_schema(json!({
                    "type": "object",
                    "properties": {
                        "batch_id": {"type": "string"}
                    },
                    "required": ["batch_id"]
                })),
            ),
            Tool::new(
                "list_quarantine",
                "List quarantined files. If active_only=true (default), excludes already-restored \
                 or already-deleted entries.",
                obj_schema(json!({
                    "type": "object",
                    "properties": {
                        "active_only": {"type": "boolean"}
                    },
                    "required": []
                })),
            ),
            Tool::new(
                "prepare_delete",
                "Two-step delete, step 1. Validates paths against hard-coded excludes and returns \
                 a one-shot confirmation token (5-minute TTL). The response includes a 'warning' \
                 field if any path is on a non-local volume. Use the token with delete_files to \
                 send files to the macOS Trash.",
                obj_schema(json!({
                    "type": "object",
                    "properties": {
                        "paths": {"type": "array", "items": {"type": "string"}}
                    },
                    "required": ["paths"]
                })),
            ),
            Tool::new(
                "delete_files",
                "Two-step delete, step 2. Consumes the confirm_token from prepare_delete and sends \
                 each path to the macOS Trash via the `trash` crate (never permanent delete). Token \
                 is one-shot; a second call with the same token errors.",
                obj_schema(json!({
                    "type": "object",
                    "properties": {
                        "confirm_token": {"type": "string"}
                    },
                    "required": ["confirm_token"]
                })),
            ),
            Tool::new(
                "generate_description",
                "Generate an AI description using the configured provider (default: local Ollama). \
                 Stores result in ai_description. Zero Claude tokens.",
                obj_schema(json!({
                    "type": "object",
                    "properties": {
                        "path": {"type": "string"}
                    },
                    "required": ["path"]
                })),
            ),
            Tool::new(
                "describe_many",
                "Bulk-describe files matching a WHERE clause using the configured provider.",
                obj_schema(json!({
                    "type": "object",
                    "properties": {
                        "where_sql": {"type": "string"},
                        "limit":     {"type": "integer"}
                    },
                    "required": ["where_sql"]
                })),
            ),
        ];

        Ok(ListToolsResult {
            tools,
            next_cursor: None,
            ..Default::default()
        })
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, rmcp::ErrorData> {
        /// Deserialize args from the request's JSON object.
        macro_rules! parse_args {
            ($T:ty) => {{
                let raw = request
                    .arguments
                    .as_ref()
                    .cloned()
                    .unwrap_or_default();
                serde_json::from_value::<$T>(Value::Object(raw))
                    .map_err(|e| rmcp::ErrorData::invalid_params(format!("bad args: {e}"), None))?
            }};
        }

        /// Wrap a JSON value in a successful `CallToolResponse`.
        fn ok_json(v: Value) -> Result<CallToolResponse, rmcp::ErrorData> {
            let text = v.to_string();
            Ok(CallToolResponse::Complete(CallToolResult::success(vec![
                ContentBlock::text(text),
            ])))
        }

        match request.name.as_ref() {
            // ── ping ─────────────────────────────────────────────────────
            "ping" => {
                tracing::info!("ping called");
                let result = CallToolResult::success(vec![ContentBlock::text("pong")]);
                Ok(CallToolResponse::Complete(result))
            }

            // ── list_scan_roots ──────────────────────────────────────────
            "list_scan_roots" => {
                let pool = self.pool.clone();
                let roots = tokio::task::spawn_blocking(move || {
                    filereview_core::roots::list_scan_roots(&pool)
                })
                .await
                .map_err(internal)?
                .map_err(internal)?;
                ok_json(serde_json::to_value(&roots).map_err(internal)?)
            }

            // ── add_scan_root ────────────────────────────────────────────
            "add_scan_root" => {
                let args = parse_args!(PathArgs);
                let pool = self.pool.clone();
                let path = PathBuf::from(args.path);
                let root = tokio::task::spawn_blocking(move || {
                    filereview_core::roots::add_scan_root(&pool, &path)
                })
                .await
                .map_err(internal)?
                .map_err(internal)?;
                ok_json(serde_json::to_value(&root).map_err(internal)?)
            }

            // ── remove_scan_root ─────────────────────────────────────────
            "remove_scan_root" => {
                let args = parse_args!(PathArgs);
                let pool = self.pool.clone();
                let path = PathBuf::from(args.path);
                tokio::task::spawn_blocking(move || {
                    filereview_core::roots::remove_scan_root(&pool, &path)
                })
                .await
                .map_err(internal)?
                .map_err(internal)?;
                ok_json(serde_json::json!({"ok": true}))
            }

            // ── scan ─────────────────────────────────────────────────────
            "scan" => {
                let args = parse_args!(ScanArgs);
                let pool = self.pool.clone();
                let reports = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
                    // args.gc (Option<bool>) maps directly to override_gc:
                    // Some(true/false) = explicit caller choice; None = network-aware default.
                    let roots: Vec<PathBuf> = match args.root {
                        Some(r) => vec![PathBuf::from(r)],
                        None => filereview_core::roots::list_scan_roots(&pool)?
                            .into_iter()
                            .map(|r| r.root)
                            .collect(),
                    };
                    let mut out = Vec::new();
                    for root in roots {
                        let opts = filereview_core::scan::ScanOptions::for_root(&root, args.gc);
                        let r = filereview_core::scan::scan(&pool, &root, &opts)?;
                        out.push(serde_json::json!({
                            "root":           root,
                            "files_seen":     r.files_seen,
                            "files_added":    r.files_added,
                            "files_updated":  r.files_updated,
                            "files_removed":  r.files_removed,
                            "elapsed_seconds": r.elapsed_seconds,
                        }));
                    }
                    Ok(Value::Array(out))
                })
                .await
                .map_err(internal)?
                .map_err(internal)?;
                ok_json(reports)
            }

            // ── query ────────────────────────────────────────────────────
            "query" => {
                let args = parse_args!(QueryArgs);
                let pool = self.pool.clone();
                let limit = args.limit.unwrap_or(100);
                let rows = tokio::task::spawn_blocking(move || {
                    filereview_core::query::query(&pool, &args.where_sql, limit)
                })
                .await
                .map_err(internal)?
                .map_err(internal)?;

                // FileRow doesn't derive Serialize, so we map to Value manually.
                let arr: Vec<Value> = rows
                    .into_iter()
                    .map(|r| {
                        serde_json::json!({
                            "path":         r.path,
                            "parent_dir":   r.parent_dir,
                            "name":         r.name,
                            "extension":    r.extension,
                            "mime":         r.mime,
                            "size_bytes":   r.size_bytes,
                            "created":      r.created,
                            "modified":     r.modified,
                            "accessed":     r.accessed,
                            "owner_uid":    r.owner_uid,
                            "owner_name":   r.owner_name,
                            "sha256":       r.sha256,
                            "ai_description": r.ai_description,
                            "last_scanned": r.last_scanned,
                        })
                    })
                    .collect();
                ok_json(Value::Array(arr))
            }

            // ── find_duplicates ──────────────────────────────────────────
            "find_duplicates" => {
                let args = parse_args!(FindDuplicatesArgs);
                let pool = self.pool.clone();
                let min = args.min_size_bytes.unwrap_or(0);
                let groups = tokio::task::spawn_blocking(move || {
                    filereview_core::duplicates::find_duplicates(&pool, min)
                })
                .await
                .map_err(internal)?
                .map_err(internal)?;
                ok_json(serde_json::to_value(&groups).map_err(internal)?)
            }

            // ── find_similar_names ───────────────────────────────────────
            "find_similar_names" => {
                let args = parse_args!(FindSimilarNamesArgs);
                let pool = self.pool.clone();
                let root_path = args.root.map(PathBuf::from);
                let groups = tokio::task::spawn_blocking(move || {
                    let root_ref = root_path.as_deref().map(Path::as_ref);
                    filereview_core::similar_names::find_similar_names(&pool, root_ref)
                })
                .await
                .map_err(internal)?
                .map_err(internal)?;
                ok_json(serde_json::to_value(&groups).map_err(internal)?)
            }

            // ── stats ────────────────────────────────────────────────────
            "stats" => {
                let pool = self.pool.clone();
                let stats = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
                    let conn = pool.0.get().context("pool")?;
                    let files: i64 =
                        conn.query_row("SELECT count(*) FROM files", [], |r| r.get(0))?;
                    let bytes: i64 = conn.query_row(
                        "SELECT COALESCE(sum(size_bytes),0) FROM files",
                        [],
                        |r| r.get(0),
                    )?;
                    let hashed: i64 = conn.query_row(
                        "SELECT count(*) FROM files WHERE sha256 IS NOT NULL",
                        [],
                        |r| r.get(0),
                    )?;
                    Ok(serde_json::json!({"files": files, "bytes": bytes, "hashed": hashed}))
                })
                .await
                .map_err(internal)?
                .map_err(internal)?;
                ok_json(stats)
            }

            // ── describe_file ────────────────────────────────────────────
            "describe_file" => {
                let args = parse_args!(DescribeFileArgs);
                let pool = self.pool.clone();
                let path = PathBuf::from(args.path);
                let depth = match args.depth.as_deref() {
                    Some("ai") => filereview_core::describe::DescribeDepth::Ai { cap_bytes: 32 * 1024 },
                    _ => filereview_core::describe::DescribeDepth::Peek,
                };
                let result = tokio::task::spawn_blocking(move || {
                    filereview_core::describe::describe_file(&pool, &path, depth)
                })
                .await
                .map_err(internal)?
                .map_err(internal)?;
                ok_json(result)
            }

            // ── annotate_file ────────────────────────────────────────────
            "annotate_file" => {
                let args = parse_args!(AnnotateFileArgs);
                let pool = self.pool.clone();
                let path = PathBuf::from(args.path);
                tokio::task::spawn_blocking(move || {
                    filereview_core::describe::annotate_file(&pool, &path, &args.description)
                })
                .await
                .map_err(internal)?
                .map_err(internal)?;
                ok_json(serde_json::json!({"ok": true}))
            }

            // ── quarantine_files ─────────────────────────────────────────
            "quarantine_files" => {
                let args = parse_args!(QuarantineFilesArgs);
                let pool = self.pool.clone();
                let paths: Vec<PathBuf> = args.paths.into_iter().map(PathBuf::from).collect();
                let reason = args.reason.unwrap_or_default();
                let r = tokio::task::spawn_blocking(move || {
                    filereview_core::quarantine::quarantine_files(&pool, &paths, &reason)
                })
                .await
                .map_err(internal)?
                .map_err(internal)?;
                ok_json(serde_json::json!({
                    "batch_id": r.batch_id,
                    "moved": r.moved.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>(),
                    "failed": r.failed.iter().map(|(p, e)| serde_json::json!({"path": p.to_string_lossy(), "error": e})).collect::<Vec<_>>(),
                }))
            }

            // ── restore_from_quarantine ──────────────────────────────────
            "restore_from_quarantine" => {
                let args = parse_args!(RestoreFromQuarantineArgs);
                let pool = self.pool.clone();
                let r = tokio::task::spawn_blocking(move || {
                    filereview_core::quarantine::restore_from_quarantine(&pool, &args.batch_id)
                })
                .await
                .map_err(internal)?
                .map_err(internal)?;
                ok_json(serde_json::json!({
                    "restored": r.restored.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>(),
                    "failed": r.failed.iter().map(|(p, e)| serde_json::json!({"path": p.to_string_lossy(), "error": e})).collect::<Vec<_>>(),
                }))
            }

            // ── list_quarantine ──────────────────────────────────────────
            "list_quarantine" => {
                let args = parse_args!(ListQuarantineArgs);
                let pool = self.pool.clone();
                let active_only = args.active_only.unwrap_or(true);
                let entries = tokio::task::spawn_blocking(move || {
                    filereview_core::quarantine::list_quarantine(&pool, active_only)
                })
                .await
                .map_err(internal)?
                .map_err(internal)?;
                ok_json(serde_json::to_value(&entries).map_err(internal)?)
            }

            // ── prepare_delete ───────────────────────────────────────────
            "prepare_delete" => {
                let args = parse_args!(PrepareDeleteArgs);
                let pool = self.pool.clone();
                let paths: Vec<PathBuf> = args.paths.into_iter().map(PathBuf::from).collect();
                let r = tokio::task::spawn_blocking(move || {
                    filereview_core::deletion::prepare_delete(&pool, &paths)
                })
                .await
                .map_err(internal)?
                .map_err(internal)?;
                ok_json(serde_json::to_value(&r).map_err(internal)?)
            }

            // ── delete_files ─────────────────────────────────────────────
            "delete_files" => {
                let args = parse_args!(DeleteFilesArgs);
                let pool = self.pool.clone();
                let r = tokio::task::spawn_blocking(move || {
                    filereview_core::deletion::delete_files(&pool, &args.confirm_token)
                })
                .await
                .map_err(internal)?
                .map_err(internal)?;
                ok_json(serde_json::json!({
                    "deleted": r.deleted.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>(),
                    "failed": r.failed.iter().map(|(p, e)| serde_json::json!({"path": p.to_string_lossy(), "error": e})).collect::<Vec<_>>(),
                }))
            }

            // ── generate_description ─────────────────────────────────────
            "generate_description" => {
                let args = parse_args!(GenerateDescriptionArgs);
                let pool = self.pool.clone();
                let path = PathBuf::from(args.path);
                let result = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
                    let r = filereview_core::describe::generate_description(&pool, &path)?;
                    Ok(serde_json::to_value(r)?)
                })
                .await
                .map_err(internal)?
                .map_err(internal)?;
                ok_json(result)
            }

            // ── describe_many ────────────────────────────────────────────
            "describe_many" => {
                let args = parse_args!(DescribeManyArgs);
                let pool = self.pool.clone();
                let result = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
                    let rs = filereview_core::describe::describe_many(
                        &pool,
                        &args.where_sql,
                        args.limit.unwrap_or(20),
                    )?;
                    Ok(serde_json::to_value(rs)?)
                })
                .await
                .map_err(internal)?
                .map_err(internal)?;
                ok_json(result)
            }

            // ── unknown ──────────────────────────────────────────────────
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

    // Open the SQLite pool.
    let db_path = dirs::data_dir()
        .context("could not determine data directory")?
        .join("filereview")
        .join("filereview.db");
    tracing::info!(path = %db_path.display(), "opening database");
    let pool = filereview_core::db::open(&db_path)
        .with_context(|| format!("failed to open database at {}", db_path.display()))?;

    tracing::info!("starting filereview-mcp stdio server");

    let server = FileReviewServer {
        pool: Arc::new(pool),
    };

    let (stdin, stdout) = stdio();
    let running = serve_server(server, (stdin, stdout))
        .await
        .context("MCP server failed during initialize")?;

    running.waiting().await.context("MCP server error")?;

    tracing::info!("filereview-mcp server exiting");
    Ok(())
}
