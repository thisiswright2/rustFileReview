use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use filereview_core::{db, deletion, describe, duplicates, quarantine, query, roots, scan, similar_names};
use std::path::PathBuf;

fn db_path() -> Result<PathBuf> {
    let base = dirs::data_dir().context("no data dir")?;
    Ok(base.join("filereview/filereview.db"))
}

#[derive(Parser)]
#[command(name = "filereview-cli")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    Init,
    Roots {
        #[command(subcommand)]
        op: RootsOp,
    },
    Scan {
        path: Option<PathBuf>,
        #[arg(long)]
        no_gc: bool,
    },
    Duplicates {
        #[arg(long, default_value_t = 0)]
        min_size: i64,
    },
    SimilarNames {
        path: Option<PathBuf>,
    },
    Query {
        r#where: String,
        #[arg(long, default_value_t = 100)]
        limit: i64,
    },
    Annotate {
        path: PathBuf,
        description: String,
    },
    Quarantine {
        paths: Vec<PathBuf>,
        #[arg(long, default_value = "")]
        reason: String,
    },
    Restore {
        batch_id: String,
    },
    ListQuarantine {
        #[arg(long)]
        all: bool,
    },
    PrepareDelete {
        paths: Vec<PathBuf>,
    },
    DeleteFiles {
        token: String,
    },
    Stats,
    Describe {
        path: PathBuf,
        #[arg(long)]
        ai: bool,
    },
    GenerateDescription {
        path: PathBuf,
    },
    DescribeMany {
        r#where: String,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    Config {
        #[command(subcommand)]
        op: ConfigOp,
    },
}

#[derive(Subcommand)]
enum RootsOp {
    List,
    Add { path: PathBuf },
    Remove { path: PathBuf },
}

#[derive(Subcommand)]
enum ConfigOp {
    Show,
    SetProvider { name: String },
    SetModel { model: String },
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .init();
    let cli = Cli::parse();
    let pool = db::open(&db_path()?)?;
    match cli.cmd {
        Cmd::Init => println!("db at {}", db_path()?.display()),
        Cmd::Roots { op } => match op {
            RootsOp::List => println!(
                "{}",
                serde_json::to_string_pretty(&roots::list_scan_roots(&pool)?)?
            ),
            RootsOp::Add { path } => println!(
                "{}",
                serde_json::to_string_pretty(&roots::add_scan_root(&pool, &path)?)?
            ),
            RootsOp::Remove { path } => roots::remove_scan_root(&pool, &path)?,
        },
        Cmd::Scan { path, no_gc } => {
            // --no-gc flag means Some(false); absence means None (network-aware default).
            let explicit_gc = if no_gc { Some(false) } else { None };
            match path {
                Some(p) => {
                    let opts = scan::ScanOptions::for_root(&p, explicit_gc);
                    let r = scan::scan(&pool, &p, &opts)?;
                    println!(
                        "{} files seen ({} added, {} updated, {} removed) in {:.1}s",
                        r.files_seen,
                        r.files_added,
                        r.files_updated,
                        r.files_removed,
                        r.elapsed_seconds
                    );
                }
                None => {
                    for root in roots::list_scan_roots(&pool)? {
                        let opts = scan::ScanOptions::for_root(&root.root, explicit_gc);
                        let r = scan::scan(&pool, &root.root, &opts)?;
                        println!(
                            "{}: {} seen ({} added, {} updated, {} removed) in {:.1}s",
                            root.root.display(),
                            r.files_seen,
                            r.files_added,
                            r.files_updated,
                            r.files_removed,
                            r.elapsed_seconds
                        );
                    }
                }
            }
        }
        Cmd::Duplicates { min_size } => {
            let groups = duplicates::find_duplicates(&pool, min_size)?;
            println!("{}", serde_json::to_string_pretty(&groups)?);
        }
        Cmd::SimilarNames { path } => {
            let groups = similar_names::find_similar_names(&pool, path.as_deref())?;
            println!("{}", serde_json::to_string_pretty(&groups)?);
        }
        Cmd::Query { r#where, limit } => {
            let rows = query::query(&pool, &r#where, limit)?;
            let json: Vec<_> = rows
                .iter()
                .map(|r| {
                    serde_json::json!({
                        "path": r.path,
                        "size_bytes": r.size_bytes,
                        "modified": r.modified,
                        "extension": r.extension,
                        "mime": r.mime,
                        "ai_description": r.ai_description
                    })
                })
                .collect();
            println!("{}", serde_json::to_string_pretty(&json)?);
        }
        Cmd::Annotate { path, description } => {
            describe::annotate_file(&pool, &path, &description)?
        }
        Cmd::Quarantine { paths, reason } => {
            let r = quarantine::quarantine_files(&pool, &paths, &reason)?;
            println!(
                "batch_id: {}  moved: {}  failed: {}",
                r.batch_id,
                r.moved.len(),
                r.failed.len()
            );
            for (p, e) in r.failed {
                eprintln!("  fail {}: {}", p.display(), e);
            }
        }
        Cmd::Restore { batch_id } => {
            let r = quarantine::restore_from_quarantine(&pool, &batch_id)?;
            println!("restored: {}  failed: {}", r.restored.len(), r.failed.len());
        }
        Cmd::ListQuarantine { all } => {
            let list = quarantine::list_quarantine(&pool, !all)?;
            println!("{}", serde_json::to_string_pretty(&list)?);
        }
        Cmd::PrepareDelete { paths } => {
            let tok = deletion::prepare_delete(&pool, &paths)?;
            println!("{}", serde_json::to_string_pretty(&tok)?);
        }
        Cmd::DeleteFiles { token } => {
            let r = deletion::delete_files(&pool, &token)?;
            println!("deleted: {}  failed: {}", r.deleted.len(), r.failed.len());
            for (p, e) in r.failed {
                eprintln!("  fail {}: {}", p.display(), e);
            }
        }
        Cmd::Stats => {
            let conn = pool
                .0
                .get()
                .map_err(|e| anyhow::anyhow!("pool: {e}"))?;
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
            println!("files: {}  bytes: {}  hashed: {}", files, bytes, hashed);
        }
        Cmd::Describe { path, ai } => {
            let depth = if ai {
                describe::DescribeDepth::Ai { cap_bytes: 32 * 1024 }
            } else {
                describe::DescribeDepth::Peek
            };
            let v = describe::describe_file(&pool, &path, depth)?;
            println!("{}", serde_json::to_string_pretty(&v)?);
        }
        Cmd::GenerateDescription { path } => {
            let r = describe::generate_description(&pool, &path)?;
            println!("{}", serde_json::to_string_pretty(&r)?);
        }
        Cmd::DescribeMany { r#where, limit } => {
            let rs = describe::describe_many(&pool, &r#where, limit)?;
            println!("{}", serde_json::to_string_pretty(&rs)?);
        }
        Cmd::Config { op } => {
            use filereview_core::config::*;
            let mut cfg = load_or_create()?;
            match op {
                ConfigOp::Show => println!("{}", serde_json::to_string_pretty(&cfg)?),
                ConfigOp::SetProvider { name } => {
                    cfg.provider = name;
                    save(&cfg)?;
                }
                ConfigOp::SetModel { model } => {
                    cfg.ollama.model = model;
                    save(&cfg)?;
                }
            }
        }
    }
    Ok(())
}
