use axum::{
    extract::{Path as AxPath, Query, State},
    http::StatusCode,
    response::sse::{Event, KeepAlive, Sse},
    Json,
};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::Value;
use std::path::PathBuf;

use crate::app::AppState;

// ---------------------------------------------------------------------------
// Shared error helper
// ---------------------------------------------------------------------------

fn err(e: impl std::fmt::Display) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

// ---------------------------------------------------------------------------
// GET /api/stats
// ---------------------------------------------------------------------------

pub async fn get_stats(
    State(s): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    let out = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let conn = pool.0.get()?;
        let files: i64 = conn.query_row("SELECT count(*) FROM files", [], |r| r.get(0))?;
        let bytes: i64 = conn.query_row(
            "SELECT COALESCE(sum(size_bytes), 0) FROM files",
            [],
            |r| r.get(0),
        )?;
        let hashed: i64 = conn.query_row(
            "SELECT count(*) FROM files WHERE sha256 IS NOT NULL",
            [],
            |r| r.get(0),
        )?;
        Ok(serde_json::json!({ "files": files, "bytes": bytes, "hashed": hashed }))
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    Ok(Json(out))
}

// ---------------------------------------------------------------------------
// GET /api/roots
// ---------------------------------------------------------------------------

pub async fn list_roots(
    State(s): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    let out = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let r = filereview_core::roots::list_scan_roots(&pool)?;
        Ok(serde_json::to_value(r)?)
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    Ok(Json(out))
}

// ---------------------------------------------------------------------------
// POST /api/roots  { "path": "..." }
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct RootBody {
    pub path: String,
}

pub async fn add_root(
    State(s): State<AppState>,
    Json(b): Json<RootBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    let out = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let r = filereview_core::roots::add_scan_root(&pool, &PathBuf::from(b.path))?;
        Ok(serde_json::to_value(r)?)
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    Ok(Json(out))
}

// ---------------------------------------------------------------------------
// DELETE /api/roots?path=...
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct RootPathQuery {
    pub path: String,
}

pub async fn remove_root(
    State(s): State<AppState>,
    Query(q): Query<RootPathQuery>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        filereview_core::roots::remove_scan_root(&pool, &PathBuf::from(q.path))?;
        Ok(())
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

// ---------------------------------------------------------------------------
// POST /api/scan  { "root"?: "...", "gc"?: bool }
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct ScanBody {
    pub root: Option<String>,
    pub gc: Option<bool>,
}

pub async fn post_scan(
    State(s): State<AppState>,
    Json(b): Json<ScanBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    let tx = s.tx.clone();
    let out = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        // b.gc (Option<bool>) maps directly to override_gc:
        // Some(true/false) = explicit caller choice; None = network-aware default.
        let explicit_gc = b.gc;
        if let Some(root_str) = b.root {
            let path = PathBuf::from(&root_str);
            let opts = filereview_core::scan::ScanOptions::for_root(&path, explicit_gc);
            tx.send(serde_json::json!({"event": "scan_start", "root": root_str})).ok();
            let report = filereview_core::scan::scan(&pool, &path, &opts)?;
            let result = serde_json::json!({
                "files_seen":    report.files_seen,
                "files_added":   report.files_added,
                "files_updated": report.files_updated,
                "files_removed": report.files_removed,
                "elapsed_seconds": report.elapsed_seconds,
            });
            tx.send(serde_json::json!({"event": "scan_complete", "root": root_str, "report": result})).ok();
            Ok(result)
        } else {
            // Scan all roots — each gets its own network-aware ScanOptions.
            let roots = filereview_core::roots::list_scan_roots(&pool)?;
            let mut totals = serde_json::json!({
                "files_seen": 0_u64,
                "files_added": 0_u64,
                "files_updated": 0_u64,
                "files_removed": 0_u64,
                "elapsed_seconds": 0.0_f64,
            });
            for sr in roots {
                let root_str = sr.root.to_string_lossy().into_owned();
                let opts = filereview_core::scan::ScanOptions::for_root(&sr.root, explicit_gc);
                tx.send(serde_json::json!({"event": "scan_start", "root": root_str})).ok();
                let report = filereview_core::scan::scan(&pool, &sr.root, &opts)?;
                totals["files_seen"] = serde_json::json!(
                    totals["files_seen"].as_u64().unwrap_or(0) + report.files_seen
                );
                totals["files_added"] = serde_json::json!(
                    totals["files_added"].as_u64().unwrap_or(0) + report.files_added
                );
                totals["files_updated"] = serde_json::json!(
                    totals["files_updated"].as_u64().unwrap_or(0) + report.files_updated
                );
                totals["files_removed"] = serde_json::json!(
                    totals["files_removed"].as_u64().unwrap_or(0) + report.files_removed
                );
                totals["elapsed_seconds"] = serde_json::json!(
                    totals["elapsed_seconds"].as_f64().unwrap_or(0.0) + report.elapsed_seconds
                );
                let root_report = serde_json::json!({
                    "files_seen":    report.files_seen,
                    "files_added":   report.files_added,
                    "files_updated": report.files_updated,
                    "files_removed": report.files_removed,
                    "elapsed_seconds": report.elapsed_seconds,
                });
                tx.send(serde_json::json!({"event": "scan_complete", "root": root_str, "report": root_report})).ok();
            }
            Ok(totals)
        }
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    Ok(Json(out))
}

// ---------------------------------------------------------------------------
// POST /api/query  { "where_sql": "...", "limit"?: N }
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct QueryBody {
    pub where_sql: String,
    pub limit: Option<i64>,
}

pub async fn post_query(
    State(s): State<AppState>,
    Json(b): Json<QueryBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    let out = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let limit = b.limit.unwrap_or(200);
        let rows = filereview_core::query::query(&pool, &b.where_sql, limit)?;
        Ok(serde_json::to_value(
            rows.into_iter()
                .map(file_row_to_value)
                .collect::<Vec<_>>(),
        )?)
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    Ok(Json(out))
}

// ---------------------------------------------------------------------------
// POST /api/duplicates  { "min_size_bytes"?: N }
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct DuplicatesBody {
    pub min_size_bytes: Option<i64>,
}

pub async fn post_duplicates(
    State(s): State<AppState>,
    Json(b): Json<DuplicatesBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    let out = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let min = b.min_size_bytes.unwrap_or(1);
        let groups = filereview_core::duplicates::find_duplicates(&pool, min)?;
        Ok(serde_json::to_value(groups)?)
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    Ok(Json(out))
}

// ---------------------------------------------------------------------------
// POST /api/similar-names  { "root"?: "..." }
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct SimilarNamesBody {
    pub root: Option<String>,
}

pub async fn post_similar_names(
    State(s): State<AppState>,
    Json(b): Json<SimilarNamesBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    let out = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let root_path: Option<PathBuf> = b.root.map(PathBuf::from);
        let groups =
            filereview_core::similar_names::find_similar_names(&pool, root_path.as_deref())?;
        Ok(serde_json::to_value(groups)?)
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    Ok(Json(out))
}

// ---------------------------------------------------------------------------
// GET /api/files/:id
// Returns the file row + extractor peek output combined.
// ---------------------------------------------------------------------------

pub async fn get_file(
    State(s): State<AppState>,
    AxPath(id): AxPath<i64>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    let out = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let conn = pool.0.get()?;
        // Look up the path by id and build the file row JSON in one query
        let (path_str, v): (String, Value) = conn.query_row(
            "SELECT id, path, parent_dir, name, extension, mime, size_bytes, created, modified, \
             accessed, owner_uid, owner_name, sha256, ai_description, last_scanned \
             FROM files WHERE id = ?1",
            [id],
            |r| {
                let p: String = r.get(1)?;
                let v = serde_json::json!({
                    "id":            r.get::<_, i64>(0)?,
                    "path":          p.clone(),
                    "parent_dir":    r.get::<_, String>(2)?,
                    "name":          r.get::<_, String>(3)?,
                    "extension":     r.get::<_, Option<String>>(4)?,
                    "mime":          r.get::<_, Option<String>>(5)?,
                    "size_bytes":    r.get::<_, i64>(6)?,
                    "created":       r.get::<_, f64>(7)?,
                    "modified":      r.get::<_, f64>(8)?,
                    "accessed":      r.get::<_, f64>(9)?,
                    "owner_uid":     r.get::<_, Option<i64>>(10)?,
                    "owner_name":    r.get::<_, Option<String>>(11)?,
                    "sha256":        r.get::<_, Option<String>>(12)?,
                    "ai_description":r.get::<_, Option<String>>(13)?,
                    "last_scanned":  r.get::<_, f64>(14)?,
                });
                Ok((p, v))
            },
        ).map_err(|_| anyhow::anyhow!("file not found: id={id}"))?;
        drop(conn); // release before calling describe which needs its own conn
        let path = PathBuf::from(path_str);
        let peek =
            filereview_core::describe::describe_file(&pool, &path, filereview_core::describe::DescribeDepth::Peek)?;
        let mut combined = v;
        combined["extractor"] = peek;
        Ok(combined)
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    Ok(Json(out))
}

// ---------------------------------------------------------------------------
// POST /api/annotate  { "path": "...", "description": "..." }
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct AnnotateBody {
    pub path: String,
    pub description: String,
}

pub async fn post_annotate(
    State(s): State<AppState>,
    Json(b): Json<AnnotateBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        filereview_core::describe::annotate_file(&pool, &PathBuf::from(b.path), &b.description)?;
        Ok(())
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

// ---------------------------------------------------------------------------
// POST /api/quarantine  { "paths": [...], "reason"?: "..." }
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct QuarantineBody {
    pub paths: Vec<String>,
    pub reason: Option<String>,
}

pub async fn post_quarantine(
    State(s): State<AppState>,
    Json(b): Json<QuarantineBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    let out = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let paths: Vec<PathBuf> = b.paths.into_iter().map(PathBuf::from).collect();
        let reason = b.reason.as_deref().unwrap_or("");
        let r = filereview_core::quarantine::quarantine_files(&pool, &paths, reason)?;
        Ok(quarantine_result_to_value(r))
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    Ok(Json(out))
}

// ---------------------------------------------------------------------------
// GET /api/quarantine?active_only=true
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct QuarantineListQuery {
    pub active_only: Option<bool>,
}

pub async fn list_quarantine(
    State(s): State<AppState>,
    Query(q): Query<QuarantineListQuery>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    let out = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let active_only = q.active_only.unwrap_or(false);
        let entries = filereview_core::quarantine::list_quarantine(&pool, active_only)?;
        Ok(serde_json::to_value(entries)?)
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    Ok(Json(out))
}

// ---------------------------------------------------------------------------
// POST /api/quarantine/restore  { "batch_id": "..." }
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct RestoreBody {
    pub batch_id: String,
}

pub async fn post_restore(
    State(s): State<AppState>,
    Json(b): Json<RestoreBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    let out = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let r = filereview_core::quarantine::restore_from_quarantine(&pool, &b.batch_id)?;
        Ok(restore_result_to_value(r))
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    Ok(Json(out))
}

// ---------------------------------------------------------------------------
// POST /api/delete/prepare  { "paths": [...] }
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct DeletePrepareBody {
    pub paths: Vec<String>,
}

pub async fn post_prepare_delete(
    State(s): State<AppState>,
    Json(b): Json<DeletePrepareBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    let out = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let paths: Vec<PathBuf> = b.paths.into_iter().map(PathBuf::from).collect();
        let tok = filereview_core::deletion::prepare_delete(&pool, &paths)?;
        Ok(serde_json::to_value(tok)?)
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    Ok(Json(out))
}

// ---------------------------------------------------------------------------
// POST /api/delete/confirm  { "confirm_token": "..." }
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct DeleteConfirmBody {
    pub confirm_token: String,
}

pub async fn post_delete_confirm(
    State(s): State<AppState>,
    Json(b): Json<DeleteConfirmBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    let out = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let r = filereview_core::deletion::delete_files(&pool, &b.confirm_token)?;
        Ok(delete_result_to_value(r))
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    Ok(Json(out))
}

// ---------------------------------------------------------------------------
// GET /api/scan/events  — SSE stream of scan progress events
// ---------------------------------------------------------------------------

pub async fn scan_events(
    State(s): State<AppState>,
) -> Sse<impl futures_util::Stream<Item = Result<Event, std::convert::Infallible>>> {
    let rx = s.tx.subscribe();
    let stream = tokio_stream::wrappers::BroadcastStream::new(rx).filter_map(|r| async move {
        r.ok().map(|v| Ok(Event::default().data(v.to_string())))
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}

// ---------------------------------------------------------------------------
// Mapping helpers for hand-mapped types
// ---------------------------------------------------------------------------

fn quarantine_result_to_value(r: filereview_core::quarantine::QuarantineResult) -> Value {
    serde_json::json!({
        "batch_id": r.batch_id,
        "moved": r.moved.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>(),
        "failed": r.failed.iter().map(|(p, e)| serde_json::json!({
            "path": p.to_string_lossy().into_owned(),
            "error": e,
        })).collect::<Vec<_>>(),
    })
}

fn restore_result_to_value(r: filereview_core::quarantine::RestoreResult) -> Value {
    serde_json::json!({
        "restored": r.restored.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>(),
        "failed": r.failed.iter().map(|(p, e)| serde_json::json!({
            "path": p.to_string_lossy().into_owned(),
            "error": e,
        })).collect::<Vec<_>>(),
    })
}

fn delete_result_to_value(r: filereview_core::deletion::DeleteResult) -> Value {
    serde_json::json!({
        "deleted": r.deleted.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>(),
        "failed": r.failed.iter().map(|(p, e)| serde_json::json!({
            "path": p.to_string_lossy().into_owned(),
            "error": e,
        })).collect::<Vec<_>>(),
    })
}

// ---------------------------------------------------------------------------
// POST /api/describe/generate  { "path": "..." }
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct GenerateBody {
    pub path: String,
}

pub async fn describe_generate(
    State(s): State<AppState>,
    Json(b): Json<GenerateBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    let out = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let r = filereview_core::describe::generate_description(
            &pool,
            std::path::Path::new(&b.path),
        )?;
        Ok(serde_json::to_value(r)?)
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    Ok(Json(out))
}

// ---------------------------------------------------------------------------
// POST /api/describe/many  { "where_sql": "...", "limit"?: N }
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct DescribeManyBody {
    pub where_sql: String,
    pub limit: Option<usize>,
}

pub async fn describe_many(
    State(s): State<AppState>,
    Json(b): Json<DescribeManyBody>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    let out = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let rs = filereview_core::describe::describe_many(
            &pool,
            &b.where_sql,
            b.limit.unwrap_or(20),
        )?;
        Ok(serde_json::to_value(rs)?)
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    Ok(Json(out))
}

// ---------------------------------------------------------------------------
// GET  /api/config
// POST /api/config  { full AiConfig JSON }
// ---------------------------------------------------------------------------

pub async fn config_get(
    State(_s): State<AppState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let cfg = filereview_core::config::load_or_create().map_err(err)?;
    Ok(Json(serde_json::to_value(cfg).map_err(err)?))
}

pub async fn config_set(
    State(_s): State<AppState>,
    Json(b): Json<Value>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let cfg: filereview_core::config::AiConfig =
        serde_json::from_value(b).map_err(err)?;
    filereview_core::config::save(&cfg).map_err(err)?;
    Ok(Json(serde_json::to_value(cfg).map_err(err)?))
}

// ---------------------------------------------------------------------------

fn file_row_to_value(row: filereview_core::model::FileRow) -> Value {
    serde_json::json!({
        "path":           row.path.to_string_lossy().into_owned(),
        "parent_dir":     row.parent_dir.to_string_lossy().into_owned(),
        "name":           row.name,
        "extension":      row.extension,
        "mime":           row.mime,
        "size_bytes":     row.size_bytes,
        "created":        row.created,
        "modified":       row.modified,
        "accessed":       row.accessed,
        "owner_uid":      row.owner_uid,
        "owner_name":     row.owner_name,
        "sha256":         row.sha256,
        "ai_description": row.ai_description,
        "last_scanned":   row.last_scanned,
    })
}
