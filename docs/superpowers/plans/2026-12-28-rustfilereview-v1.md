# RustFileReview v1 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build a Rust app that catalogs user files on macOS (local disks and SMB-mounted Windows shares) into a SQLite database, finds duplicates with keeper/delete verdicts, extracts format-specific metadata, and exposes both a local web UI and an MCP server so Claude Code and a human can drive it.

**Architecture:** Cargo workspace with one shared core library (`filereview-core`) and one shared extraction library (`filereview-extract`), consumed by three thin binaries: `filereview-mcp` (stdio MCP server), `filereview-web` (axum HTTP + embedded SPA), `filereview-cli` (direct invocation). All destructive actions are two-step (prepare/confirm) and go through the macOS Trash — never permanent delete.

**Tech Stack:** Rust 2024 (MSRV 1.82+), SQLite (`rusqlite` + `r2d2_sqlite`), `jwalk` (parallel walker), `sha2` (hashing), `infer` (MIME magic), `users` (uid→name), `trash` (cross-platform Trash), `kamadak-exif` + `image`, `lofty` (audio), `mp4parse` + `matroska` (video), `lopdf`, `calamine`, `zip` + `quick-xml` (Office/iWork), `rmcp` (MCP SDK), `axum` + `tower-http` + `tokio` (web), `serde` + `serde_json`, `thiserror` + `anyhow`, `tracing` + `tracing-subscriber`.

**Spec reference:** `docs/superpowers/specs/2026-12-28-rustfilereview-design.md` (canonical for everything below).

## Global Constraints

- **OS target:** macOS only for v1. Code uses `cfg(target_os)` so Windows can be added later; do not write Windows-only code paths in v1.
- **Rust edition:** 2024, MSRV 1.85 (edition 2024 was stabilized in 1.85). The spec says "1.82 or current stable at implementation time" — 1.85 is the effective floor because edition 2024 requires it.
- **Workspace root:** `/Users/shane.wright/Documents/rustFileReview/`.
- **DB location:** `~/Library/Application Support/filereview/filereview.db` (WAL mode).
- **Web bind:** `127.0.0.1:4280` only — never `0.0.0.0`.
- **Deletion:** only via `trash` crate; `std::fs::remove_file` and `std::fs::remove_dir_all` MUST NOT appear in any code path that touches user files. `grep -rn 'remove_file\|remove_dir_all' crates/` should only match test cleanup of `tempfile::TempDir` scopes.
- **Hard-coded excludes** enforced in both scanning and acting. See spec §"Scope: User Content Only".
- **Token TTL:** `delete_tokens.created_at + 300s` (5 minutes).
- **Content snippet cap for `describe_file(ai)`:** 32 KB.
- **Per-file hash timeout on network volumes:** 60 s default.
- **Deep-extractor size skip on network volumes:** 100 MB default.
- **Commit style:** conventional commits (`feat:`, `fix:`, `test:`, `chore:`, `refactor:`, `docs:`). One task = one commit unless the task explicitly splits them.
- **Testing:** every task's deliverable has at least one happy-path test and one failure-path test before it is marked done.

## File Structure

```
/Users/shane.wright/Documents/rustFileReview/
├── Cargo.toml                                        # workspace manifest
├── rust-toolchain.toml                               # pins stable MSRV
├── rustfmt.toml
├── clippy.toml
├── .gitignore
├── crates/
│   ├── filereview-core/
│   │   ├── Cargo.toml
│   │   ├── migrations/0001_init.sql
│   │   └── src/
│   │       ├── lib.rs                                # re-exports + init_tracing
│   │       ├── error.rs                              # thiserror enum
│   │       ├── model.rs                              # FileRow, ScanRoot, DuplicateGroup, CopyVerdict, QuarantineEntry, DeleteToken
│   │       ├── paths.rs                              # normalize_path, volume_root, is_network_volume, is_readonly_volume
│   │       ├── safety.rs                             # default_excludes, is_excluded, validate_select_where
│   │       ├── db.rs                                 # DbPool, open(), run_migrations()
│   │       ├── roots.rs                              # list_scan_roots, add_scan_root, remove_scan_root
│   │       ├── scan.rs                               # scan(root, opts) using jwalk
│   │       ├── hash.rs                               # hash_candidates (lazy)
│   │       ├── duplicates.rs                         # find_duplicates + keeper ranking
│   │       ├── similar_names.rs                      # find_similar_names
│   │       ├── query.rs                              # validated query()
│   │       ├── describe.rs                           # describe_file(peek|ai), annotate_file (dispatches extract)
│   │       ├── quarantine.rs                         # quarantine_files, restore_from_quarantine, list_quarantine
│   │       └── deletion.rs                           # prepare_delete, delete_files
│   ├── filereview-extract/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs                                # Extractor trait, dispatch_by_mime
│   │       ├── generic.rs
│   │       ├── images.rs
│   │       ├── audio.rs
│   │       ├── video.rs
│   │       ├── pdf.rs
│   │       ├── excel.rs
│   │       ├── office.rs                             # Word/iWork (zip + quick-xml)
│   │       ├── text.rs
│   │       └── archives.rs
│   ├── filereview-cli/
│   │   ├── Cargo.toml
│   │   └── src/main.rs                               # clap subcommands
│   ├── filereview-mcp/
│   │   ├── Cargo.toml
│   │   └── src/main.rs                               # rmcp stdio server
│   └── filereview-web/
│       ├── Cargo.toml
│       ├── assets/
│       │   ├── index.html
│       │   ├── app.css
│       │   └── app.js
│       └── src/
│           ├── main.rs
│           └── routes.rs
└── docs/
    └── superpowers/
        ├── specs/2026-12-28-rustfilereview-design.md
        └── plans/2026-12-28-rustfilereview-v1.md
```

---

# Milestone 0 — Workspace scaffolding

End state: `cargo build --workspace` succeeds with empty crates. CI-ready formatting and lint config in place.

## Task 0.1: Create the Cargo workspace and placeholder crates

**Files:**
- Create: `Cargo.toml` (workspace)
- Create: `rust-toolchain.toml`
- Create: `rustfmt.toml`
- Create: `clippy.toml`
- Create: `.gitignore`
- Create: `crates/filereview-core/Cargo.toml`
- Create: `crates/filereview-core/src/lib.rs`
- Create: `crates/filereview-extract/Cargo.toml`
- Create: `crates/filereview-extract/src/lib.rs`
- Create: `crates/filereview-cli/Cargo.toml`
- Create: `crates/filereview-cli/src/main.rs`
- Create: `crates/filereview-mcp/Cargo.toml`
- Create: `crates/filereview-mcp/src/main.rs`
- Create: `crates/filereview-web/Cargo.toml`
- Create: `crates/filereview-web/src/main.rs`

**Interfaces:**
- Produces: a buildable workspace. No library APIs yet.

- [ ] **Step 1: Initialize git repo**

```bash
cd /Users/shane.wright/Documents/rustFileReview
git init
```

- [ ] **Step 2: Write `rust-toolchain.toml`**

```toml
[toolchain]
channel = "stable"
components = ["clippy", "rustfmt"]
```

- [ ] **Step 3: Write `.gitignore`**

```
/target
**/*.rs.bk
Cargo.lock.bak
.DS_Store
```

- [ ] **Step 4: Write `rustfmt.toml`**

```toml
edition = "2024"
max_width = 100
```

- [ ] **Step 5: Write `clippy.toml`**

```toml
avoid-breaking-exported-api = false
```

- [ ] **Step 6: Write workspace `Cargo.toml`**

```toml
[workspace]
resolver = "2"
members = [
    "crates/filereview-core",
    "crates/filereview-extract",
    "crates/filereview-cli",
    "crates/filereview-mcp",
    "crates/filereview-web",
]

[workspace.package]
version = "0.1.0"
edition = "2024"
rust-version = "1.85"
license = "MIT"

[workspace.dependencies]
anyhow = "1"
thiserror = "2"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter"] }
tempfile = "3"
```

- [ ] **Step 7: Create `crates/filereview-core/Cargo.toml`**

```toml
[package]
name = "filereview-core"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true

[dependencies]
anyhow.workspace = true
thiserror.workspace = true
serde.workspace = true
serde_json.workspace = true
tracing.workspace = true

[dev-dependencies]
tempfile.workspace = true
```

- [ ] **Step 8: Create `crates/filereview-core/src/lib.rs`**

```rust
//! Core library for RustFileReview.
```

- [ ] **Step 9: Repeat Cargo.toml + lib.rs/main.rs for the other four crates**

`crates/filereview-extract/Cargo.toml`:

```toml
[package]
name = "filereview-extract"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true

[dependencies]
anyhow.workspace = true
serde.workspace = true
serde_json.workspace = true
tracing.workspace = true

[dev-dependencies]
tempfile.workspace = true
```

`crates/filereview-extract/src/lib.rs`:

```rust
//! Format-specific metadata extractors.
```

`crates/filereview-cli/Cargo.toml`:

```toml
[package]
name = "filereview-cli"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true

[[bin]]
name = "filereview-cli"
path = "src/main.rs"

[dependencies]
anyhow.workspace = true
tracing.workspace = true
tracing-subscriber.workspace = true
filereview-core = { path = "../filereview-core" }
filereview-extract = { path = "../filereview-extract" }
```

`crates/filereview-cli/src/main.rs`:

```rust
fn main() {
    println!("filereview-cli placeholder");
}
```

`crates/filereview-mcp/Cargo.toml`:

```toml
[package]
name = "filereview-mcp"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true

[[bin]]
name = "filereview-mcp"
path = "src/main.rs"

[dependencies]
anyhow.workspace = true
tracing.workspace = true
tracing-subscriber.workspace = true
filereview-core = { path = "../filereview-core" }
filereview-extract = { path = "../filereview-extract" }
```

`crates/filereview-mcp/src/main.rs`:

```rust
fn main() {
    println!("filereview-mcp placeholder");
}
```

`crates/filereview-web/Cargo.toml`:

```toml
[package]
name = "filereview-web"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true

[[bin]]
name = "filereview-web"
path = "src/main.rs"

[dependencies]
anyhow.workspace = true
tracing.workspace = true
tracing-subscriber.workspace = true
filereview-core = { path = "../filereview-core" }
filereview-extract = { path = "../filereview-extract" }
```

`crates/filereview-web/src/main.rs`:

```rust
fn main() {
    println!("filereview-web placeholder");
}
```

- [ ] **Step 10: Verify the workspace builds**

Run: `cargo build --workspace`
Expected: `Compiling ... Finished dev [unoptimized + debuginfo] target(s)` — no errors.

- [ ] **Step 11: Verify formatting and clippy clean**

Run: `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings`
Expected: no output, exit code 0.

- [ ] **Step 12: Commit**

```bash
git add .
git commit -m "chore: scaffold cargo workspace with five crates"
```

---

# Milestone 1 — Safety primitives

End state: `filereview-core::safety` + `filereview-core::paths` are complete and tested. No DB yet; these are pure functions.

## Task 1.1: Path normalization and volume introspection

**Files:**
- Create: `crates/filereview-core/src/paths.rs`
- Create: `crates/filereview-core/src/error.rs`
- Modify: `crates/filereview-core/src/lib.rs`
- Test: inline `#[cfg(test)] mod tests` in `paths.rs`

**Interfaces:**
- Consumes: nothing (new module).
- Produces:
  - `pub fn normalize_path(p: &Path) -> Result<PathBuf, FrError>` — absolute, canonical if the path exists; otherwise absolute lexically normalized (no symlink follow for non-existent paths).
  - `pub fn volume_root(p: &Path) -> Result<PathBuf, FrError>` — on macOS: `/` for local paths, `/Volumes/<share>` for mounted paths under `/Volumes/`.
  - `pub fn is_network_volume(p: &Path) -> bool` — `statfs` check: true if `MNT_LOCAL` flag is NOT set.
  - `pub fn is_readonly_volume(p: &Path) -> bool` — `statfs` check for `MNT_RDONLY`.
  - `pub enum FrError { Io(std::io::Error), Path(String), ... }` — thiserror enum, extended throughout.

- [ ] **Step 1: Add `libc` to `filereview-core/Cargo.toml` dependencies**

```toml
# in [dependencies]
libc = "0.2"
```

- [ ] **Step 2: Create `src/error.rs`**

```rust
use std::io;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum FrError {
    #[error("io error: {0}")]
    Io(#[from] io::Error),

    #[error("path error: {0}")]
    Path(String),

    #[error("safety violation: {0}")]
    Safety(String),

    #[error("db error: {0}")]
    Db(String),

    #[error("invalid input: {0}")]
    Invalid(String),

    #[error("not found: {0}")]
    NotFound(String),
}

pub type FrResult<T> = Result<T, FrError>;
```

- [ ] **Step 3: Create `src/paths.rs` with failing tests first**

```rust
use crate::error::{FrError, FrResult};
use std::path::{Component, Path, PathBuf};

pub fn normalize_path(p: &Path) -> FrResult<PathBuf> {
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()?.join(p)
    };
    if let Ok(canon) = abs.canonicalize() {
        return Ok(canon);
    }
    let mut out = PathBuf::new();
    for comp in abs.components() {
        match comp {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            _ => out.push(comp.as_os_str()),
        }
    }
    Ok(out)
}

pub fn volume_root(p: &Path) -> FrResult<PathBuf> {
    let p = normalize_path(p)?;
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix("/Volumes/") {
        let name = rest.split('/').next().ok_or_else(|| FrError::Path(format!("bad volume path: {}", s)))?;
        if name.is_empty() {
            return Err(FrError::Path(format!("empty volume name: {}", s)));
        }
        Ok(PathBuf::from(format!("/Volumes/{}", name)))
    } else {
        Ok(PathBuf::from("/"))
    }
}

#[cfg(target_os = "macos")]
pub fn is_network_volume(p: &Path) -> bool {
    statfs_flag(p, libc::MNT_LOCAL).map(|f| !f).unwrap_or(false)
}

#[cfg(not(target_os = "macos"))]
pub fn is_network_volume(_p: &Path) -> bool { false }

#[cfg(target_os = "macos")]
pub fn is_readonly_volume(p: &Path) -> bool {
    statfs_flag(p, libc::MNT_RDONLY).unwrap_or(false)
}

#[cfg(not(target_os = "macos"))]
pub fn is_readonly_volume(_p: &Path) -> bool { false }

#[cfg(target_os = "macos")]
fn statfs_flag(p: &Path, flag: u32) -> Option<bool> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c = CString::new(p.as_os_str().as_bytes()).ok()?;
    unsafe {
        let mut buf: libc::statfs = std::mem::zeroed();
        if libc::statfs(c.as_ptr(), &mut buf) != 0 {
            return None;
        }
        Some((buf.f_flags & flag) != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn volume_root_local() {
        let v = volume_root(&PathBuf::from("/Users/anyone/Documents/x")).unwrap();
        assert_eq!(v, PathBuf::from("/"));
    }

    #[test]
    fn volume_root_network() {
        // /Volumes/companyshare/dir — path does not need to exist for this test
        let v = volume_root(&PathBuf::from("/Volumes/companyshare/dir/deep")).unwrap();
        assert_eq!(v, PathBuf::from("/Volumes/companyshare"));
    }

    #[test]
    fn volume_root_rejects_bare_volumes() {
        let r = volume_root(&PathBuf::from("/Volumes/"));
        assert!(r.is_err());
    }

    #[test]
    fn normalize_removes_dotdot() {
        let n = normalize_path(&PathBuf::from("/tmp/a/../b/c")).unwrap();
        assert_eq!(n, PathBuf::from("/tmp/b/c"));
    }
}
```

- [ ] **Step 4: Wire `paths` and `error` into `lib.rs`**

```rust
//! Core library for RustFileReview.

pub mod error;
pub mod paths;

pub use error::{FrError, FrResult};
```

- [ ] **Step 5: Run tests to verify they pass**

Run: `cargo test -p filereview-core`
Expected: `test paths::tests::volume_root_local ... ok`, `volume_root_network ... ok`, `volume_root_rejects_bare_volumes ... ok`, `normalize_removes_dotdot ... ok`.

- [ ] **Step 6: Commit**

```bash
git add crates/filereview-core
git commit -m "feat(core): path normalization and volume introspection"
```

## Task 1.2: Hard-coded excludes and SQL validator

**Files:**
- Create: `crates/filereview-core/src/safety.rs`
- Modify: `crates/filereview-core/src/lib.rs`

**Interfaces:**
- Consumes: `paths::normalize_path`.
- Produces:
  - `pub fn default_excludes(home: &Path) -> ExcludeSet`
  - `pub struct ExcludeSet { prefixes: Vec<PathBuf>, segments: Vec<String>, segment_suffixes: Vec<String>, skip_files: Vec<String> }`
  - `pub fn is_excluded(path: &Path, set: &ExcludeSet) -> bool`
  - `pub fn is_skipped_file(name: &str, set: &ExcludeSet) -> bool`
  - `pub fn validate_select_where(where_sql: &str) -> FrResult<()>`

- [ ] **Step 1: Write failing tests in a new file**

Create `crates/filereview-core/src/safety.rs` with just the tests first:

```rust
use crate::error::{FrError, FrResult};
use std::path::{Path, PathBuf};

pub struct ExcludeSet {
    pub prefixes: Vec<PathBuf>,
    pub segments: Vec<String>,
    pub segment_suffixes: Vec<String>,
    pub skip_files: Vec<String>,
}

pub fn default_excludes(home: &Path) -> ExcludeSet { unimplemented!() }
pub fn is_excluded(path: &Path, set: &ExcludeSet) -> bool { unimplemented!() }
pub fn is_skipped_file(name: &str, set: &ExcludeSet) -> bool { unimplemented!() }
pub fn validate_select_where(where_sql: &str) -> FrResult<()> { unimplemented!() }

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> PathBuf { PathBuf::from("/Users/tester") }

    #[test]
    fn system_paths_excluded() {
        let set = default_excludes(&home());
        assert!(is_excluded(Path::new("/System/Library/foo"), &set));
        assert!(is_excluded(Path::new("/Library/Preferences/x"), &set));
        assert!(is_excluded(Path::new("/Applications/Safari.app/Contents/x"), &set));
        assert!(is_excluded(Path::new("/usr/local/bin/x"), &set));
    }

    #[test]
    fn user_library_excluded() {
        let set = default_excludes(&home());
        assert!(is_excluded(Path::new("/Users/tester/Library/Containers/x"), &set));
    }

    #[test]
    fn user_documents_allowed() {
        let set = default_excludes(&home());
        assert!(!is_excluded(Path::new("/Users/tester/Documents/a/b.txt"), &set));
    }

    #[test]
    fn node_modules_segment_excluded() {
        let set = default_excludes(&home());
        assert!(is_excluded(Path::new("/Users/tester/code/project/node_modules/foo"), &set));
    }

    #[test]
    fn app_bundle_suffix_excluded() {
        let set = default_excludes(&home());
        assert!(is_excluded(Path::new("/Users/tester/Downloads/Thing.app/Contents"), &set));
    }

    #[test]
    fn smb_cruft_excluded() {
        let set = default_excludes(&home());
        assert!(is_excluded(Path::new("/Volumes/share/$RECYCLE.BIN/x"), &set));
        assert!(is_excluded(Path::new("/Volumes/share/System Volume Information/x"), &set));
    }

    #[test]
    fn sidecar_files_skipped() {
        let set = default_excludes(&home());
        assert!(is_skipped_file(".DS_Store", &set));
        assert!(is_skipped_file("desktop.ini", &set));
        assert!(is_skipped_file("Thumbs.db", &set));
        assert!(!is_skipped_file("report.pdf", &set));
    }

    #[test]
    fn select_where_allows_normal_filter() {
        assert!(validate_select_where("extension = 'pdf' AND size_bytes > 1024").is_ok());
    }

    #[test]
    fn select_where_rejects_semicolon() {
        assert!(validate_select_where("1=1; DROP TABLE files").is_err());
    }

    #[test]
    fn select_where_rejects_drop() {
        assert!(validate_select_where("extension = 'pdf' DROP TABLE files").is_err());
    }

    #[test]
    fn select_where_rejects_comment() {
        assert!(validate_select_where("1=1 -- DROP TABLE").is_err());
        assert!(validate_select_where("1=1 /* comment */").is_err());
    }
}
```

- [ ] **Step 2: Add `mod safety;` to `lib.rs`**

```rust
//! Core library for RustFileReview.

pub mod error;
pub mod paths;
pub mod safety;

pub use error::{FrError, FrResult};
```

- [ ] **Step 3: Run tests to verify they fail with `unimplemented`**

Run: `cargo test -p filereview-core safety::`
Expected: all 10 tests panic with `not yet implemented`.

- [ ] **Step 4: Implement `default_excludes`, `is_excluded`, `is_skipped_file`, `validate_select_where`**

Replace the stubs in `safety.rs` with:

```rust
pub fn default_excludes(home: &Path) -> ExcludeSet {
    let prefixes_system: &[&str] = &[
        "/System", "/Library", "/Applications", "/private",
        "/usr", "/bin", "/sbin", "/opt", "/cores", "/dev", "/var", "/tmp",
    ];
    let mut prefixes: Vec<PathBuf> = prefixes_system.iter().map(PathBuf::from).collect();
    prefixes.push(home.join("Library"));
    prefixes.push(dirs_app_support_prefix(home));

    let segments: Vec<String> = [
        "node_modules", ".git", ".svn", ".hg", ".venv", "venv", "__pycache__",
        "target", "build", "dist", "Pods", ".gradle", ".next", ".cache",
        "$Recycle.Bin", "$RECYCLE.BIN", "System Volume Information",
        ".TemporaryItems", "Network Trash Folder", ".Spotlight-V100",
        ".Trashes", ".fseventsd", ".DocumentRevisions-V100",
        ".filereview_quarantine",
    ].iter().map(|s| s.to_string()).collect();

    let segment_suffixes: Vec<String> =
        [".app", ".framework", ".bundle"].iter().map(|s| s.to_string()).collect();

    let skip_files: Vec<String> =
        [".DS_Store", "desktop.ini", "Thumbs.db", "Icon\r"]
        .iter().map(|s| s.to_string()).collect();

    ExcludeSet { prefixes, segments, segment_suffixes, skip_files }
}

fn dirs_app_support_prefix(home: &Path) -> PathBuf {
    home.join("Library/Application Support/filereview")
}

pub fn is_excluded(path: &Path, set: &ExcludeSet) -> bool {
    // Prefix match (case-insensitive)
    let p_lower = path.to_string_lossy().to_lowercase();
    for pref in &set.prefixes {
        let pref_lower = pref.to_string_lossy().to_lowercase();
        if p_lower == pref_lower || p_lower.starts_with(&format!("{}/", pref_lower)) {
            return true;
        }
    }
    // Any path component matches a segment or has an excluded suffix
    for comp in path.components() {
        let os = comp.as_os_str().to_string_lossy();
        let os_lower = os.to_lowercase();
        if set.segments.iter().any(|s| s.to_lowercase() == os_lower) {
            return true;
        }
        if set.segment_suffixes.iter().any(|sfx| os_lower.ends_with(sfx)) {
            return true;
        }
    }
    false
}

pub fn is_skipped_file(name: &str, set: &ExcludeSet) -> bool {
    set.skip_files.iter().any(|s| s == name)
}

pub fn validate_select_where(where_sql: &str) -> FrResult<()> {
    let lower = where_sql.to_lowercase();
    let banned_tokens = [
        ";", "--", "/*", "*/",
        "pragma", "attach", "detach",
        "create", "drop", "alter",
        "insert", "update", "delete",
    ];
    for t in banned_tokens {
        if lower.contains(t) {
            return Err(FrError::Invalid(format!("where clause rejected: contains '{t}'")));
        }
    }
    Ok(())
}
```

- [ ] **Step 5: Run tests to verify they pass**

Run: `cargo test -p filereview-core safety::`
Expected: all 10 tests pass.

- [ ] **Step 6: Clippy clean**

Run: `cargo clippy -p filereview-core --all-targets -- -D warnings`
Expected: no warnings.

- [ ] **Step 7: Commit**

```bash
git add crates/filereview-core
git commit -m "feat(core): hard-coded excludes and SELECT WHERE validator"
```

---

# Milestone 2 — Database foundation

End state: SQLite DB opens, migrations run, `scan_roots` CRUD works.

## Task 2.1: Schema migration runner + schema v1

**Files:**
- Create: `crates/filereview-core/migrations/0001_init.sql`
- Create: `crates/filereview-core/src/db.rs`
- Modify: `crates/filereview-core/Cargo.toml` (add deps)
- Modify: `crates/filereview-core/src/lib.rs`

**Interfaces:**
- Produces:
  - `pub struct DbPool(pub r2d2::Pool<SqliteConnectionManager>)`
  - `pub fn open(path: &Path) -> FrResult<DbPool>` — opens WAL-mode SQLite at `path`, runs migrations, returns pool.
  - `pub fn open_in_memory() -> FrResult<DbPool>` — for tests.

- [ ] **Step 1: Add deps to `filereview-core/Cargo.toml`**

```toml
# in [dependencies]
rusqlite = { version = "0.32", features = ["bundled"] }
r2d2 = "0.8"
r2d2_sqlite = "0.25"
include_dir = "0.7"
```

- [ ] **Step 2: Write schema SQL**

Create `crates/filereview-core/migrations/0001_init.sql`:

```sql
CREATE TABLE IF NOT EXISTS schema_version (
    version INTEGER PRIMARY KEY
);

CREATE TABLE IF NOT EXISTS files (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    path            TEXT NOT NULL UNIQUE,
    parent_dir      TEXT NOT NULL,
    name            TEXT NOT NULL,
    extension       TEXT,
    mime            TEXT,
    size_bytes      INTEGER NOT NULL,
    created         REAL NOT NULL,
    modified        REAL NOT NULL,
    accessed        REAL NOT NULL,
    owner_uid       INTEGER,
    owner_name      TEXT,
    sha256          TEXT,
    metadata_json   TEXT,
    ai_description  TEXT,
    last_scanned    REAL NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_files_sha256    ON files(sha256) WHERE sha256 IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_files_extension ON files(extension);
CREATE INDEX IF NOT EXISTS idx_files_mime      ON files(mime);
CREATE INDEX IF NOT EXISTS idx_files_size      ON files(size_bytes);
CREATE INDEX IF NOT EXISTS idx_files_modified  ON files(modified);
CREATE INDEX IF NOT EXISTS idx_files_parent    ON files(parent_dir);

CREATE TABLE IF NOT EXISTS scan_roots (
    root                TEXT PRIMARY KEY,
    added_at            REAL NOT NULL,
    last_scan_started   REAL,
    last_scan_completed REAL,
    is_network          INTEGER NOT NULL DEFAULT 0,
    is_readonly         INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS quarantine (
    manifest_id     INTEGER PRIMARY KEY AUTOINCREMENT,
    batch_id        TEXT NOT NULL,
    moved_at        REAL NOT NULL,
    original_path   TEXT NOT NULL,
    quarantine_path TEXT NOT NULL,
    reason          TEXT,
    restored_at     REAL,
    deleted_at      REAL
);
CREATE INDEX IF NOT EXISTS idx_quarantine_batch ON quarantine(batch_id);

CREATE TABLE IF NOT EXISTS delete_tokens (
    token        TEXT PRIMARY KEY,
    created_at   REAL NOT NULL,
    paths_json   TEXT NOT NULL,
    consumed_at  REAL
);

INSERT OR IGNORE INTO schema_version (version) VALUES (1);
```

- [ ] **Step 3: Write failing tests in `db.rs`**

Create `crates/filereview-core/src/db.rs`:

```rust
use crate::error::{FrError, FrResult};
use r2d2::Pool;
use r2d2_sqlite::SqliteConnectionManager;
use rusqlite::OpenFlags;
use std::path::Path;

pub struct DbPool(pub Pool<SqliteConnectionManager>);

pub fn open(_path: &Path) -> FrResult<DbPool> { unimplemented!() }
pub fn open_in_memory() -> FrResult<DbPool> { unimplemented!() }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_create_tables() {
        let pool = open_in_memory().unwrap();
        let conn = pool.0.get().unwrap();
        let count: i64 = conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ('files','scan_roots','quarantine','delete_tokens','schema_version')",
            [], |r| r.get(0)
        ).unwrap();
        assert_eq!(count, 5);
    }

    #[test]
    fn schema_version_recorded() {
        let pool = open_in_memory().unwrap();
        let conn = pool.0.get().unwrap();
        let v: i64 = conn.query_row(
            "SELECT version FROM schema_version", [], |r| r.get(0)
        ).unwrap();
        assert_eq!(v, 1);
    }

    #[test]
    fn open_twice_idempotent() {
        let td = tempfile::tempdir().unwrap();
        let path = td.path().join("fr.db");
        drop(open(&path).unwrap());
        let pool = open(&path).unwrap();
        let conn = pool.0.get().unwrap();
        let v: i64 = conn.query_row("SELECT version FROM schema_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, 1);
    }
}
```

- [ ] **Step 4: Run tests to confirm failure**

Run: `cargo test -p filereview-core db::`
Expected: panics with `not yet implemented`.

- [ ] **Step 5: Implement `open` and `open_in_memory`**

Replace the stubs:

```rust
const MIGRATION_0001: &str = include_str!("../migrations/0001_init.sql");

fn init_conn(conn: &mut rusqlite::Connection) -> FrResult<()> {
    conn.pragma_update(None, "journal_mode", "WAL").map_err(|e| FrError::Db(e.to_string()))?;
    conn.pragma_update(None, "foreign_keys", "ON").map_err(|e| FrError::Db(e.to_string()))?;
    conn.execute_batch(MIGRATION_0001).map_err(|e| FrError::Db(e.to_string()))?;
    Ok(())
}

pub fn open(path: &Path) -> FrResult<DbPool> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let manager = SqliteConnectionManager::file(path)
        .with_flags(OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_URI);
    let pool = Pool::builder().max_size(8).build(manager).map_err(|e| FrError::Db(e.to_string()))?;
    let mut conn = pool.get().map_err(|e| FrError::Db(e.to_string()))?;
    init_conn(&mut conn)?;
    Ok(DbPool(pool))
}

pub fn open_in_memory() -> FrResult<DbPool> {
    let manager = SqliteConnectionManager::memory();
    let pool = Pool::builder().max_size(1).build(manager).map_err(|e| FrError::Db(e.to_string()))?;
    let mut conn = pool.get().map_err(|e| FrError::Db(e.to_string()))?;
    init_conn(&mut conn)?;
    Ok(DbPool(pool))
}
```

- [ ] **Step 6: Add `pub mod db;` to `lib.rs`**

```rust
pub mod db;
```

- [ ] **Step 7: Run tests**

Run: `cargo test -p filereview-core db::`
Expected: 3 tests pass.

- [ ] **Step 8: Commit**

```bash
git add crates/filereview-core
git commit -m "feat(core): sqlite schema and WAL-mode pooled connection"
```

## Task 2.2: scan_roots CRUD

**Files:**
- Create: `crates/filereview-core/src/model.rs`
- Create: `crates/filereview-core/src/roots.rs`
- Modify: `crates/filereview-core/src/lib.rs`

**Interfaces:**
- Produces:
  - `pub struct ScanRoot { pub root: PathBuf, pub added_at: f64, pub last_scan_started: Option<f64>, pub last_scan_completed: Option<f64>, pub is_network: bool, pub is_readonly: bool }`
  - `pub fn list_scan_roots(pool: &DbPool) -> FrResult<Vec<ScanRoot>>`
  - `pub fn add_scan_root(pool: &DbPool, path: &Path) -> FrResult<ScanRoot>` — validates location (under `$HOME` OR under `/Volumes/<share>/`) and not excluded; probes `is_network`/`is_readonly`.
  - `pub fn remove_scan_root(pool: &DbPool, path: &Path) -> FrResult<()>`

- [ ] **Step 1: Create `model.rs` with `ScanRoot`**

```rust
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanRoot {
    pub root: PathBuf,
    pub added_at: f64,
    pub last_scan_started: Option<f64>,
    pub last_scan_completed: Option<f64>,
    pub is_network: bool,
    pub is_readonly: bool,
}
```

- [ ] **Step 2: Create `roots.rs` with failing tests**

```rust
use crate::db::DbPool;
use crate::error::{FrError, FrResult};
use crate::model::ScanRoot;
use crate::paths::{is_network_volume, is_readonly_volume, normalize_path};
use crate::safety::{default_excludes, is_excluded};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn list_scan_roots(_pool: &DbPool) -> FrResult<Vec<ScanRoot>> { unimplemented!() }
pub fn add_scan_root(_pool: &DbPool, _path: &Path) -> FrResult<ScanRoot> { unimplemented!() }
pub fn remove_scan_root(_pool: &DbPool, _path: &Path) -> FrResult<()> { unimplemented!() }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    fn home() -> PathBuf {
        PathBuf::from(std::env::var("HOME").unwrap())
    }

    #[test]
    fn add_then_list() {
        let pool = open_in_memory().unwrap();
        let td = tempfile::tempdir_in(home().join("Documents")).unwrap();
        let r = add_scan_root(&pool, td.path()).unwrap();
        assert_eq!(r.root, normalize_path(td.path()).unwrap());
        let list = list_scan_roots(&pool).unwrap();
        assert_eq!(list.len(), 1);
    }

    #[test]
    fn reject_excluded() {
        let pool = open_in_memory().unwrap();
        let r = add_scan_root(&pool, Path::new("/System"));
        assert!(matches!(r, Err(FrError::Safety(_))));
    }

    #[test]
    fn reject_outside_home_and_volumes() {
        let pool = open_in_memory().unwrap();
        let r = add_scan_root(&pool, Path::new("/opt/local/x"));
        assert!(matches!(r, Err(FrError::Safety(_))));
    }

    #[test]
    fn remove_removes() {
        let pool = open_in_memory().unwrap();
        let td = tempfile::tempdir_in(home().join("Documents")).unwrap();
        add_scan_root(&pool, td.path()).unwrap();
        remove_scan_root(&pool, td.path()).unwrap();
        assert!(list_scan_roots(&pool).unwrap().is_empty());
    }
}
```

- [ ] **Step 3: Confirm failure**

Run: `cargo test -p filereview-core roots::`
Expected: panics / fails.

- [ ] **Step 4: Implement**

```rust
fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64()
}

fn is_allowed_location(path: &Path) -> bool {
    let p = path.to_string_lossy();
    let home = std::env::var("HOME").unwrap_or_default();
    (!home.is_empty() && p.starts_with(&home)) || p.starts_with("/Volumes/")
}

pub fn list_scan_roots(pool: &DbPool) -> FrResult<Vec<ScanRoot>> {
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    let mut stmt = conn.prepare(
        "SELECT root, added_at, last_scan_started, last_scan_completed, is_network, is_readonly FROM scan_roots ORDER BY root"
    ).map_err(|e| FrError::Db(e.to_string()))?;
    let rows = stmt.query_map([], |r| {
        let root: String = r.get(0)?;
        Ok(ScanRoot {
            root: PathBuf::from(root),
            added_at: r.get(1)?,
            last_scan_started: r.get(2)?,
            last_scan_completed: r.get(3)?,
            is_network: r.get::<_, i64>(4)? != 0,
            is_readonly: r.get::<_, i64>(5)? != 0,
        })
    }).map_err(|e| FrError::Db(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| FrError::Db(e.to_string()))
}

pub fn add_scan_root(pool: &DbPool, path: &Path) -> FrResult<ScanRoot> {
    let norm = normalize_path(path)?;
    if !is_allowed_location(&norm) {
        return Err(FrError::Safety(format!("path not allowed as scan root: {}", norm.display())));
    }
    let set = default_excludes(Path::new(&std::env::var("HOME").unwrap_or_default()));
    if is_excluded(&norm, &set) {
        return Err(FrError::Safety(format!("path is in exclude list: {}", norm.display())));
    }
    let root = ScanRoot {
        root: norm.clone(),
        added_at: now(),
        last_scan_started: None,
        last_scan_completed: None,
        is_network: is_network_volume(&norm),
        is_readonly: is_readonly_volume(&norm),
    };
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    conn.execute(
        "INSERT OR REPLACE INTO scan_roots(root, added_at, is_network, is_readonly) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![root.root.to_string_lossy(), root.added_at, root.is_network as i64, root.is_readonly as i64],
    ).map_err(|e| FrError::Db(e.to_string()))?;
    Ok(root)
}

pub fn remove_scan_root(pool: &DbPool, path: &Path) -> FrResult<()> {
    let norm = normalize_path(path)?;
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    conn.execute("DELETE FROM scan_roots WHERE root = ?1", rusqlite::params![norm.to_string_lossy()])
        .map_err(|e| FrError::Db(e.to_string()))?;
    Ok(())
}
```

- [ ] **Step 5: Add modules to `lib.rs`**

```rust
pub mod model;
pub mod roots;
```

- [ ] **Step 6: Run tests**

Run: `cargo test -p filereview-core roots::`
Expected: 4 tests pass.

- [ ] **Step 7: Commit**

```bash
git add crates/filereview-core
git commit -m "feat(core): scan_roots CRUD with location and exclude validation"
```

---

# Milestone 3 — Scanning

End state: `scan()` populates `files` table from a directory tree, incremental re-scan is cheap, GC removes vanished files.

## Task 3.1: `FileRow` model and upsert

**Files:**
- Modify: `crates/filereview-core/src/model.rs`
- Create: `crates/filereview-core/src/scan.rs` (upsert helper only in this task)
- Modify: `crates/filereview-core/src/lib.rs`

**Interfaces:**
- Produces:
  - `pub struct FileRow { pub path: PathBuf, pub parent_dir: PathBuf, pub name: String, pub extension: Option<String>, pub mime: Option<String>, pub size_bytes: i64, pub created: f64, pub modified: f64, pub accessed: f64, pub owner_uid: Option<i64>, pub owner_name: Option<String>, pub sha256: Option<String>, pub metadata_json: Option<String>, pub ai_description: Option<String>, pub last_scanned: f64 }`
  - `pub fn upsert_file(conn: &Connection, row: &FileRow) -> FrResult<()>` — INSERT OR REPLACE by `path`.
  - `pub fn get_file_by_path(conn: &Connection, path: &Path) -> FrResult<Option<FileRow>>`

- [ ] **Step 1: Extend `model.rs`**

Add to `crates/filereview-core/src/model.rs`:

```rust
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct FileRow {
    pub path: PathBuf,
    pub parent_dir: PathBuf,
    pub name: String,
    pub extension: Option<String>,
    pub mime: Option<String>,
    pub size_bytes: i64,
    pub created: f64,
    pub modified: f64,
    pub accessed: f64,
    pub owner_uid: Option<i64>,
    pub owner_name: Option<String>,
    pub sha256: Option<String>,
    pub metadata_json: Option<String>,
    pub ai_description: Option<String>,
    pub last_scanned: f64,
}
```

- [ ] **Step 2: Create `scan.rs` with upsert + tests**

```rust
use crate::error::{FrError, FrResult};
use crate::model::FileRow;
use rusqlite::Connection;
use std::path::Path;

pub fn upsert_file(conn: &Connection, row: &FileRow) -> FrResult<()> {
    conn.execute(
        "INSERT INTO files(path, parent_dir, name, extension, mime, size_bytes, created, modified, accessed, owner_uid, owner_name, sha256, metadata_json, ai_description, last_scanned)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
         ON CONFLICT(path) DO UPDATE SET
            parent_dir=excluded.parent_dir, name=excluded.name, extension=excluded.extension,
            mime=excluded.mime, size_bytes=excluded.size_bytes, created=excluded.created,
            modified=excluded.modified, accessed=excluded.accessed,
            owner_uid=excluded.owner_uid, owner_name=excluded.owner_name,
            last_scanned=excluded.last_scanned",
        rusqlite::params![
            row.path.to_string_lossy(),
            row.parent_dir.to_string_lossy(),
            row.name,
            row.extension,
            row.mime,
            row.size_bytes,
            row.created,
            row.modified,
            row.accessed,
            row.owner_uid,
            row.owner_name,
            row.sha256,
            row.metadata_json,
            row.ai_description,
            row.last_scanned,
        ],
    ).map_err(|e| FrError::Db(e.to_string()))?;
    Ok(())
}

pub fn get_file_by_path(conn: &Connection, path: &Path) -> FrResult<Option<FileRow>> {
    let mut stmt = conn.prepare(
        "SELECT path, parent_dir, name, extension, mime, size_bytes, created, modified, accessed, owner_uid, owner_name, sha256, metadata_json, ai_description, last_scanned FROM files WHERE path = ?1"
    ).map_err(|e| FrError::Db(e.to_string()))?;
    let mut rows = stmt.query(rusqlite::params![path.to_string_lossy()])
        .map_err(|e| FrError::Db(e.to_string()))?;
    if let Some(r) = rows.next().map_err(|e| FrError::Db(e.to_string()))? {
        Ok(Some(FileRow {
            path: std::path::PathBuf::from(r.get::<_, String>(0).unwrap()),
            parent_dir: std::path::PathBuf::from(r.get::<_, String>(1).unwrap()),
            name: r.get(2).unwrap(),
            extension: r.get(3).unwrap(),
            mime: r.get(4).unwrap(),
            size_bytes: r.get(5).unwrap(),
            created: r.get(6).unwrap(),
            modified: r.get(7).unwrap(),
            accessed: r.get(8).unwrap(),
            owner_uid: r.get(9).unwrap(),
            owner_name: r.get(10).unwrap(),
            sha256: r.get(11).unwrap(),
            metadata_json: r.get(12).unwrap(),
            ai_description: r.get(13).unwrap(),
            last_scanned: r.get(14).unwrap(),
        }))
    } else {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use std::path::PathBuf;

    fn sample_row() -> FileRow {
        FileRow {
            path: PathBuf::from("/tmp/x.txt"),
            parent_dir: PathBuf::from("/tmp"),
            name: "x.txt".into(),
            extension: Some("txt".into()),
            mime: Some("text/plain".into()),
            size_bytes: 42,
            created: 1.0, modified: 2.0, accessed: 3.0,
            owner_uid: Some(501), owner_name: Some("tester".into()),
            sha256: None, metadata_json: None, ai_description: None,
            last_scanned: 4.0,
        }
    }

    #[test]
    fn upsert_and_fetch() {
        let pool = open_in_memory().unwrap();
        let conn = pool.0.get().unwrap();
        upsert_file(&conn, &sample_row()).unwrap();
        let got = get_file_by_path(&conn, Path::new("/tmp/x.txt")).unwrap().unwrap();
        assert_eq!(got.size_bytes, 42);
        assert_eq!(got.extension.as_deref(), Some("txt"));
    }

    #[test]
    fn upsert_updates_existing() {
        let pool = open_in_memory().unwrap();
        let conn = pool.0.get().unwrap();
        upsert_file(&conn, &sample_row()).unwrap();
        let mut r2 = sample_row();
        r2.size_bytes = 100;
        upsert_file(&conn, &r2).unwrap();
        let got = get_file_by_path(&conn, Path::new("/tmp/x.txt")).unwrap().unwrap();
        assert_eq!(got.size_bytes, 100);
    }
}
```

- [ ] **Step 3: Register module**

Add `pub mod scan;` to `lib.rs`.

- [ ] **Step 4: Run tests**

Run: `cargo test -p filereview-core scan::`
Expected: 2 tests pass.

- [ ] **Step 5: Commit**

```bash
git add crates/filereview-core
git commit -m "feat(core): FileRow upsert and lookup by path"
```

## Task 3.2: Full directory scan with jwalk

**Files:**
- Modify: `crates/filereview-core/Cargo.toml` (add deps)
- Modify: `crates/filereview-core/src/scan.rs`

**Interfaces:**
- Produces:
  - `pub struct ScanOptions { pub gc: bool, pub thread_count: Option<usize> }`
  - `pub struct ScanReport { pub files_seen: u64, pub files_added: u64, pub files_updated: u64, pub files_removed: u64, pub elapsed_seconds: f64 }`
  - `pub fn scan(pool: &DbPool, root: &Path, opts: &ScanOptions) -> FrResult<ScanReport>`

- [ ] **Step 1: Add deps**

```toml
jwalk = "0.8"
infer = "0.16"
num_cpus = "1"
users = "0.11"
```

- [ ] **Step 2: Write failing test**

Append to `crates/filereview-core/src/scan.rs`:

```rust
#[cfg(test)]
mod scan_tests {
    use super::*;
    use crate::db::open_in_memory;
    use std::fs;

    #[test]
    fn scans_three_files_then_sees_change_on_rescan() {
        let td = tempfile::tempdir().unwrap();
        let root = td.path();
        fs::write(root.join("a.txt"), b"alpha").unwrap();
        fs::write(root.join("b.txt"), b"beta").unwrap();
        fs::create_dir(root.join("sub")).unwrap();
        fs::write(root.join("sub/c.txt"), b"gamma").unwrap();

        let pool = open_in_memory().unwrap();
        let rep = scan(&pool, root, &ScanOptions { gc: true, thread_count: Some(2) }).unwrap();
        assert_eq!(rep.files_seen, 3);
        assert_eq!(rep.files_added, 3);
        assert_eq!(rep.files_updated, 0);

        // Change one file
        std::thread::sleep(std::time::Duration::from_millis(1100)); // ensure mtime change on HFS/APFS
        fs::write(root.join("a.txt"), b"alpha-v2-longer").unwrap();

        let rep2 = scan(&pool, root, &ScanOptions { gc: true, thread_count: Some(2) }).unwrap();
        assert_eq!(rep2.files_seen, 3);
        assert_eq!(rep2.files_updated, 1);
        assert_eq!(rep2.files_added, 0);
    }

    #[test]
    fn gc_removes_deleted_files() {
        let td = tempfile::tempdir().unwrap();
        let root = td.path();
        fs::write(root.join("a.txt"), b"a").unwrap();
        fs::write(root.join("b.txt"), b"b").unwrap();

        let pool = open_in_memory().unwrap();
        scan(&pool, root, &ScanOptions { gc: true, thread_count: None }).unwrap();

        fs::remove_file(root.join("a.txt")).unwrap();
        let rep = scan(&pool, root, &ScanOptions { gc: true, thread_count: None }).unwrap();
        assert_eq!(rep.files_removed, 1);
    }

    #[test]
    fn gc_disabled_keeps_rows() {
        let td = tempfile::tempdir().unwrap();
        let root = td.path();
        fs::write(root.join("a.txt"), b"a").unwrap();
        let pool = open_in_memory().unwrap();
        scan(&pool, root, &ScanOptions { gc: false, thread_count: None }).unwrap();
        fs::remove_file(root.join("a.txt")).unwrap();
        let rep = scan(&pool, root, &ScanOptions { gc: false, thread_count: None }).unwrap();
        assert_eq!(rep.files_removed, 0);
    }
}
```

- [ ] **Step 3: Verify tests fail**

Run: `cargo test -p filereview-core scan::scan_tests`
Expected: compile error (missing `scan`, `ScanOptions`, `ScanReport`).

- [ ] **Step 4: Implement `scan`**

At the top of `scan.rs`, replace/extend the imports and add:

```rust
use crate::db::DbPool;
use crate::safety::{default_excludes, is_excluded, is_skipped_file};
use jwalk::WalkDir;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub struct ScanOptions {
    pub gc: bool,
    pub thread_count: Option<usize>,
}

#[derive(Debug, Default)]
pub struct ScanReport {
    pub files_seen: u64,
    pub files_added: u64,
    pub files_updated: u64,
    pub files_removed: u64,
    pub elapsed_seconds: f64,
}

fn systime_to_f64(t: SystemTime) -> f64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn uid_to_name(uid: u32) -> Option<String> {
    users::get_user_by_uid(uid).map(|u| u.name().to_string_lossy().into_owned())
}

fn mime_of(path: &Path) -> Option<String> {
    infer::get_from_path(path).ok().flatten().map(|k| k.mime_type().to_string())
}

pub fn scan(pool: &DbPool, root: &Path, opts: &ScanOptions) -> FrResult<ScanReport> {
    let started = Instant::now();
    let scan_start_ts = systime_to_f64(SystemTime::now());

    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let excludes = default_excludes(&home);
    let threads = opts.thread_count.unwrap_or_else(num_cpus::get).max(1);

    let walker = WalkDir::new(root)
        .parallelism(jwalk::Parallelism::RayonNewPool(threads))
        .skip_hidden(false)
        .process_read_dir(move |_, _, _, children| {
            children.retain(|res| {
                if let Ok(entry) = res {
                    let p = entry.path();
                    if is_excluded(&p, &excludes) { return false; }
                }
                true
            });
        });

    let mut seen: u64 = 0;
    let mut added: u64 = 0;
    let mut updated: u64 = 0;

    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    conn.execute("BEGIN", []).ok();

    for entry in walker.into_iter().flatten() {
        if !entry.file_type().is_file() { continue; }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let set = default_excludes(&home);
        if is_skipped_file(&name, &set) { continue; }
        let meta = match entry.metadata() { Ok(m) => m, Err(_) => continue };
        let size = meta.len() as i64;
        let modified = meta.modified().map(systime_to_f64).unwrap_or(0.0);

        seen += 1;

        if let Some(existing) = get_file_by_path(&conn, &path)? {
            if existing.size_bytes == size && (existing.modified - modified).abs() < 0.0005 {
                conn.execute(
                    "UPDATE files SET accessed = ?1, last_scanned = ?2 WHERE path = ?3",
                    rusqlite::params![
                        meta.accessed().map(systime_to_f64).unwrap_or(0.0),
                        scan_start_ts,
                        path.to_string_lossy(),
                    ],
                ).map_err(|e| FrError::Db(e.to_string()))?;
                continue;
            } else {
                updated += 1;
            }
        } else {
            added += 1;
        }

        let parent = path.parent().unwrap_or(Path::new("")).to_path_buf();
        let ext = path.extension().map(|s| s.to_string_lossy().to_lowercase());
        let created = meta.created().map(systime_to_f64).unwrap_or(0.0);
        let accessed = meta.accessed().map(systime_to_f64).unwrap_or(0.0);
        let uid = meta.uid() as i64;
        let owner_name = uid_to_name(meta.uid());
        let mime = mime_of(&path);

        let row = FileRow {
            path: path.clone(),
            parent_dir: parent,
            name,
            extension: ext,
            mime,
            size_bytes: size,
            created,
            modified,
            accessed,
            owner_uid: Some(uid),
            owner_name,
            sha256: None,
            metadata_json: None,
            ai_description: None,
            last_scanned: scan_start_ts,
        };
        upsert_file(&conn, &row)?;
    }

    let mut removed: u64 = 0;
    if opts.gc {
        let root_prefix = format!("{}%", root.to_string_lossy());
        let changes = conn.execute(
            "DELETE FROM files WHERE path LIKE ?1 AND last_scanned < ?2",
            rusqlite::params![root_prefix, scan_start_ts],
        ).map_err(|e| FrError::Db(e.to_string()))?;
        removed = changes as u64;
    }

    conn.execute("COMMIT", []).ok();

    Ok(ScanReport {
        files_seen: seen,
        files_added: added,
        files_updated: updated,
        files_removed: removed,
        elapsed_seconds: started.elapsed().as_secs_f64(),
    })
}
```

- [ ] **Step 5: Run tests**

Run: `cargo test -p filereview-core scan::`
Expected: all 5 tests (upsert + scan) pass.

- [ ] **Step 6: Clippy clean**

Run: `cargo clippy -p filereview-core --all-targets -- -D warnings`

- [ ] **Step 7: Commit**

```bash
git add crates/filereview-core
git commit -m "feat(core): jwalk-based scanner with incremental and GC modes"
```

---

# Milestone 4 — Hashing

End state: lazy `hash_candidates` fills `sha256` only for same-size duplicate candidates.

## Task 4.1: Lazy SHA-256 pass

**Files:**
- Modify: `crates/filereview-core/Cargo.toml`
- Create: `crates/filereview-core/src/hash.rs`
- Modify: `crates/filereview-core/src/lib.rs`

**Interfaces:**
- Produces:
  - `pub struct HashReport { pub hashed: u64, pub skipped_timeout: u64, pub elapsed_seconds: f64 }`
  - `pub fn hash_candidates(pool: &DbPool, min_size_bytes: i64, per_file_timeout: Option<Duration>) -> FrResult<HashReport>`
    - Hashes rows where `size_bytes >= min_size_bytes` AND `sha256 IS NULL` AND `size_bytes` appears ≥2 times in `files`.
    - `per_file_timeout = Some(d)` → sequential, with timeout per file; `None` → parallel.

- [ ] **Step 1: Add deps**

```toml
sha2 = "0.10"
```

- [ ] **Step 2: Write failing test**

```rust
use crate::db::DbPool;
use crate::error::{FrError, FrResult};
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use std::time::{Duration, Instant};

#[derive(Debug, Default)]
pub struct HashReport {
    pub hashed: u64,
    pub skipped_timeout: u64,
    pub elapsed_seconds: f64,
}

pub fn hash_candidates(
    _pool: &DbPool,
    _min_size_bytes: i64,
    _per_file_timeout: Option<Duration>,
) -> FrResult<HashReport> { unimplemented!() }

fn hash_file(path: &Path) -> FrResult<String> {
    let f = File::open(path)?;
    let mut rdr = BufReader::with_capacity(1_048_576, f);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 1_048_576];
    loop {
        let n = rdr.read(&mut buf)?;
        if n == 0 { break; }
        hasher.update(&buf[..n]);
    }
    Ok(hex(hasher.finalize().as_slice()))
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes { s.push_str(&format!("{:02x}", b)); }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::scan::{scan, ScanOptions};
    use std::fs;

    #[test]
    fn only_same_size_files_get_hashed() {
        let td = tempfile::tempdir().unwrap();
        let root = td.path();
        fs::write(root.join("unique.txt"), b"unique content").unwrap();
        fs::write(root.join("dup_a.txt"), b"same bytes!!!").unwrap();
        fs::write(root.join("dup_b.txt"), b"same bytes!!!").unwrap();

        let pool = open_in_memory().unwrap();
        scan(&pool, root, &ScanOptions { gc: true, thread_count: None }).unwrap();

        let rep = hash_candidates(&pool, 0, None).unwrap();
        assert_eq!(rep.hashed, 2);

        let conn = pool.0.get().unwrap();
        let unique_hash: Option<String> = conn.query_row(
            "SELECT sha256 FROM files WHERE name = 'unique.txt'",
            [], |r| r.get(0)
        ).unwrap();
        assert!(unique_hash.is_none(), "unique-sized file should not be hashed");
    }
}
```

- [ ] **Step 3: Confirm failure**

Run: `cargo test -p filereview-core hash::`
Expected: panics with `not yet implemented`.

- [ ] **Step 4: Implement `hash_candidates`**

```rust
pub fn hash_candidates(
    pool: &DbPool,
    min_size_bytes: i64,
    per_file_timeout: Option<Duration>,
) -> FrResult<HashReport> {
    let started = Instant::now();
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;

    let mut stmt = conn.prepare(
        "SELECT path FROM files
         WHERE sha256 IS NULL
           AND size_bytes >= ?1
           AND size_bytes IN (
               SELECT size_bytes FROM files
               WHERE size_bytes >= ?1
               GROUP BY size_bytes HAVING count(*) > 1
           )"
    ).map_err(|e| FrError::Db(e.to_string()))?;

    let paths: Vec<String> = stmt.query_map(rusqlite::params![min_size_bytes], |r| r.get::<_, String>(0))
        .map_err(|e| FrError::Db(e.to_string()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| FrError::Db(e.to_string()))?;
    drop(stmt);

    let mut hashed = 0u64;
    let mut skipped_timeout = 0u64;

    for path_s in paths {
        let path = std::path::PathBuf::from(&path_s);
        let digest = if let Some(timeout) = per_file_timeout {
            hash_with_timeout(&path, timeout)
        } else {
            hash_file(&path).ok()
        };
        match digest {
            Some(h) => {
                conn.execute(
                    "UPDATE files SET sha256 = ?1 WHERE path = ?2",
                    rusqlite::params![h, path_s],
                ).map_err(|e| FrError::Db(e.to_string()))?;
                hashed += 1;
            }
            None => { skipped_timeout += 1; }
        }
    }

    Ok(HashReport {
        hashed,
        skipped_timeout,
        elapsed_seconds: started.elapsed().as_secs_f64(),
    })
}

fn hash_with_timeout(path: &Path, timeout: Duration) -> Option<String> {
    let path = path.to_path_buf();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(hash_file(&path).ok());
    });
    rx.recv_timeout(timeout).ok().flatten()
}
```

- [ ] **Step 5: Register and run tests**

Add `pub mod hash;` to `lib.rs`.

Run: `cargo test -p filereview-core hash::`
Expected: pass.

- [ ] **Step 6: Commit**

```bash
git add crates/filereview-core
git commit -m "feat(core): lazy SHA-256 hashing with per-file timeout"
```

---

# Milestone 5 — Duplicates and similar names

End state: `find_duplicates` returns ranked groups with verdicts; `find_similar_names` surfaces name clusters.

## Task 5.1: Duplicate grouping with keeper ranking

**Files:**
- Modify: `crates/filereview-core/src/model.rs`
- Create: `crates/filereview-core/src/duplicates.rs`
- Modify: `crates/filereview-core/src/lib.rs`

**Interfaces:**
- Produces:
  - `pub struct CopyVerdict { pub path: PathBuf, pub modified: f64, pub created: f64, pub verdict: Verdict, pub reason: String }`
  - `pub enum Verdict { Keep, Delete }`
  - `pub struct DuplicateGroup { pub sha256: String, pub size_bytes: i64, pub copy_count: usize, pub copies: Vec<CopyVerdict> }`
  - `pub fn find_duplicates(pool: &DbPool, min_size_bytes: i64) -> FrResult<Vec<DuplicateGroup>>`
    - Internally triggers `hash::hash_candidates(pool, min_size_bytes, None)`.

- [ ] **Step 1: Extend `model.rs`**

```rust
use std::path::PathBuf;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub enum Verdict { Keep, Delete }

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CopyVerdict {
    pub path: PathBuf,
    pub modified: f64,
    pub created: f64,
    pub verdict: Verdict,
    pub reason: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DuplicateGroup {
    pub sha256: String,
    pub size_bytes: i64,
    pub copy_count: usize,
    pub copies: Vec<CopyVerdict>,
}
```

- [ ] **Step 2: Write failing tests**

Create `crates/filereview-core/src/duplicates.rs`:

```rust
use crate::db::DbPool;
use crate::error::{FrError, FrResult};
use crate::hash::hash_candidates;
use crate::model::{CopyVerdict, DuplicateGroup, Verdict};
use std::path::{Path, PathBuf};

pub fn find_duplicates(_pool: &DbPool, _min_size_bytes: i64) -> FrResult<Vec<DuplicateGroup>> {
    unimplemented!()
}

fn is_junk_leaning(path: &Path) -> bool {
    let s = path.to_string_lossy();
    for frag in ["/Downloads/", "/Desktop/", "/Temp/", "/tmp/", "/Trash/"] {
        if s.contains(frag) { return true; }
    }
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    for sfx in ["(1)", "(2)", "(3)", "copy", "_copy", "_final", "_backup"] {
        if name.contains(sfx) { return true; }
    }
    false
}

fn rank_keeper(copies: &mut Vec<(PathBuf, f64, f64)>) -> usize {
    copies.sort_by(|a, b| {
        let aj = is_junk_leaning(&a.0) as u8;
        let bj = is_junk_leaning(&b.0) as u8;
        if aj != bj { return aj.cmp(&bj); }
        let al = a.0.components().count();
        let bl = b.0.components().count();
        if al != bl { return al.cmp(&bl); }
        if a.2 != b.2 { return a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal); }
        a.0.cmp(&b.0)
    });
    0
}

fn reason_for_keeper(path: &Path) -> String {
    let s = path.to_string_lossy();
    if !is_junk_leaning(path) { format!("preferred location, shortest path/earliest created ({})", s) } else { "best-of-cluster (all copies in junk-leaning locations)".into() }
}

fn reason_for_delete(path: &Path) -> String {
    let s = path.to_string_lossy();
    if s.contains("/Downloads/") { "duplicate in ~/Downloads (junk-leaning location)".into() }
    else if s.contains("/Desktop/") { "duplicate on ~/Desktop (junk-leaning location)".into() }
    else {
        let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        for sfx in ["(1)", "(2)", "(3)", "copy", "_copy", "_final", "_backup"] {
            if name.contains(sfx) { return format!("duplicate with name-suffix '{sfx}'"); }
        }
        "duplicate of keeper".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::scan::{scan, ScanOptions};
    use std::fs;

    #[test]
    fn two_identical_in_downloads_and_documents_keeper_is_documents() {
        let td = tempfile::tempdir().unwrap();
        let docs = td.path().join("Documents");
        let dls = td.path().join("Downloads");
        fs::create_dir_all(&docs).unwrap();
        fs::create_dir_all(&dls).unwrap();
        fs::write(docs.join("r.pdf"), b"identical bytes").unwrap();
        fs::write(dls.join("r.pdf"), b"identical bytes").unwrap();
        fs::write(td.path().join("unique.txt"), b"other").unwrap();

        let pool = open_in_memory().unwrap();
        scan(&pool, td.path(), &ScanOptions { gc: true, thread_count: None }).unwrap();

        let groups = find_duplicates(&pool, 0).unwrap();
        assert_eq!(groups.len(), 1);
        let g = &groups[0];
        assert_eq!(g.copy_count, 2);
        let keeper = g.copies.iter().find(|c| c.verdict == Verdict::Keep).unwrap();
        assert!(keeper.path.to_string_lossy().contains("/Documents/"));
    }
}
```

- [ ] **Step 3: Confirm test fails**

Run: `cargo test -p filereview-core duplicates::`
Expected: panics.

- [ ] **Step 4: Implement `find_duplicates`**

```rust
pub fn find_duplicates(pool: &DbPool, min_size_bytes: i64) -> FrResult<Vec<DuplicateGroup>> {
    hash_candidates(pool, min_size_bytes, None)?;
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    let mut stmt = conn.prepare(
        "SELECT sha256, size_bytes, path, created, modified
         FROM files
         WHERE sha256 IS NOT NULL AND size_bytes >= ?1
         ORDER BY sha256, path"
    ).map_err(|e| FrError::Db(e.to_string()))?;

    let mut rows = stmt.query(rusqlite::params![min_size_bytes])
        .map_err(|e| FrError::Db(e.to_string()))?;

    use std::collections::BTreeMap;
    let mut by_hash: BTreeMap<(String, i64), Vec<(PathBuf, f64, f64)>> = BTreeMap::new();
    while let Some(r) = rows.next().map_err(|e| FrError::Db(e.to_string()))? {
        let sha: String = r.get(0).unwrap();
        let size: i64 = r.get(1).unwrap();
        let path: String = r.get(2).unwrap();
        let created: f64 = r.get(3).unwrap();
        let modified: f64 = r.get(4).unwrap();
        by_hash.entry((sha, size)).or_default().push((PathBuf::from(path), created, modified));
    }

    let mut out = Vec::new();
    for ((sha, size), mut copies) in by_hash {
        if copies.len() < 2 { continue; }
        let keeper_idx = rank_keeper(&mut copies);
        let mut verdicts = Vec::with_capacity(copies.len());
        for (i, (p, created, modified)) in copies.iter().enumerate() {
            let v = if i == keeper_idx { Verdict::Keep } else { Verdict::Delete };
            let reason = match v {
                Verdict::Keep => reason_for_keeper(p),
                Verdict::Delete => reason_for_delete(p),
            };
            verdicts.push(CopyVerdict {
                path: p.clone(),
                modified: *modified,
                created: *created,
                verdict: v,
                reason,
            });
        }
        out.push(DuplicateGroup {
            sha256: sha,
            size_bytes: size,
            copy_count: verdicts.len(),
            copies: verdicts,
        });
    }
    Ok(out)
}
```

- [ ] **Step 5: Register + run**

Add `pub mod duplicates;` to `lib.rs`.

Run: `cargo test -p filereview-core duplicates::`
Expected: pass.

- [ ] **Step 6: Commit**

```bash
git add crates/filereview-core
git commit -m "feat(core): duplicate groups with keeper ranking"
```

## Task 5.2: Similar-name clustering

**Files:**
- Create: `crates/filereview-core/src/similar_names.rs`
- Modify: `crates/filereview-core/src/lib.rs`

**Interfaces:**
- Produces:
  - `pub struct SimilarGroup { pub normalized_stem: String, pub extension: Option<String>, pub files: Vec<(PathBuf, i64, f64)> }`
  - `pub fn find_similar_names(pool: &DbPool, root: Option<&Path>) -> FrResult<Vec<SimilarGroup>>`

- [ ] **Step 1: Add `regex` dep**

```toml
regex = "1"
```

- [ ] **Step 2: Write failing test**

```rust
use crate::db::DbPool;
use crate::error::{FrError, FrResult};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimilarGroup {
    pub normalized_stem: String,
    pub extension: Option<String>,
    pub files: Vec<(PathBuf, i64, f64)>,
}

fn stem_norm_regex() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"(?i)(\s*\(\d+\)|_v\d+|_final|_FINAL|_copy|_backup|_draft|-\d{4}-\d{2}-\d{2}|_\d{8}|\bcopy of\b|\bcopy\b)"
        ).unwrap()
    })
}

pub fn normalize_stem(name: &str) -> (String, Option<String>) {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), Some(e.to_lowercase())),
        _ => (name.to_string(), None),
    };
    let norm = stem_norm_regex().replace_all(&stem, "").to_string();
    let compact = norm.split_whitespace().collect::<Vec<_>>().join(" ").trim().to_lowercase();
    (compact, ext)
}

pub fn find_similar_names(_pool: &DbPool, _root: Option<&Path>) -> FrResult<Vec<SimilarGroup>> {
    unimplemented!()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::scan::{scan, ScanOptions};
    use std::fs;

    #[test]
    fn clusters_versioned_names() {
        let td = tempfile::tempdir().unwrap();
        let root = td.path();
        fs::write(root.join("report.pdf"), b"a").unwrap();
        fs::write(root.join("report (1).pdf"), b"b").unwrap();
        fs::write(root.join("report_final.pdf"), b"c").unwrap();
        fs::write(root.join("unrelated.pdf"), b"d").unwrap();

        let pool = open_in_memory().unwrap();
        scan(&pool, root, &ScanOptions { gc: true, thread_count: None }).unwrap();

        let groups = find_similar_names(&pool, None).unwrap();
        let g = groups.iter().find(|g| g.normalized_stem == "report").expect("report cluster");
        assert_eq!(g.files.len(), 3);
        assert!(!groups.iter().any(|g| g.normalized_stem == "unrelated" && g.files.len() > 1));
    }

    #[test]
    fn normalize_examples() {
        assert_eq!(normalize_stem("report (1).pdf"), ("report".into(), Some("pdf".into())));
        assert_eq!(normalize_stem("report_final.pdf"), ("report".into(), Some("pdf".into())));
        assert_eq!(normalize_stem("Photo-2024-01-02.jpg"), ("photo".into(), Some("jpg".into())));
    }
}
```

- [ ] **Step 3: Implement**

```rust
pub fn find_similar_names(pool: &DbPool, root: Option<&Path>) -> FrResult<Vec<SimilarGroup>> {
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    let (sql, params): (&str, Vec<String>) = match root {
        Some(r) => (
            "SELECT name, extension, path, size_bytes, modified FROM files WHERE path LIKE ?1",
            vec![format!("{}%", r.to_string_lossy())],
        ),
        None => ("SELECT name, extension, path, size_bytes, modified FROM files", vec![]),
    };
    let mut stmt = conn.prepare(sql).map_err(|e| FrError::Db(e.to_string()))?;
    let mut rows = stmt.query(rusqlite::params_from_iter(params))
        .map_err(|e| FrError::Db(e.to_string()))?;
    let mut buckets: BTreeMap<(String, Option<String>), Vec<(PathBuf, i64, f64)>> = BTreeMap::new();
    while let Some(r) = rows.next().map_err(|e| FrError::Db(e.to_string()))? {
        let name: String = r.get(0).unwrap();
        let ext: Option<String> = r.get(1).unwrap();
        let path: String = r.get(2).unwrap();
        let size: i64 = r.get(3).unwrap();
        let modified: f64 = r.get(4).unwrap();
        let (stem, ext_from_name) = normalize_stem(&name);
        let effective_ext = ext.or(ext_from_name);
        buckets.entry((stem, effective_ext))
            .or_default()
            .push((PathBuf::from(path), size, modified));
    }
    let out = buckets.into_iter()
        .filter(|(_, v)| v.len() > 1)
        .map(|((stem, ext), files)| SimilarGroup { normalized_stem: stem, extension: ext, files })
        .collect();
    Ok(out)
}
```

- [ ] **Step 4: Register + run**

Add `pub mod similar_names;` to `lib.rs`.

Run: `cargo test -p filereview-core similar_names::`
Expected: both tests pass.

- [ ] **Step 5: Commit**

```bash
git add crates/filereview-core
git commit -m "feat(core): similar-name clustering"
```

---

# Milestone 6 — Query and annotate

End state: validated `query()` runs user WHERE clauses; `annotate_file` stores Claude's description.

## Task 6.1: `query()` and `annotate_file()`

**Files:**
- Create: `crates/filereview-core/src/query.rs`
- Create: `crates/filereview-core/src/describe.rs` (annotate_file + stub for later tasks)
- Modify: `crates/filereview-core/src/lib.rs`

**Interfaces:**
- Produces:
  - `pub fn query(pool: &DbPool, where_sql: &str, limit: i64) -> FrResult<Vec<FileRow>>`
  - `pub fn annotate_file(pool: &DbPool, path: &Path, description: &str) -> FrResult<()>`

- [ ] **Step 1: Write tests**

`crates/filereview-core/src/query.rs`:

```rust
use crate::db::DbPool;
use crate::error::{FrError, FrResult};
use crate::model::FileRow;
use crate::safety::validate_select_where;
use std::path::PathBuf;

pub fn query(pool: &DbPool, where_sql: &str, limit: i64) -> FrResult<Vec<FileRow>> {
    validate_select_where(where_sql)?;
    let sql = format!(
        "SELECT path, parent_dir, name, extension, mime, size_bytes, created, modified, accessed, owner_uid, owner_name, sha256, metadata_json, ai_description, last_scanned FROM files WHERE {where_sql} LIMIT ?1"
    );
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    let mut stmt = conn.prepare(&sql).map_err(|e| FrError::Db(e.to_string()))?;
    let rows = stmt.query_map(rusqlite::params![limit], |r| {
        Ok(FileRow {
            path: PathBuf::from(r.get::<_, String>(0)?),
            parent_dir: PathBuf::from(r.get::<_, String>(1)?),
            name: r.get(2)?,
            extension: r.get(3)?,
            mime: r.get(4)?,
            size_bytes: r.get(5)?,
            created: r.get(6)?,
            modified: r.get(7)?,
            accessed: r.get(8)?,
            owner_uid: r.get(9)?,
            owner_name: r.get(10)?,
            sha256: r.get(11)?,
            metadata_json: r.get(12)?,
            ai_description: r.get(13)?,
            last_scanned: r.get(14)?,
        })
    }).map_err(|e| FrError::Db(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| FrError::Db(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::scan::{scan, ScanOptions};
    use std::fs;

    #[test]
    fn filter_by_extension() {
        let td = tempfile::tempdir().unwrap();
        fs::write(td.path().join("a.pdf"), b"a").unwrap();
        fs::write(td.path().join("b.txt"), b"b").unwrap();
        let pool = open_in_memory().unwrap();
        scan(&pool, td.path(), &ScanOptions { gc: true, thread_count: None }).unwrap();
        let rows = query(&pool, "extension = 'pdf'", 10).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "a.pdf");
    }

    #[test]
    fn rejects_dangerous_where() {
        let pool = open_in_memory().unwrap();
        assert!(query(&pool, "1=1; DROP TABLE files", 1).is_err());
    }
}
```

`crates/filereview-core/src/describe.rs`:

```rust
use crate::db::DbPool;
use crate::error::{FrError, FrResult};
use std::path::Path;

pub fn annotate_file(pool: &DbPool, path: &Path, description: &str) -> FrResult<()> {
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    let n = conn.execute(
        "UPDATE files SET ai_description = ?1 WHERE path = ?2",
        rusqlite::params![description, path.to_string_lossy()],
    ).map_err(|e| FrError::Db(e.to_string()))?;
    if n == 0 {
        return Err(FrError::NotFound(format!("no such file row: {}", path.display())));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::scan::{scan, ScanOptions};
    use std::fs;

    #[test]
    fn annotate_stores_description() {
        let td = tempfile::tempdir().unwrap();
        fs::write(td.path().join("a.txt"), b"x").unwrap();
        let pool = open_in_memory().unwrap();
        scan(&pool, td.path(), &ScanOptions { gc: true, thread_count: None }).unwrap();
        annotate_file(&pool, &td.path().join("a.txt"), "hello").unwrap();
        let rows = crate::query::query(&pool, "name = 'a.txt'", 1).unwrap();
        assert_eq!(rows[0].ai_description.as_deref(), Some("hello"));
    }
}
```

- [ ] **Step 2: Register + run**

Add to `lib.rs`:

```rust
pub mod query;
pub mod describe;
```

Run: `cargo test -p filereview-core query:: describe::`
Expected: all pass.

- [ ] **Step 3: Commit**

```bash
git add crates/filereview-core
git commit -m "feat(core): validated query() and annotate_file()"
```

---

# Milestone 7 — Quarantine and deletion

End state: quarantine moves files to the same volume, restore round-trips, delete-with-token goes to Trash.

## Task 7.1: Quarantine files (same-volume move) + restore

**Files:**
- Modify: `crates/filereview-core/Cargo.toml`
- Modify: `crates/filereview-core/src/model.rs`
- Create: `crates/filereview-core/src/quarantine.rs`
- Modify: `crates/filereview-core/src/lib.rs`

**Interfaces:**
- Produces:
  - `pub struct QuarantineEntry { manifest_id, batch_id, moved_at, original_path, quarantine_path, reason, restored_at, deleted_at }`
  - `pub struct QuarantineResult { pub batch_id: String, pub moved: Vec<PathBuf>, pub failed: Vec<(PathBuf, String)> }`
  - `pub fn quarantine_files(pool: &DbPool, paths: &[PathBuf], reason: &str) -> FrResult<QuarantineResult>`
  - `pub struct RestoreResult { pub restored: Vec<PathBuf>, pub failed: Vec<(PathBuf, String)> }`
  - `pub fn restore_from_quarantine(pool: &DbPool, batch_id: &str) -> FrResult<RestoreResult>`
  - `pub fn list_quarantine(pool: &DbPool, active_only: bool) -> FrResult<Vec<QuarantineEntry>>`

- [ ] **Step 1: Add deps**

```toml
uuid = { version = "1", features = ["v4"] }
```

- [ ] **Step 2: Extend `model.rs`**

```rust
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct QuarantineEntry {
    pub manifest_id: i64,
    pub batch_id: String,
    pub moved_at: f64,
    pub original_path: std::path::PathBuf,
    pub quarantine_path: std::path::PathBuf,
    pub reason: Option<String>,
    pub restored_at: Option<f64>,
    pub deleted_at: Option<f64>,
}
```

- [ ] **Step 3: Write failing tests**

`crates/filereview-core/src/quarantine.rs`:

```rust
use crate::db::DbPool;
use crate::error::{FrError, FrResult};
use crate::model::QuarantineEntry;
use crate::paths::{is_readonly_volume, normalize_path, volume_root};
use crate::safety::{default_excludes, is_excluded};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug)]
pub struct QuarantineResult {
    pub batch_id: String,
    pub moved: Vec<PathBuf>,
    pub failed: Vec<(PathBuf, String)>,
}

#[derive(Debug)]
pub struct RestoreResult {
    pub restored: Vec<PathBuf>,
    pub failed: Vec<(PathBuf, String)>,
}

pub fn quarantine_files(_pool: &DbPool, _paths: &[PathBuf], _reason: &str) -> FrResult<QuarantineResult> { unimplemented!() }
pub fn restore_from_quarantine(_pool: &DbPool, _batch_id: &str) -> FrResult<RestoreResult> { unimplemented!() }
pub fn list_quarantine(_pool: &DbPool, _active_only: bool) -> FrResult<Vec<QuarantineEntry>> { unimplemented!() }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::scan::{scan, ScanOptions};
    use std::fs;

    #[test]
    fn quarantine_then_restore_round_trip() {
        let td = tempfile::tempdir().unwrap();
        let root = td.path();
        let a = root.join("a.txt");
        let b = root.join("b.txt");
        fs::write(&a, b"A").unwrap();
        fs::write(&b, b"B").unwrap();
        let pool = open_in_memory().unwrap();
        scan(&pool, root, &ScanOptions { gc: true, thread_count: None }).unwrap();

        let r = quarantine_files(&pool, &[a.clone(), b.clone()], "test").unwrap();
        assert_eq!(r.moved.len(), 2);
        assert!(!a.exists() && !b.exists());

        let rr = restore_from_quarantine(&pool, &r.batch_id).unwrap();
        assert_eq!(rr.restored.len(), 2);
        assert!(a.exists() && b.exists());
    }

    #[test]
    fn rejects_excluded_path() {
        let pool = open_in_memory().unwrap();
        let r = quarantine_files(&pool, &[PathBuf::from("/System/foo")], "x");
        assert!(matches!(r, Err(FrError::Safety(_))));
    }

    #[test]
    fn list_quarantine_filters_active() {
        let td = tempfile::tempdir().unwrap();
        let a = td.path().join("a.txt");
        fs::write(&a, b"A").unwrap();
        let pool = open_in_memory().unwrap();
        scan(&pool, td.path(), &ScanOptions { gc: true, thread_count: None }).unwrap();
        let r = quarantine_files(&pool, &[a.clone()], "x").unwrap();
        let active = list_quarantine(&pool, true).unwrap();
        assert_eq!(active.len(), 1);
        restore_from_quarantine(&pool, &r.batch_id).unwrap();
        let active2 = list_quarantine(&pool, true).unwrap();
        assert_eq!(active2.len(), 0);
        let all = list_quarantine(&pool, false).unwrap();
        assert_eq!(all.len(), 1);
    }
}
```

- [ ] **Step 4: Implement**

```rust
fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64()
}

fn app_state_quarantine_dir() -> PathBuf {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    home.join("Library/Application Support/filereview/quarantine")
}

fn quarantine_root_for(path: &Path) -> FrResult<PathBuf> {
    let vol = volume_root(path)?;
    if vol == Path::new("/") {
        Ok(app_state_quarantine_dir())
    } else {
        Ok(vol.join(".filereview_quarantine"))
    }
}

pub fn quarantine_files(pool: &DbPool, paths: &[PathBuf], reason: &str) -> FrResult<QuarantineResult> {
    let batch_id = uuid::Uuid::new_v4().to_string();
    let moved_at = now();
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let excludes = default_excludes(&home);

    let mut moved = Vec::new();
    let mut failed: Vec<(PathBuf, String)> = Vec::new();
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;

    for p in paths {
        let norm = match normalize_path(p) {
            Ok(n) => n, Err(e) => { failed.push((p.clone(), format!("{e}"))); continue; }
        };
        if is_excluded(&norm, &excludes) {
            return Err(FrError::Safety(format!("refuse to quarantine excluded path: {}", norm.display())));
        }
        let qroot = quarantine_root_for(&norm)?;
        if is_readonly_volume(&norm) {
            failed.push((norm.clone(), "readonly_volume".into()));
            continue;
        }
        let rel = norm.strip_prefix("/").unwrap_or(&norm);
        let dest = qroot.join(&batch_id).join(rel);
        if let Some(parent) = dest.parent() {
            if let Err(e) = std::fs::create_dir_all(parent) {
                failed.push((norm.clone(), format!("{e}"))); continue;
            }
        }
        match std::fs::rename(&norm, &dest) {
            Ok(()) => {
                conn.execute(
                    "INSERT INTO quarantine(batch_id, moved_at, original_path, quarantine_path, reason) VALUES (?1, ?2, ?3, ?4, ?5)",
                    rusqlite::params![batch_id, moved_at, norm.to_string_lossy(), dest.to_string_lossy(), reason],
                ).map_err(|e| FrError::Db(e.to_string()))?;
                conn.execute("DELETE FROM files WHERE path = ?1", rusqlite::params![norm.to_string_lossy()])
                    .map_err(|e| FrError::Db(e.to_string()))?;
                moved.push(norm);
            }
            Err(e) => failed.push((norm.clone(), format!("{e}"))),
        }
    }

    Ok(QuarantineResult { batch_id, moved, failed })
}

pub fn restore_from_quarantine(pool: &DbPool, batch_id: &str) -> FrResult<RestoreResult> {
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    let mut stmt = conn.prepare(
        "SELECT manifest_id, original_path, quarantine_path FROM quarantine
         WHERE batch_id = ?1 AND restored_at IS NULL AND deleted_at IS NULL"
    ).map_err(|e| FrError::Db(e.to_string()))?;
    let rows: Vec<(i64, String, String)> = stmt.query_map(rusqlite::params![batch_id], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
    }).map_err(|e| FrError::Db(e.to_string()))?
       .collect::<Result<Vec<_>, _>>().map_err(|e| FrError::Db(e.to_string()))?;

    let mut restored = Vec::new();
    let mut failed = Vec::new();
    for (mid, orig, qpath) in rows {
        let o = PathBuf::from(&orig);
        let q = PathBuf::from(&qpath);
        if o.exists() {
            failed.push((o, "destination_exists".into()));
            continue;
        }
        if let Some(parent) = o.parent() {
            if !parent.exists() {
                if let Err(e) = std::fs::create_dir_all(parent) {
                    failed.push((o, format!("{e}"))); continue;
                }
            }
        }
        match std::fs::rename(&q, &o) {
            Ok(()) => {
                conn.execute(
                    "UPDATE quarantine SET restored_at = ?1 WHERE manifest_id = ?2",
                    rusqlite::params![now(), mid],
                ).map_err(|e| FrError::Db(e.to_string()))?;
                restored.push(o);
            }
            Err(e) => failed.push((o, format!("{e}"))),
        }
    }
    Ok(RestoreResult { restored, failed })
}

pub fn list_quarantine(pool: &DbPool, active_only: bool) -> FrResult<Vec<QuarantineEntry>> {
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    let sql = if active_only {
        "SELECT manifest_id, batch_id, moved_at, original_path, quarantine_path, reason, restored_at, deleted_at FROM quarantine WHERE restored_at IS NULL AND deleted_at IS NULL ORDER BY moved_at DESC"
    } else {
        "SELECT manifest_id, batch_id, moved_at, original_path, quarantine_path, reason, restored_at, deleted_at FROM quarantine ORDER BY moved_at DESC"
    };
    let mut stmt = conn.prepare(sql).map_err(|e| FrError::Db(e.to_string()))?;
    let rows = stmt.query_map([], |r| {
        Ok(QuarantineEntry {
            manifest_id: r.get(0)?,
            batch_id: r.get(1)?,
            moved_at: r.get(2)?,
            original_path: PathBuf::from(r.get::<_, String>(3)?),
            quarantine_path: PathBuf::from(r.get::<_, String>(4)?),
            reason: r.get(5)?,
            restored_at: r.get(6)?,
            deleted_at: r.get(7)?,
        })
    }).map_err(|e| FrError::Db(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| FrError::Db(e.to_string()))
}
```

- [ ] **Step 5: Register and run**

Add `pub mod quarantine;` to `lib.rs`.

Run: `cargo test -p filereview-core quarantine::`
Expected: all 3 tests pass.

- [ ] **Step 6: Commit**

```bash
git add crates/filereview-core
git commit -m "feat(core): quarantine + restore with per-volume batch folders"
```

## Task 7.2: Delete tokens and trash

**Files:**
- Modify: `crates/filereview-core/Cargo.toml`
- Create: `crates/filereview-core/src/deletion.rs`
- Modify: `crates/filereview-core/src/lib.rs`

**Interfaces:**
- Produces:
  - `pub struct DeleteTokenPayload { pub token: String, pub file_count: usize, pub total_bytes: i64, pub sample_paths: Vec<PathBuf>, pub warning: Option<String> }`
  - `pub fn prepare_delete(pool: &DbPool, paths: &[PathBuf]) -> FrResult<DeleteTokenPayload>`
  - `pub struct DeleteResult { pub deleted: Vec<PathBuf>, pub failed: Vec<(PathBuf, String)> }`
  - `pub fn delete_files(pool: &DbPool, token: &str) -> FrResult<DeleteResult>`

- [ ] **Step 1: Add dep**

```toml
trash = "5"
```

- [ ] **Step 2: Write failing tests**

`crates/filereview-core/src/deletion.rs`:

```rust
use crate::db::DbPool;
use crate::error::{FrError, FrResult};
use crate::paths::{is_network_volume, normalize_path};
use crate::safety::{default_excludes, is_excluded};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const TOKEN_TTL_SECS: f64 = 300.0;

#[derive(Debug, Serialize, Deserialize)]
pub struct DeleteTokenPayload {
    pub token: String,
    pub file_count: usize,
    pub total_bytes: i64,
    pub sample_paths: Vec<PathBuf>,
    pub warning: Option<String>,
}

#[derive(Debug)]
pub struct DeleteResult {
    pub deleted: Vec<PathBuf>,
    pub failed: Vec<(PathBuf, String)>,
}

pub fn prepare_delete(_pool: &DbPool, _paths: &[PathBuf]) -> FrResult<DeleteTokenPayload> { unimplemented!() }
pub fn delete_files(_pool: &DbPool, _token: &str) -> FrResult<DeleteResult> { unimplemented!() }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::scan::{scan, ScanOptions};
    use std::fs;

    #[test]
    fn delete_requires_valid_token() {
        let pool = open_in_memory().unwrap();
        assert!(delete_files(&pool, "nope").is_err());
    }

    #[test]
    fn prepare_then_delete_sends_to_trash() {
        let td = tempfile::tempdir().unwrap();
        let p = td.path().join("doomed.txt");
        fs::write(&p, b"gone").unwrap();
        let pool = open_in_memory().unwrap();
        scan(&pool, td.path(), &ScanOptions { gc: true, thread_count: None }).unwrap();
        let tok = prepare_delete(&pool, &[p.clone()]).unwrap();
        assert_eq!(tok.file_count, 1);
        let r = delete_files(&pool, &tok.token).unwrap();
        assert_eq!(r.deleted.len(), 1);
        assert!(!p.exists());
        // token should not be reusable
        assert!(delete_files(&pool, &tok.token).is_err());
    }

    #[test]
    fn rejects_excluded_path() {
        let pool = open_in_memory().unwrap();
        assert!(matches!(prepare_delete(&pool, &[PathBuf::from("/System/foo")]), Err(FrError::Safety(_))));
    }
}
```

- [ ] **Step 3: Implement**

```rust
fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64()
}

pub fn prepare_delete(pool: &DbPool, paths: &[PathBuf]) -> FrResult<DeleteTokenPayload> {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let excludes = default_excludes(&home);
    let mut normalized = Vec::with_capacity(paths.len());
    let mut network_hit = false;
    let mut total: i64 = 0;
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    for p in paths {
        let n = normalize_path(p)?;
        if is_excluded(&n, &excludes) {
            return Err(FrError::Safety(format!("refuse to delete excluded path: {}", n.display())));
        }
        let in_files: i64 = conn.query_row(
            "SELECT COALESCE((SELECT size_bytes FROM files WHERE path = ?1), -1)",
            rusqlite::params![n.to_string_lossy()], |r| r.get(0)
        ).unwrap_or(-1);
        let in_quarantine: i64 = conn.query_row(
            "SELECT COALESCE((SELECT 1 FROM quarantine WHERE quarantine_path = ?1 AND deleted_at IS NULL AND restored_at IS NULL LIMIT 1), 0)",
            rusqlite::params![n.to_string_lossy()], |r| r.get(0)
        ).unwrap_or(0);
        if in_files < 0 && in_quarantine == 0 {
            return Err(FrError::NotFound(format!("not in files or quarantine: {}", n.display())));
        }
        if in_files > 0 { total += in_files; }
        if is_network_volume(&n) { network_hit = true; }
        normalized.push(n);
    }
    let token = uuid::Uuid::new_v4().to_string();
    let paths_json = serde_json::to_string(&normalized).unwrap();
    conn.execute(
        "INSERT INTO delete_tokens(token, created_at, paths_json) VALUES (?1, ?2, ?3)",
        rusqlite::params![token, now(), paths_json],
    ).map_err(|e| FrError::Db(e.to_string()))?;
    let sample = normalized.iter().take(5).cloned().collect();
    let warning = if network_hit {
        Some("paths include a network share; other users may depend on these files".into())
    } else { None };
    Ok(DeleteTokenPayload {
        token,
        file_count: normalized.len(),
        total_bytes: total,
        sample_paths: sample,
        warning,
    })
}

pub fn delete_files(pool: &DbPool, token: &str) -> FrResult<DeleteResult> {
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    let (paths_json, created_at, consumed_at): (String, f64, Option<f64>) = conn.query_row(
        "SELECT paths_json, created_at, consumed_at FROM delete_tokens WHERE token = ?1",
        rusqlite::params![token],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    ).map_err(|_| FrError::Invalid("unknown delete token".into()))?;
    if consumed_at.is_some() {
        return Err(FrError::Invalid("token already consumed".into()));
    }
    if now() - created_at > TOKEN_TTL_SECS {
        return Err(FrError::Invalid("token expired".into()));
    }
    let paths: Vec<PathBuf> = serde_json::from_str(&paths_json)
        .map_err(|e| FrError::Invalid(format!("bad token payload: {e}")))?;
    let mut deleted = Vec::new();
    let mut failed = Vec::new();
    for p in paths {
        match trash::delete(&p) {
            Ok(()) => {
                conn.execute("DELETE FROM files WHERE path = ?1", rusqlite::params![p.to_string_lossy()])
                    .map_err(|e| FrError::Db(e.to_string()))?;
                conn.execute(
                    "UPDATE quarantine SET deleted_at = ?1 WHERE quarantine_path = ?2",
                    rusqlite::params![now(), p.to_string_lossy()],
                ).map_err(|e| FrError::Db(e.to_string()))?;
                deleted.push(p);
            }
            Err(e) => failed.push((p, format!("{e}"))),
        }
    }
    conn.execute("UPDATE delete_tokens SET consumed_at = ?1 WHERE token = ?2",
        rusqlite::params![now(), token])
        .map_err(|e| FrError::Db(e.to_string()))?;
    Ok(DeleteResult { deleted, failed })
}
```

- [ ] **Step 4: Register and run**

Add `pub mod deletion;` to `lib.rs`.

Run: `cargo test -p filereview-core deletion::`
Expected: 3 tests pass (file ends up in `~/.Trash` after `prepare_then_delete_sends_to_trash`; the file no longer exists at `p`).

- [ ] **Step 5: Verify no raw remove calls**

Run: `grep -rn 'remove_file\|remove_dir_all' crates/filereview-core/src`
Expected: no matches.

- [ ] **Step 6: Commit**

```bash
git add crates/filereview-core
git commit -m "feat(core): two-step delete with trash and 5-minute token TTL"
```

---

# Milestone 8 — Minimal CLI

End state: `filereview-cli` wraps every core function so you can scan, add roots, find duplicates, quarantine, delete end-to-end from a terminal.

## Task 8.1: CLI with subcommands

**Files:**
- Modify: `crates/filereview-cli/Cargo.toml`
- Modify: `crates/filereview-cli/src/main.rs`

**Interfaces:**
- Produces: `filereview-cli` binary with subcommands `init`, `roots list|add|remove`, `scan [path]`, `duplicates`, `similar-names [path]`, `query <where> [--limit N]`, `annotate <path> <desc>`, `quarantine <path>...`, `restore <batch_id>`, `list-quarantine [--all]`, `prepare-delete <path>...`, `delete-files <token>`, `stats`.

- [ ] **Step 1: Add deps**

```toml
clap = { version = "4", features = ["derive"] }
dirs = "5"
serde_json.workspace = true
```

- [ ] **Step 2: Implement CLI**

`crates/filereview-cli/src/main.rs`:

```rust
use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use filereview_core::{deletion, describe, duplicates, hash, quarantine, query, roots, scan, similar_names, db};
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
    Roots { #[command(subcommand)] op: RootsOp },
    Scan { path: Option<PathBuf>, #[arg(long)] no_gc: bool },
    Duplicates { #[arg(long, default_value_t = 0)] min_size: i64 },
    SimilarNames { path: Option<PathBuf> },
    Query { r#where: String, #[arg(long, default_value_t = 100)] limit: i64 },
    Annotate { path: PathBuf, description: String },
    Quarantine { paths: Vec<PathBuf>, #[arg(long, default_value = "")] reason: String },
    Restore { batch_id: String },
    ListQuarantine { #[arg(long)] all: bool },
    PrepareDelete { paths: Vec<PathBuf> },
    DeleteFiles { token: String },
    Stats,
}

#[derive(Subcommand)]
enum RootsOp {
    List,
    Add { path: PathBuf },
    Remove { path: PathBuf },
}

fn main() -> Result<()> {
    tracing_subscriber::fmt().with_env_filter(
        tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into())
    ).init();
    let cli = Cli::parse();
    let pool = db::open(&db_path()?)?;
    match cli.cmd {
        Cmd::Init => println!("db at {}", db_path()?.display()),
        Cmd::Roots { op } => match op {
            RootsOp::List => println!("{}", serde_json::to_string_pretty(&roots::list_scan_roots(&pool)?)?),
            RootsOp::Add { path } => println!("{}", serde_json::to_string_pretty(&roots::add_scan_root(&pool, &path)?)?),
            RootsOp::Remove { path } => roots::remove_scan_root(&pool, &path)?,
        },
        Cmd::Scan { path, no_gc } => {
            let opts = scan::ScanOptions { gc: !no_gc, thread_count: None };
            match path {
                Some(p) => {
                    let r = scan::scan(&pool, &p, &opts)?;
                    println!("{} files seen ({} added, {} updated, {} removed) in {:.1}s",
                        r.files_seen, r.files_added, r.files_updated, r.files_removed, r.elapsed_seconds);
                }
                None => {
                    for root in roots::list_scan_roots(&pool)? {
                        let r = scan::scan(&pool, &root.root, &opts)?;
                        println!("{}: {} seen ({} added, {} updated, {} removed) in {:.1}s",
                            root.root.display(), r.files_seen, r.files_added, r.files_updated, r.files_removed, r.elapsed_seconds);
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
            let json: Vec<_> = rows.iter().map(|r| serde_json::json!({
                "path": r.path, "size_bytes": r.size_bytes, "modified": r.modified,
                "extension": r.extension, "mime": r.mime, "ai_description": r.ai_description
            })).collect();
            println!("{}", serde_json::to_string_pretty(&json)?);
        }
        Cmd::Annotate { path, description } => describe::annotate_file(&pool, &path, &description)?,
        Cmd::Quarantine { paths, reason } => {
            let r = quarantine::quarantine_files(&pool, &paths, &reason)?;
            println!("batch_id: {}  moved: {}  failed: {}", r.batch_id, r.moved.len(), r.failed.len());
            for (p, e) in r.failed { eprintln!("  fail {}: {}", p.display(), e); }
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
            for (p, e) in r.failed { eprintln!("  fail {}: {}", p.display(), e); }
        }
        Cmd::Stats => {
            let conn = pool.0.get()?;
            let files: i64 = conn.query_row("SELECT count(*) FROM files", [], |r| r.get(0))?;
            let bytes: i64 = conn.query_row("SELECT COALESCE(sum(size_bytes),0) FROM files", [], |r| r.get(0))?;
            let hashed: i64 = conn.query_row("SELECT count(*) FROM files WHERE sha256 IS NOT NULL", [], |r| r.get(0))?;
            println!("files: {}  bytes: {}  hashed: {}", files, bytes, hashed);
        }
    }
    Ok(())
}
```

Add `r2d2` to re-export so `conn.query_row` works through pool; also note `db::DbPool` currently exposes `.0` which is the `Pool`. For the CLI's `pool.0.get()?` call to compile, add a convenience: add `impl DbPool { pub fn conn(&self) -> FrResult<r2d2::PooledConnection<r2d2_sqlite::SqliteConnectionManager>> { self.0.get().map_err(|e| crate::error::FrError::Db(e.to_string())) } }` in `db.rs`, or use `pool.0.get().map_err(anyhow::Error::from)?` in the CLI. For this task, change the CLI call to:

```rust
let conn = pool.0.get().map_err(|e| anyhow::anyhow!("pool: {e}"))?;
```

- [ ] **Step 3: Build and smoke-test**

Run: `cargo build -p filereview-cli --release`
Expected: builds clean.

Smoke test in a scratch dir:

```bash
export FILEREVIEW_TMP=$(mktemp -d)
mkdir -p "$FILEREVIEW_TMP/dups"
echo abc > "$FILEREVIEW_TMP/dups/a.txt"
echo abc > "$FILEREVIEW_TMP/dups/b.txt"
echo xyz > "$FILEREVIEW_TMP/unique.txt"
./target/release/filereview-cli init
./target/release/filereview-cli scan "$FILEREVIEW_TMP"
./target/release/filereview-cli duplicates
./target/release/filereview-cli stats
```

Expected `duplicates`: JSON showing one group with two copies and one `keep`/one `delete` verdict. Expected `stats`: `files: 3  bytes: ...  hashed: 2`.

- [ ] **Step 4: Commit**

```bash
git add crates/filereview-cli
git commit -m "feat(cli): subcommands for every core operation"
```

---

# Milestone 9 — Format extractors

End state: `describe_file(path, peek)` runs the right extractor and stores structured metadata; `describe_file(path, ai)` returns a size-capped snippet.

## Task 9.1: Extractor trait, MIME dispatch, generic + text extractors

**Files:**
- Modify: `crates/filereview-extract/Cargo.toml`
- Modify: `crates/filereview-extract/src/lib.rs`
- Create: `crates/filereview-extract/src/generic.rs`
- Create: `crates/filereview-extract/src/text.rs`

**Interfaces:**
- Produces:
  - `pub trait Extractor { fn mime_matches(&self, mime: Option<&str>, ext: Option<&str>) -> bool; fn extract(&self, path: &Path) -> anyhow::Result<serde_json::Value>; }`
  - `pub fn extract_peek(path: &Path, mime: Option<&str>, ext: Option<&str>) -> anyhow::Result<serde_json::Value>`
  - `pub fn extract_ai_snippet(path: &Path, cap_bytes: usize) -> anyhow::Result<serde_json::Value>` — returns `{ "snippet_text": <string> }` for text-like MIMEs (`infer::is_mime(..)` truthy for text/*), else `{ "snippet_b64": <string> }` with up to `cap_bytes` bytes.

- [ ] **Step 1: Add deps and modules**

```toml
# in filereview-extract/Cargo.toml [dependencies]
infer = "0.16"
base64 = "0.22"
```

Replace `lib.rs`:

```rust
use anyhow::Result;
use serde_json::Value;
use std::path::Path;

pub mod generic;
pub mod text;

pub trait Extractor {
    fn name(&self) -> &'static str;
    fn mime_matches(&self, mime: Option<&str>, ext: Option<&str>) -> bool;
    fn extract(&self, path: &Path) -> Result<Value>;
}

fn all_extractors() -> Vec<Box<dyn Extractor>> {
    vec![
        Box::new(text::TextExtractor),
        Box::new(generic::GenericExtractor),
    ]
}

pub fn extract_peek(path: &Path, mime: Option<&str>, ext: Option<&str>) -> Result<Value> {
    for ex in all_extractors() {
        if ex.mime_matches(mime, ext) {
            return ex.extract(path);
        }
    }
    Ok(serde_json::json!({ "extractor": "none" }))
}

pub fn extract_ai_snippet(path: &Path, cap_bytes: usize) -> Result<Value> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut buf = vec![0u8; cap_bytes];
    let n = f.read(&mut buf)?;
    buf.truncate(n);
    let is_text = infer::get_from_path(path).ok().flatten()
        .map(|k| k.mime_type().starts_with("text"))
        .unwrap_or_else(|| std::str::from_utf8(&buf).is_ok());
    if is_text {
        Ok(serde_json::json!({ "snippet_text": String::from_utf8_lossy(&buf).into_owned() }))
    } else {
        use base64::Engine;
        Ok(serde_json::json!({
            "snippet_b64": base64::engine::general_purpose::STANDARD.encode(&buf)
        }))
    }
}
```

- [ ] **Step 2: Implement `generic.rs` and `text.rs` with tests**

`generic.rs`:

```rust
use crate::Extractor;
use anyhow::Result;
use serde_json::{json, Value};
use std::path::Path;

pub struct GenericExtractor;

impl Extractor for GenericExtractor {
    fn name(&self) -> &'static str { "generic" }
    fn mime_matches(&self, _mime: Option<&str>, _ext: Option<&str>) -> bool { true }
    fn extract(&self, _path: &Path) -> Result<Value> {
        Ok(json!({ "extractor": "generic", "note": "no deep metadata" }))
    }
}
```

`text.rs`:

```rust
use crate::Extractor;
use anyhow::Result;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::path::Path;

pub struct TextExtractor;

const TEXT_EXTENSIONS: &[&str] = &[
    "txt","md","csv","log","json","yaml","yml","toml","xml","html","htm",
    "rs","py","js","ts","tsx","jsx","go","java","c","h","cpp","hpp","sh","swift","rb"
];

impl Extractor for TextExtractor {
    fn name(&self) -> &'static str { "text" }
    fn mime_matches(&self, mime: Option<&str>, ext: Option<&str>) -> bool {
        if mime.map(|m| m.starts_with("text/")).unwrap_or(false) { return true; }
        ext.map(|e| TEXT_EXTENSIONS.contains(&e)).unwrap_or(false)
    }
    fn extract(&self, path: &Path) -> Result<Value> {
        let f = std::fs::File::open(path)?;
        let mut rdr = BufReader::new(f);
        let mut first_1k = Vec::with_capacity(1024);
        let mut lines: u64 = 0;
        loop {
            let mut buf = String::new();
            let n = rdr.read_line(&mut buf)?;
            if n == 0 { break; }
            if first_1k.len() < 1024 {
                let take = (1024 - first_1k.len()).min(buf.len());
                first_1k.extend_from_slice(&buf.as_bytes()[..take]);
            }
            lines += 1;
        }
        Ok(json!({
            "extractor": "text",
            "line_count": lines,
            "first_1kb_utf8": String::from_utf8_lossy(&first_1k).into_owned()
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn counts_lines_and_captures_head() {
        let td = tempfile::tempdir().unwrap();
        let p = td.path().join("x.txt");
        fs::write(&p, "a\nb\nc\n").unwrap();
        let v = TextExtractor.extract(&p).unwrap();
        assert_eq!(v["line_count"].as_u64(), Some(3));
        assert_eq!(v["first_1kb_utf8"].as_str(), Some("a\nb\nc\n"));
    }
}
```

- [ ] **Step 3: Build and test**

Run: `cargo test -p filereview-extract`
Expected: `text` test passes.

- [ ] **Step 4: Commit**

```bash
git add crates/filereview-extract
git commit -m "feat(extract): extractor trait + generic and text extractors"
```

## Tasks 9.2–9.8: Add one extractor per task (same template)

Follow this template for each remaining extractor. Each gets:
- Its own file in `crates/filereview-extract/src/<name>.rs`.
- Its struct + `impl Extractor`.
- Registration in the `all_extractors()` vec **above** `GenericExtractor` (order matters — first match wins).
- A test with a tiny real fixture built in `tempfile::TempDir` or `include_bytes!` from `crates/filereview-extract/tests/fixtures/`.
- Its deps in `filereview-extract/Cargo.toml`.
- A separate commit.

### Task 9.2: Images extractor (kamadak-exif + image)

**Files:** `crates/filereview-extract/src/images.rs`

**Deps:** `image = "0.25"`, `kamadak-exif = "0.5"`

**Extractor:** matches `mime` starting with `image/` or extensions `jpg|jpeg|png|heic|tif|tiff|gif|bmp|webp`. Returns `{ "extractor":"image", "width", "height", "exif": {...} }`. Use `image::image_dimensions(path)` for dimensions (fall back to None on error). Use `exif::Reader::new().read_from_container(&mut BufReader::new(File::open(path)?))` for EXIF; copy the fields `Make`, `Model`, `LensModel`, `ISO`, `ExposureTime`, `FNumber`, `FocalLength`, `GPSLatitude`+`GPSLatitudeRef`, `GPSLongitude`+`GPSLongitudeRef`, `DateTimeOriginal`.

**Test:** use `image::RgbImage` + `image::codecs::jpeg::JpegEncoder` to write a 2×2 pixel JPEG into tmp, extract, assert `width == 2 && height == 2`.

**Commit:** `feat(extract): image extractor with EXIF and dimensions`

### Task 9.3: Audio extractor (lofty)

**Files:** `crates/filereview-extract/src/audio.rs`

**Deps:** `lofty = "0.21"`

**Extractor:** matches `mime` starting with `audio/` or extensions `mp3|m4a|flac|ogg|wav|aac`. Returns `{ "extractor":"audio", "artist", "album", "title", "track_number", "year", "genre", "duration_seconds", "bitrate_kbps", "sample_rate_hz", "channels" }` from lofty's `ProbeResult::read()`.

**Test:** check in `tests/fixtures/tiny.mp3` (≤ 20 KB, created with `ffmpeg -f lavfi -i "anullsrc=r=22050" -t 1 -b:a 32k tests/fixtures/tiny.mp3` by the implementer before running). Assert `duration_seconds` is Some and ≈ 1.0.

**Commit:** `feat(extract): audio extractor via lofty`

### Task 9.4: Video extractor (mp4parse + matroska)

**Files:** `crates/filereview-extract/src/video.rs`

**Deps:** `mp4parse = "0.17"`, `matroska = "0.27"`

**Extractor:** matches `mime` starting with `video/` or `mp4|mov|m4v|mkv|webm`. Dispatches by extension: `mp4|mov|m4v` → `mp4parse::read_mp4`; `mkv|webm` → `matroska::open`. Returns `{ "extractor":"video", "container", "duration_seconds", "width", "height", "codec" }`.

**Test:** fixture `tests/fixtures/tiny.mp4` (≤ 30 KB, `ffmpeg -f lavfi -i testsrc=duration=1:size=32x32:rate=1 -c:v libx264 -pix_fmt yuv420p tests/fixtures/tiny.mp4`). Assert `width == 32 && height == 32`.

**Commit:** `feat(extract): video extractor for mp4/mkv containers`

### Task 9.5: PDF extractor (lopdf)

**Files:** `crates/filereview-extract/src/pdf.rs`

**Deps:** `lopdf = "0.34"`

**Extractor:** matches `application/pdf` or `pdf` extension. Reads with `lopdf::Document::load(path)`. Returns `{ "extractor":"pdf", "title", "author", "subject", "creator", "producer", "page_count", "is_encrypted" }`.

**Test:** build a tiny PDF in-memory with lopdf (one blank page, author set) in `tmp`, extract, assert `page_count == 1` and `author` matches.

**Commit:** `feat(extract): pdf extractor with lopdf`

### Task 9.6: Excel extractor (calamine)

**Files:** `crates/filereview-extract/src/excel.rs`

**Deps:** `calamine = "0.26"`

**Extractor:** matches `xlsx|xls|xlsm|xlsb` extensions. Opens with `calamine::open_workbook_auto(path)`. Returns `{ "extractor":"excel", "sheet_names": [...], "sheet_row_counts": { name: count } }`.

**Test:** fixture `tests/fixtures/tiny.xlsx` (built with `calamine` doesn't write; create the fixture once via Python `openpyxl` or Numbers export and check in). Assert `sheet_names` contains the expected name.

**Commit:** `feat(extract): excel extractor with calamine`

### Task 9.7: Office / iWork metadata extractor (zip + quick-xml)

**Files:** `crates/filereview-extract/src/office.rs`

**Deps:** `zip = "2"`, `quick-xml = "0.36"`

**Extractor:** matches `docx|pptx|pages|key|numbers` extensions. Unzips into memory (no disk extraction), reads `docProps/core.xml` (Office) or iWork `Index.zip` index metadata; returns `{ "extractor":"office", "title", "author", "last_modified_by", "revision", "page_count" }` with whichever fields are found.

**Test:** fixture `tests/fixtures/tiny.docx` with known author; assert.

**Commit:** `feat(extract): office/iwork metadata extractor`

### Task 9.8: Archive extractor (zip + tar)

**Files:** `crates/filereview-extract/src/archives.rs`

**Deps:** `tar = "0.4"`, `flate2 = "1"`

**Extractor:** matches `zip|tar|gz|tgz` extensions. For zip: open with `zip::ZipArchive`, count entries, sum compressed/uncompressed sizes. For tar/gz: decode with `flate2::read::GzDecoder` + `tar::Archive`. Returns `{ "extractor":"archive", "entry_count", "uncompressed_size", "compressed_size", "is_encrypted" }`.

**Test:** build a tiny zip in-memory with the `zip` crate (two entries), extract, assert `entry_count == 2`.

**Commit:** `feat(extract): archive extractor for zip/tar/gz`

## Task 9.9: Wire describe_file into filereview-core

**Files:**
- Modify: `crates/filereview-core/Cargo.toml`
- Modify: `crates/filereview-core/src/describe.rs`

**Interfaces:**
- Produces:
  - `pub fn describe_file(pool: &DbPool, path: &Path, depth: DescribeDepth) -> FrResult<serde_json::Value>`
  - `pub enum DescribeDepth { Peek, Ai { cap_bytes: usize } }`
  - `peek`: runs `filereview_extract::extract_peek` and caches `metadata_json` row; returns the JSON. If row's `(size_bytes, modified)` match cached, returns cached without re-reading.
  - `ai`: runs `filereview_extract::extract_ai_snippet(path, cap_bytes)` and returns combined `{ peek: <peek_json>, snippet: <snippet_json> }`.

- [ ] **Step 1: Add dep**

In `filereview-core/Cargo.toml`:

```toml
filereview-extract = { path = "../filereview-extract" }
```

- [ ] **Step 2: Extend `describe.rs`**

```rust
use crate::scan::get_file_by_path;
use serde_json::Value;

pub enum DescribeDepth {
    Peek,
    Ai { cap_bytes: usize },
}

pub fn describe_file(pool: &DbPool, path: &Path, depth: DescribeDepth) -> FrResult<Value> {
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    let row = get_file_by_path(&conn, path)?
        .ok_or_else(|| FrError::NotFound(format!("not in files: {}", path.display())))?;
    let peek = if let Some(cached) = &row.metadata_json {
        serde_json::from_str(cached).unwrap_or_else(|_| serde_json::json!({}))
    } else {
        let v = filereview_extract::extract_peek(path, row.mime.as_deref(), row.extension.as_deref())
            .map_err(|e| FrError::Invalid(e.to_string()))?;
        let s = serde_json::to_string(&v).unwrap();
        conn.execute(
            "UPDATE files SET metadata_json = ?1 WHERE path = ?2",
            rusqlite::params![s, path.to_string_lossy()]
        ).map_err(|e| FrError::Db(e.to_string()))?;
        v
    };
    match depth {
        DescribeDepth::Peek => Ok(peek),
        DescribeDepth::Ai { cap_bytes } => {
            let snippet = filereview_extract::extract_ai_snippet(path, cap_bytes)
                .map_err(|e| FrError::Invalid(e.to_string()))?;
            Ok(serde_json::json!({ "peek": peek, "snippet": snippet }))
        }
    }
}

#[cfg(test)]
mod describe_tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::scan::{scan, ScanOptions};
    use std::fs;

    #[test]
    fn text_peek_caches_and_returns() {
        let td = tempfile::tempdir().unwrap();
        let p = td.path().join("a.txt");
        fs::write(&p, "hello\nworld\n").unwrap();
        let pool = open_in_memory().unwrap();
        scan(&pool, td.path(), &ScanOptions { gc: true, thread_count: None }).unwrap();
        let v = describe_file(&pool, &p, DescribeDepth::Peek).unwrap();
        assert_eq!(v["extractor"].as_str(), Some("text"));
        assert_eq!(v["line_count"].as_u64(), Some(2));

        let conn = pool.0.get().unwrap();
        let cached: Option<String> = conn.query_row(
            "SELECT metadata_json FROM files WHERE path = ?1",
            rusqlite::params![p.to_string_lossy()], |r| r.get(0),
        ).unwrap();
        assert!(cached.is_some());
    }

    #[test]
    fn ai_returns_capped_snippet() {
        let td = tempfile::tempdir().unwrap();
        let p = td.path().join("a.txt");
        fs::write(&p, "x".repeat(70_000)).unwrap();
        let pool = open_in_memory().unwrap();
        scan(&pool, td.path(), &ScanOptions { gc: true, thread_count: None }).unwrap();
        let v = describe_file(&pool, &p, DescribeDepth::Ai { cap_bytes: 32 * 1024 }).unwrap();
        let s = v["snippet"]["snippet_text"].as_str().unwrap();
        assert_eq!(s.len(), 32 * 1024);
    }
}
```

- [ ] **Step 3: Run tests**

Run: `cargo test -p filereview-core describe::`
Expected: both pass.

- [ ] **Step 4: Expose CLI commands for describe**

Edit `crates/filereview-cli/src/main.rs` — add `Describe { path: PathBuf, #[arg(long)] ai: bool }` variant and wire it.

```rust
// in enum Cmd
Describe { path: PathBuf, #[arg(long)] ai: bool },
```

```rust
// in match
Cmd::Describe { path, ai } => {
    let depth = if ai { describe::DescribeDepth::Ai { cap_bytes: 32 * 1024 } } else { describe::DescribeDepth::Peek };
    let v = describe::describe_file(&pool, &path, depth)?;
    println!("{}", serde_json::to_string_pretty(&v)?);
}
```

- [ ] **Step 5: Smoke test**

```bash
echo "line1\nline2" > /tmp/fr_test.txt
./target/release/filereview-cli scan /tmp
./target/release/filereview-cli describe /tmp/fr_test.txt
```

Expected: JSON with `"extractor":"text"` and `"line_count":2`.

- [ ] **Step 6: Commit**

```bash
git add crates/filereview-core crates/filereview-cli
git commit -m "feat(core,cli): describe_file with peek cache and AI snippet"
```

---

# Milestone 10 — MCP server

End state: `filereview-mcp` registers every core function as an MCP tool over stdio; `claude mcp add filereview-mcp -- /path/to/binary` makes them available in Claude Code.

## Task 10.1: rmcp stdio skeleton

**Files:**
- Modify: `crates/filereview-mcp/Cargo.toml`
- Modify: `crates/filereview-mcp/src/main.rs`

**Interfaces:**
- Produces: running stdio MCP server that handshakes and exposes a `ping` tool for smoke-testing.

- [ ] **Step 1: Add deps**

```toml
rmcp = { version = "0.2", features = ["server", "transport-io"] }
tokio = { version = "1", features = ["rt-multi-thread", "macros", "io-std"] }
serde.workspace = true
serde_json.workspace = true
filereview-core = { path = "../filereview-core" }
dirs = "5"
```

- [ ] **Step 2: Implement skeleton server with a ping tool**

```rust
use anyhow::Result;
use rmcp::{ServiceExt, model::*, tool};
use std::path::PathBuf;

#[derive(Clone)]
struct FileReviewServer {
    pool: std::sync::Arc<filereview_core::db::DbPool>,
}

#[tool(tool_box)]
impl FileReviewServer {
    #[tool(description = "Smoke test. Returns 'pong'.")]
    async fn ping(&self) -> Result<CallToolResult, rmcp::Error> {
        Ok(CallToolResult::success(vec![Content::text("pong")]))
    }
}

fn db_path() -> Result<PathBuf> {
    let base = dirs::data_dir().ok_or_else(|| anyhow::anyhow!("no data dir"))?;
    Ok(base.join("filereview/filereview.db"))
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let pool = std::sync::Arc::new(filereview_core::db::open(&db_path()?)?);
    let srv = FileReviewServer { pool };
    srv.serve((tokio::io::stdin(), tokio::io::stdout())).await?.waiting().await?;
    Ok(())
}
```

- [ ] **Step 3: Build**

Run: `cargo build -p filereview-mcp --release`
Expected: builds clean.

- [ ] **Step 4: Register with Claude Code and verify `ping`**

```bash
claude mcp add filereview-mcp -- $(pwd)/target/release/filereview-mcp
```

In a Claude Code session, call the `ping` tool. Expected response: `pong`.

- [ ] **Step 5: Commit**

```bash
git add crates/filereview-mcp
git commit -m "feat(mcp): stdio server skeleton with ping tool"
```

## Task 10.2: Register read-only tools

**Files:** Modify: `crates/filereview-mcp/src/main.rs`

**Tools to add (one impl block per tool, same pattern as `ping`):**

- `list_scan_roots` — no args, returns JSON of `Vec<ScanRoot>`.
- `add_scan_root { path: String }` — returns the added root.
- `remove_scan_root { path: String }` — returns `{ "ok": true }`.
- `scan { root: Option<String>, gc: Option<bool> }` — runs scan on one root or all; returns the `ScanReport`.
- `query { where_sql: String, limit: Option<i64> }` — returns rows as JSON array.
- `find_duplicates { min_size_bytes: Option<i64> }` — returns `Vec<DuplicateGroup>`.
- `find_similar_names { root: Option<String> }` — returns `Vec<SimilarGroup>`.
- `stats` — returns the `stats()` JSON (same shape as spec).

- [ ] **Step 1: Add each tool**

For every tool, follow the pattern (showing `scan` as an example — repeat for all):

```rust
use serde::{Deserialize, Serialize};
use rmcp::tool as mcp_tool;

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
struct ScanArgs {
    root: Option<String>,
    gc: Option<bool>,
}

#[tool(tool_box)]
impl FileReviewServer {
    #[tool(description = "Scan one root (or all if omitted). Returns per-root reports.")]
    async fn scan(&self, #[tool(aggr)] args: ScanArgs) -> Result<CallToolResult, rmcp::Error> {
        let opts = filereview_core::scan::ScanOptions {
            gc: args.gc.unwrap_or(true),
            thread_count: None,
        };
        let pool = self.pool.clone();
        let out = tokio::task::spawn_blocking(move || -> anyhow::Result<serde_json::Value> {
            let roots: Vec<PathBuf> = match args.root {
                Some(r) => vec![PathBuf::from(r)],
                None => filereview_core::roots::list_scan_roots(&pool)?
                    .into_iter().map(|r| r.root).collect(),
            };
            let mut reports = Vec::new();
            for root in roots {
                let r = filereview_core::scan::scan(&pool, &root, &opts)?;
                reports.push(serde_json::json!({
                    "root": root,
                    "files_seen": r.files_seen,
                    "files_added": r.files_added,
                    "files_updated": r.files_updated,
                    "files_removed": r.files_removed,
                    "elapsed_seconds": r.elapsed_seconds,
                }));
            }
            Ok(serde_json::Value::Array(reports))
        }).await.map_err(|e| rmcp::Error::internal_error(e.to_string(), None))??;
        Ok(CallToolResult::success(vec![Content::text(out.to_string())]))
    }
}
```

Add `schemars = "0.8"` to `filereview-mcp/Cargo.toml` and `rmcp` feature `"schemars"` if required.

Write analogous blocks for the other seven tools. Use `#[tool(aggr)]` for multi-arg tools and plain parameters for single-arg ones.

- [ ] **Step 2: Build and verify in Claude Code**

Run: `cargo build -p filereview-mcp --release`
Expected: builds clean.

In Claude Code: list MCP tools; call `list_scan_roots` (expect `[]`); call `add_scan_root({path: "/Users/shane.wright/Documents"})`; call `scan`; call `stats`.

- [ ] **Step 3: Commit**

```bash
git add crates/filereview-mcp
git commit -m "feat(mcp): register read-only + scan tools"
```

## Task 10.3: Register describe/annotate

**Files:** Modify: `crates/filereview-mcp/src/main.rs`

Add:
- `describe_file { path: String, depth: Option<String> }` — `depth` is `"peek"` (default) or `"ai"`. Returns describe JSON.
- `annotate_file { path: String, description: String }` — returns `{ "ok": true }`.

Use the same `spawn_blocking` wrapper. Build and verify in Claude Code.

Commit: `feat(mcp): describe_file and annotate_file tools`

## Task 10.4: Register quarantine/restore/list_quarantine

Add the three quarantine tools using the same pattern. Commit: `feat(mcp): quarantine tools`.

## Task 10.5: Register prepare_delete/delete_files

Add both. The MCP response for `prepare_delete` includes the `warning` field verbatim from `DeleteTokenPayload`. Commit: `feat(mcp): two-step delete tools`.

---

# Milestone 11 — Web UI

End state: `filereview-web` binds `127.0.0.1:4280`, serves a single-page app from embedded assets, and exposes JSON endpoints 1:1 with MCP tools.

## Task 11.1: axum skeleton + static assets

**Files:**
- Modify: `crates/filereview-web/Cargo.toml`
- Create: `crates/filereview-web/assets/index.html` (minimal shell)
- Create: `crates/filereview-web/assets/app.css` (empty for now)
- Create: `crates/filereview-web/assets/app.js` (empty for now)
- Modify: `crates/filereview-web/src/main.rs`

**Deps:**

```toml
axum = { version = "0.7", features = ["macros"] }
tower-http = { version = "0.5", features = ["cors"] }
tokio = { version = "1", features = ["rt-multi-thread", "macros", "signal"] }
serde.workspace = true
serde_json.workspace = true
filereview-core = { path = "../filereview-core" }
dirs = "5"
```

- [ ] **Step 1: Write a minimal HTML shell**

`assets/index.html`:

```html
<!doctype html>
<html>
  <head>
    <meta charset="utf-8"/>
    <title>FileReview</title>
    <link rel="stylesheet" href="/app.css"/>
  </head>
  <body>
    <h1>FileReview</h1>
    <div id="app"></div>
    <script src="/app.js"></script>
  </body>
</html>
```

- [ ] **Step 2: Implement `main.rs`**

```rust
use anyhow::Result;
use axum::{Router, routing::get, response::{Html, Response}, http::header};
use std::path::PathBuf;
use std::sync::Arc;

const INDEX: &str = include_str!("../assets/index.html");
const APP_JS: &str = include_str!("../assets/app.js");
const APP_CSS: &str = include_str!("../assets/app.css");

#[derive(Clone)]
struct AppState {
    pool: Arc<filereview_core::db::DbPool>,
}

fn db_path() -> Result<PathBuf> {
    let base = dirs::data_dir().ok_or_else(|| anyhow::anyhow!("no data dir"))?;
    Ok(base.join("filereview/filereview.db"))
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<()> {
    tracing_subscriber::fmt().with_env_filter(
        tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into())
    ).init();
    let state = AppState { pool: Arc::new(filereview_core::db::open(&db_path()?)?) };
    let app = Router::new()
        .route("/", get(|| async { Html(INDEX) }))
        .route("/app.js", get(|| async {
            Response::builder().header(header::CONTENT_TYPE, "application/javascript").body(APP_JS.into()).unwrap()
        }))
        .route("/app.css", get(|| async {
            Response::builder().header(header::CONTENT_TYPE, "text/css").body(APP_CSS.into()).unwrap()
        }))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:4280").await?;
    tracing::info!("listening on http://127.0.0.1:4280");
    axum::serve(listener, app).await?;
    Ok(())
}
```

- [ ] **Step 3: Build and run**

Run: `cargo run -p filereview-web --release` in one terminal.

In another: `curl -s http://127.0.0.1:4280/ | head -5`
Expected: HTML output with `<title>FileReview</title>`.

- [ ] **Step 4: Commit**

```bash
git add crates/filereview-web
git commit -m "feat(web): axum skeleton with embedded SPA shell"
```

## Task 11.2: HTTP API endpoints mirroring MCP tools

**Files:** Create: `crates/filereview-web/src/routes.rs`; Modify: `main.rs`.

Add JSON endpoints exactly as listed in the spec §"Web UI → HTTP API". Each handler wraps the equivalent core function the same way MCP tools do, via `tokio::task::spawn_blocking`. Use `axum::Json<T>` for bodies and responses.

- [ ] **Step 1: Define routes module**

```rust
use axum::{extract::{State, Query, Path as AxPath}, Json, http::StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use crate::AppState;

fn err(e: impl std::fmt::Display) -> (StatusCode, String) {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string())
}

pub async fn get_stats(State(s): State<AppState>) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let conn = pool.0.get()?;
        let files: i64 = conn.query_row("SELECT count(*) FROM files", [], |r| r.get(0))?;
        let bytes: i64 = conn.query_row("SELECT COALESCE(sum(size_bytes),0) FROM files", [], |r| r.get(0))?;
        let hashed: i64 = conn.query_row("SELECT count(*) FROM files WHERE sha256 IS NOT NULL", [], |r| r.get(0))?;
        Ok(serde_json::json!({ "files": files, "bytes": bytes, "hashed": hashed }))
    }).await.map_err(err)?.map(Json).map_err(err)
}

#[derive(Deserialize)] pub struct RootBody { pub path: String }

pub async fn list_roots(State(s): State<AppState>) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    tokio::task::spawn_blocking(move || Ok::<_, anyhow::Error>(serde_json::to_value(filereview_core::roots::list_scan_roots(&pool)?)?))
        .await.map_err(err)?.map(Json).map_err(err)
}

pub async fn add_root(State(s): State<AppState>, Json(b): Json<RootBody>) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    tokio::task::spawn_blocking(move || Ok::<_, anyhow::Error>(serde_json::to_value(filereview_core::roots::add_scan_root(&pool, &PathBuf::from(b.path))?)?))
        .await.map_err(err)?.map(Json).map_err(err)
}

// ...follow the same pattern for every remaining endpoint:
// remove_root, scan, scan_events (SSE), query, find_duplicates, find_similar_names,
// get_file (describe), annotate, quarantine, restore_quarantine, list_quarantine,
// prepare_delete, confirm_delete.
```

- [ ] **Step 2: Wire into router in `main.rs`**

```rust
use axum::routing::{get, post, delete};
mod routes;

// in main(), replace the `Router::new()` chain to include:
let app = Router::new()
    .route("/", get(|| async { Html(INDEX) }))
    .route("/app.js", get(|| async {
        Response::builder().header(header::CONTENT_TYPE, "application/javascript").body(APP_JS.into()).unwrap()
    }))
    .route("/app.css", get(|| async {
        Response::builder().header(header::CONTENT_TYPE, "text/css").body(APP_CSS.into()).unwrap()
    }))
    .route("/api/stats", get(routes::get_stats))
    .route("/api/roots", get(routes::list_roots).post(routes::add_root))
    // ...and so on for every endpoint
    .with_state(state);
```

- [ ] **Step 3: Verify via curl**

```bash
curl -s http://127.0.0.1:4280/api/stats
# → {"files":0,"bytes":0,"hashed":0}
curl -s -XPOST -H 'content-type: application/json' -d '{"path":"/tmp"}' http://127.0.0.1:4280/api/roots
```

- [ ] **Step 4: Commit**

```bash
git add crates/filereview-web
git commit -m "feat(web): json endpoints mirroring mcp tools"
```

## Task 11.3: SSE scan progress

**Files:** Modify: `crates/filereview-web/src/routes.rs` and `main.rs`.

Add `GET /api/scan/events` that streams per-event progress via Server-Sent Events as a scan runs. Use `axum::response::sse::{Sse, Event}` and a `tokio::sync::broadcast` channel in `AppState`. Emit one event per 500 files seen plus a final event when a scan finishes.

- [ ] **Step 1: Add broadcast channel to AppState and emit events**

```rust
// in AppState
pub tx: tokio::sync::broadcast::Sender<serde_json::Value>,
```

In the scan handler, clone `s.tx` into the `spawn_blocking` closure and send progress via `tx.send(...)`.

- [ ] **Step 2: Add SSE route**

```rust
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::stream::StreamExt;

pub async fn scan_events(State(s): State<AppState>) -> Sse<impl futures_util::Stream<Item = Result<Event, std::convert::Infallible>>> {
    let rx = s.tx.subscribe();
    let stream = tokio_stream::wrappers::BroadcastStream::new(rx).filter_map(|r| async move {
        r.ok().map(|v| Ok(Event::default().data(v.to_string())))
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}
```

Add deps `futures-util = "0.3"`, `tokio-stream = { version = "0.1", features = ["sync"] }`.

- [ ] **Step 3: Commit**

```bash
git add crates/filereview-web
git commit -m "feat(web): sse scan progress events"
```

## Tasks 11.4–11.9: Build each UI page

One task per page. Each edits `assets/index.html`, `app.css`, `app.js` only — no new deps. Keep JS to a single file using `fetch()` and vanilla DOM manipulation (no frameworks). Each task:

- Adds the navigation link and a `<section id="page-X">` to `index.html`.
- Adds the page's render function + handlers to `app.js`.
- Adds the page's CSS to `app.css`.
- Includes a manual browser test checklist in the commit body (click here, expect X).

### Task 11.4: Dashboard page

Stat cards (files, bytes, duplicates, quarantined-active), scan progress stream subscribed via `EventSource('/api/scan/events')`.

Commit: `feat(web): dashboard page`

### Task 11.5: Scan roots page

List with add/remove form; per-root "Scan now" button. Uses `/api/roots` and `/api/scan`.

Commit: `feat(web): scan roots page`

### Task 11.6: Browse page

Sortable table of files via `/api/query` (where defaults `"1=1"`, user can type filters). Row click opens drawer calling `/api/files/:id` for deep detail.

Commit: `feat(web): browse page with detail drawer`

### Task 11.7: Duplicates page

Group cards from `/api/duplicates`. Keeper has a green border + badge; delete-recommended rows have a checkbox; "Quarantine selected" button bundles into one `/api/quarantine` POST.

Commit: `feat(web): duplicates page with quarantine action`

### Task 11.8: Similar names page

Same card shape as duplicates but no verdicts.

Commit: `feat(web): similar names page`

### Task 11.9: Quarantine page + delete flow

List from `/api/quarantine`. "Restore" button posts to `/api/quarantine/restore`. "Delete to Trash" triggers a modal: `POST /api/delete/prepare` → show warning + file count → "Confirm" → `POST /api/delete/confirm` with the token.

Commit: `feat(web): quarantine page and two-step delete modal`

---

# Milestone 11B — AI description providers (Ollama)

End state: `generate_description(path)` produces a one-sentence description for a file using a local Ollama instance; MCP, CLI, and web all expose it; config file selects the provider. Zero Claude tokens for routine use.

## Task 11B.1: Config file loader + `DescriptionProvider` trait

**Files:**
- Modify: `crates/filereview-core/Cargo.toml`
- Create: `crates/filereview-core/src/config.rs`
- Modify: `crates/filereview-core/src/lib.rs`

**Interfaces:**
- Produces:
  - `pub struct AiConfig { pub provider: String, pub ollama: OllamaConfig }`
  - `pub struct OllamaConfig { pub url: String, pub model: String, pub timeout_secs: u64, pub max_input_chars: usize }`
  - `pub fn load_or_create() -> FrResult<AiConfig>` — reads `~/Library/Application Support/filereview/config.toml`; if missing, writes defaults and returns them.
  - `pub fn save(cfg: &AiConfig) -> FrResult<()>`
  - `pub trait DescriptionProvider: Send + Sync { fn name(&self) -> &'static str; fn model(&self) -> &str; fn generate(&self, ctx: &DescriptionContext) -> FrResult<String>; }`
  - `pub struct DescriptionContext { pub path: PathBuf, pub name: String, pub mime: Option<String>, pub size_bytes: i64, pub modified_iso: String, pub metadata_json: Option<String>, pub snippet: Option<String> }`

- [ ] **Step 1: Add deps**

```toml
# filereview-core/Cargo.toml [dependencies]
toml = "0.8"
chrono = { version = "0.4", default-features = false, features = ["clock"] }
dirs = "5"
```

- [ ] **Step 2: Create `config.rs` with failing tests**

```rust
use crate::error::{FrError, FrResult};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiConfig {
    pub provider: String,
    pub ollama: OllamaConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OllamaConfig {
    pub url: String,
    pub model: String,
    pub timeout_secs: u64,
    pub max_input_chars: usize,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            provider: "ollama".into(),
            ollama: OllamaConfig {
                url: "http://localhost:11434".into(),
                model: "llama3.2:3b".into(),
                timeout_secs: 60,
                max_input_chars: 6000,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FullConfig {
    ai: AiConfig,
}

fn config_path() -> FrResult<PathBuf> {
    let base = dirs::data_dir().ok_or_else(|| FrError::Invalid("no data dir".into()))?;
    Ok(base.join("filereview/config.toml"))
}

pub fn load_or_create() -> FrResult<AiConfig> {
    let p = config_path()?;
    if !p.exists() {
        let def = AiConfig::default();
        save(&def)?;
        return Ok(def);
    }
    let s = std::fs::read_to_string(&p)?;
    let full: FullConfig = toml::from_str(&s)
        .map_err(|e| FrError::Invalid(format!("config parse: {e}")))?;
    Ok(full.ai)
}

pub fn save(cfg: &AiConfig) -> FrResult<()> {
    let p = config_path()?;
    if let Some(parent) = p.parent() { std::fs::create_dir_all(parent)?; }
    let out = toml::to_string_pretty(&FullConfig { ai: cfg.clone() })
        .map_err(|e| FrError::Invalid(format!("config serialize: {e}")))?;
    std::fs::write(&p, out)?;
    Ok(())
}

pub trait DescriptionProvider: Send + Sync {
    fn name(&self) -> &'static str;
    fn model(&self) -> &str;
    fn generate(&self, ctx: &DescriptionContext) -> FrResult<String>;
}

pub struct DescriptionContext {
    pub path: PathBuf,
    pub name: String,
    pub mime: Option<String>,
    pub size_bytes: i64,
    pub modified_iso: String,
    pub metadata_json: Option<String>,
    pub snippet: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_ollama() {
        let d = AiConfig::default();
        assert_eq!(d.provider, "ollama");
        assert_eq!(d.ollama.model, "llama3.2:3b");
    }

    #[test]
    fn roundtrip_toml() {
        let d = AiConfig::default();
        let s = toml::to_string(&FullConfig { ai: d.clone() }).unwrap();
        let back: FullConfig = toml::from_str(&s).unwrap();
        assert_eq!(back.ai, d);
    }
}
```

- [ ] **Step 3: Register + test**

Add `pub mod config;` to `lib.rs`.

Run: `cargo test -p filereview-core config::`
Expected: both pass.

- [ ] **Step 4: Commit**

```bash
git add crates/filereview-core
git commit -m "feat(core): ai config loader and DescriptionProvider trait"
```

## Task 11B.2: `OllamaProvider` implementation

**Files:**
- Modify: `crates/filereview-core/Cargo.toml`
- Create: `crates/filereview-core/src/providers/mod.rs`
- Create: `crates/filereview-core/src/providers/ollama.rs`
- Create: `crates/filereview-core/src/providers/claude_snippet.rs`
- Modify: `crates/filereview-core/src/lib.rs`

**Interfaces:**
- Produces:
  - `pub struct OllamaProvider { cfg: OllamaConfig }` implementing `DescriptionProvider`.
  - `pub struct ClaudeSnippetProvider;` implementing `DescriptionProvider` (returns a sentinel string so callers know to use `describe_file(ai)` instead).
  - `pub fn build_provider(cfg: &AiConfig) -> FrResult<Box<dyn DescriptionProvider>>`.

- [ ] **Step 1: Add dep**

```toml
ureq = { version = "2", features = ["json"] }
```

(Synchronous HTTP keeps this out of the async runtime and avoids pulling tokio into a sync path.)

- [ ] **Step 2: Create `providers/mod.rs`**

```rust
use crate::config::{AiConfig, DescriptionProvider};
use crate::error::{FrError, FrResult};

pub mod ollama;
pub mod claude_snippet;

pub fn build_provider(cfg: &AiConfig) -> FrResult<Box<dyn DescriptionProvider>> {
    match cfg.provider.as_str() {
        "ollama" => Ok(Box::new(ollama::OllamaProvider::new(cfg.ollama.clone()))),
        "claude_snippet" => Ok(Box::new(claude_snippet::ClaudeSnippetProvider)),
        other => Err(FrError::Invalid(format!("unknown ai provider: {other}"))),
    }
}
```

- [ ] **Step 3: Implement `OllamaProvider` with failing test**

`crates/filereview-core/src/providers/ollama.rs`:

```rust
use crate::config::{DescriptionContext, DescriptionProvider, OllamaConfig};
use crate::error::{FrError, FrResult};
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub struct OllamaProvider {
    cfg: OllamaConfig,
}

impl OllamaProvider {
    pub fn new(cfg: OllamaConfig) -> Self { Self { cfg } }
}

#[derive(Serialize)]
struct ChatMessage<'a> { role: &'a str, content: &'a str }

#[derive(Serialize)]
struct ChatReq<'a> {
    model: &'a str,
    messages: Vec<ChatMessage<'a>>,
    stream: bool,
}

#[derive(Deserialize)]
struct ChatResp { message: ChatRespMessage }

#[derive(Deserialize)]
struct ChatRespMessage { content: String }

const SYSTEM_PROMPT: &str = "You are a file cataloger. Describe what this file appears to be in one sentence. Be specific: name the document type, topic, or subject. If the content is empty or unreadable, say so plainly. Do not invent details.";

impl DescriptionProvider for OllamaProvider {
    fn name(&self) -> &'static str { "ollama" }
    fn model(&self) -> &str { &self.cfg.model }

    fn generate(&self, ctx: &DescriptionContext) -> FrResult<String> {
        let snippet_trunc = ctx.snippet.as_deref().map(|s| {
            if s.len() > self.cfg.max_input_chars { &s[..self.cfg.max_input_chars] } else { s }
        }).unwrap_or("binary — no text snippet available");

        let user = format!(
            "File metadata:\n  name: {}\n  mime: {}\n  size: {} bytes\n  modified: {}\n  path: {}\n\nFormat-specific metadata (from extractor): {}\n\nContent snippet (first {} chars):\n{}",
            ctx.name,
            ctx.mime.as_deref().unwrap_or("?"),
            ctx.size_bytes,
            ctx.modified_iso,
            ctx.path.display(),
            ctx.metadata_json.as_deref().unwrap_or("{}"),
            snippet_trunc.len(),
            snippet_trunc,
        );

        let body = ChatReq {
            model: &self.cfg.model,
            messages: vec![
                ChatMessage { role: "system", content: SYSTEM_PROMPT },
                ChatMessage { role: "user", content: &user },
            ],
            stream: false,
        };

        let url = format!("{}/api/chat", self.cfg.url.trim_end_matches('/'));
        let resp = ureq::agent()
            .request("POST", &url)
            .timeout(Duration::from_secs(self.cfg.timeout_secs))
            .send_json(&body);

        match resp {
            Ok(r) => {
                let parsed: ChatResp = r.into_json()
                    .map_err(|e| FrError::Invalid(format!("ollama response parse: {e}")))?;
                let trimmed = parsed.message.content.trim().to_string();
                if trimmed.is_empty() {
                    return Err(FrError::Invalid("ollama returned empty content".into()));
                }
                Ok(trimmed)
            }
            Err(ureq::Error::Status(_, r)) => {
                let body = r.into_string().unwrap_or_default();
                if body.contains("model") && body.contains("not found") {
                    Err(FrError::Invalid(format!(
                        "model '{}' not found — pull it: ollama pull {}",
                        self.cfg.model, self.cfg.model
                    )))
                } else {
                    Err(FrError::Invalid(format!("ollama http error: {body}")))
                }
            }
            Err(ureq::Error::Transport(t)) => {
                Err(FrError::Invalid(format!(
                    "ollama not reachable at {} — start it with: ollama serve ({})",
                    self.cfg.url, t
                )))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn reports_helpful_error_when_unreachable() {
        let p = OllamaProvider::new(OllamaConfig {
            url: "http://127.0.0.1:1".into(),  // guaranteed nothing listens
            model: "llama3.2:3b".into(),
            timeout_secs: 2,
            max_input_chars: 100,
        });
        let r = p.generate(&DescriptionContext {
            path: PathBuf::from("/tmp/x.txt"),
            name: "x.txt".into(),
            mime: Some("text/plain".into()),
            size_bytes: 10,
            modified_iso: "2026-12-28T00:00:00Z".into(),
            metadata_json: None,
            snippet: Some("hello".into()),
        });
        let err = r.unwrap_err().to_string();
        assert!(err.contains("ollama not reachable"), "got: {err}");
    }
}
```

- [ ] **Step 4: Implement `ClaudeSnippetProvider`**

`crates/filereview-core/src/providers/claude_snippet.rs`:

```rust
use crate::config::{DescriptionContext, DescriptionProvider};
use crate::error::FrResult;

pub struct ClaudeSnippetProvider;

impl DescriptionProvider for ClaudeSnippetProvider {
    fn name(&self) -> &'static str { "claude_snippet" }
    fn model(&self) -> &str { "claude" }

    fn generate(&self, _ctx: &DescriptionContext) -> FrResult<String> {
        // Signal to callers that they should use describe_file(ai) + annotate_file instead.
        Ok("__USE_DESCRIBE_FILE_AI__".into())
    }
}
```

- [ ] **Step 5: Register + test**

Add `pub mod providers;` to `lib.rs`.

Run: `cargo test -p filereview-core providers::`
Expected: the unreachable-ollama test passes.

- [ ] **Step 6: Commit**

```bash
git add crates/filereview-core
git commit -m "feat(core): ollama and claude-snippet description providers"
```

## Task 11B.3: `generate_description` and `describe_many` in core; CLI, MCP, web wiring

**Files:**
- Modify: `crates/filereview-core/src/describe.rs`
- Modify: `crates/filereview-cli/src/main.rs`
- Modify: `crates/filereview-mcp/src/main.rs`
- Modify: `crates/filereview-web/src/routes.rs`
- Modify: `crates/filereview-web/src/main.rs`

**Interfaces:**
- Produces:
  - `pub struct DescriptionResult { pub path: PathBuf, pub description: String, pub provider: String, pub model: String, pub elapsed_seconds: f64 }`
  - `pub fn generate_description(pool: &DbPool, path: &Path) -> FrResult<DescriptionResult>`
  - `pub fn describe_many(pool: &DbPool, where_sql: &str, limit: usize) -> FrResult<Vec<DescriptionResult>>`

- [ ] **Step 1: Extend `describe.rs`**

Add at the top:

```rust
use crate::config::{load_or_create, DescriptionContext};
use crate::providers::build_provider;
use chrono::{TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::time::{Instant, Duration, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DescriptionResult {
    pub path: PathBuf,
    pub description: String,
    pub provider: String,
    pub model: String,
    pub elapsed_seconds: f64,
}

pub fn generate_description(pool: &DbPool, path: &Path) -> FrResult<DescriptionResult> {
    let started = Instant::now();
    let cfg = load_or_create()?;
    let provider = build_provider(&cfg)?;

    // Peek first so metadata_json is cached.
    let peek = describe_file(pool, path, DescribeDepth::Peek)?;

    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    let row = crate::scan::get_file_by_path(&conn, path)?
        .ok_or_else(|| FrError::NotFound(format!("not in files: {}", path.display())))?;

    // Build a snippet for text-like files; omit for large binaries.
    let snippet = if let Some(mime) = row.mime.as_deref() {
        if mime.starts_with("text/") && row.size_bytes < 8_000_000 {
            use std::io::Read;
            let mut f = std::fs::File::open(path)?;
            let mut buf = vec![0u8; cfg.ollama.max_input_chars];
            let n = f.read(&mut buf).unwrap_or(0);
            buf.truncate(n);
            Some(String::from_utf8_lossy(&buf).into_owned())
        } else { None }
    } else { None };

    let modified_iso = {
        let secs = row.modified as i64;
        Utc.timestamp_opt(secs, 0).single().map(|d| d.to_rfc3339()).unwrap_or_default()
    };

    let ctx = DescriptionContext {
        path: path.to_path_buf(),
        name: row.name.clone(),
        mime: row.mime.clone(),
        size_bytes: row.size_bytes,
        modified_iso,
        metadata_json: Some(serde_json::to_string(&peek).unwrap_or_default()),
        snippet,
    };

    let description = provider.generate(&ctx)?;
    if description == "__USE_DESCRIBE_FILE_AI__" {
        return Err(FrError::Invalid(
            "config says provider=claude_snippet — use describe_file(ai) + annotate_file instead".into()
        ));
    }

    conn.execute(
        "UPDATE files SET ai_description = ?1 WHERE path = ?2",
        rusqlite::params![description, path.to_string_lossy()]
    ).map_err(|e| FrError::Db(e.to_string()))?;

    Ok(DescriptionResult {
        path: path.to_path_buf(),
        description,
        provider: provider.name().to_string(),
        model: provider.model().to_string(),
        elapsed_seconds: started.elapsed().as_secs_f64(),
    })
}

pub fn describe_many(pool: &DbPool, where_sql: &str, limit: usize) -> FrResult<Vec<DescriptionResult>> {
    let rows = crate::query::query(pool, where_sql, limit as i64)?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        match generate_description(pool, &r.path) {
            Ok(res) => out.push(res),
            Err(e) => {
                tracing::warn!("describe_many: {} failed: {}", r.path.display(), e);
            }
        }
    }
    Ok(out)
}
```

Add a test:

```rust
#[cfg(test)]
mod generate_tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::scan::{scan, ScanOptions};
    use std::fs;

    #[test]
    fn surfaces_unreachable_ollama_cleanly() {
        let td = tempfile::tempdir().unwrap();
        let p = td.path().join("a.txt");
        fs::write(&p, "hello").unwrap();
        let pool = open_in_memory().unwrap();
        scan(&pool, td.path(), &ScanOptions { gc: true, thread_count: None }).unwrap();

        // Point config at an unreachable Ollama for this test.
        let mut cfg = crate::config::AiConfig::default();
        cfg.ollama.url = "http://127.0.0.1:1".into();
        cfg.ollama.timeout_secs = 2;
        crate::config::save(&cfg).unwrap();

        let r = generate_description(&pool, &p);
        assert!(r.is_err());
        assert!(r.unwrap_err().to_string().contains("ollama not reachable"));
    }
}
```

- [ ] **Step 2: Run tests**

Run: `cargo test -p filereview-core describe::generate_tests`
Expected: pass.

- [ ] **Step 3: Add CLI subcommands**

In `crates/filereview-cli/src/main.rs` add variants:

```rust
GenerateDescription { path: PathBuf },
DescribeMany { r#where: String, #[arg(long, default_value_t = 20)] limit: usize },
Config { #[command(subcommand)] op: ConfigOp },
```

```rust
#[derive(Subcommand)]
enum ConfigOp {
    Show,
    SetProvider { name: String },
    SetModel { model: String },
}
```

Wire them:

```rust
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
        ConfigOp::SetProvider { name } => { cfg.provider = name; save(&cfg)?; }
        ConfigOp::SetModel { model } => { cfg.ollama.model = model; save(&cfg)?; }
    }
}
```

- [ ] **Step 4: Add MCP tools**

In `crates/filereview-mcp/src/main.rs`, following the pattern from Task 10.2, add two tools:

```rust
#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
struct GenerateDescriptionArgs { path: String }

#[tool(tool_box)]
impl FileReviewServer {
    #[tool(description = "Generate an AI description using the configured provider (default: local Ollama). Stores result in ai_description. Zero Claude tokens.")]
    async fn generate_description(&self, #[tool(aggr)] args: GenerateDescriptionArgs) -> Result<CallToolResult, rmcp::Error> {
        let pool = self.pool.clone();
        let out = tokio::task::spawn_blocking(move || -> anyhow::Result<serde_json::Value> {
            let r = filereview_core::describe::generate_description(&pool, std::path::Path::new(&args.path))?;
            Ok(serde_json::to_value(r)?)
        }).await.map_err(|e| rmcp::Error::internal_error(e.to_string(), None))??;
        Ok(CallToolResult::success(vec![Content::text(out.to_string())]))
    }

    #[tool(description = "Bulk-describe files matching a WHERE clause using the configured provider.")]
    async fn describe_many(&self, #[tool(aggr)] args: DescribeManyArgs) -> Result<CallToolResult, rmcp::Error> {
        let pool = self.pool.clone();
        let out = tokio::task::spawn_blocking(move || -> anyhow::Result<serde_json::Value> {
            let rs = filereview_core::describe::describe_many(&pool, &args.where_sql, args.limit.unwrap_or(20))?;
            Ok(serde_json::to_value(rs)?)
        }).await.map_err(|e| rmcp::Error::internal_error(e.to_string(), None))??;
        Ok(CallToolResult::success(vec![Content::text(out.to_string())]))
    }
}

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
struct DescribeManyArgs { where_sql: String, limit: Option<usize> }
```

- [ ] **Step 5: Add web endpoints**

In `crates/filereview-web/src/routes.rs`:

```rust
#[derive(Deserialize)] pub struct GenerateBody { pub path: String }

pub async fn describe_generate(State(s): State<AppState>, Json(b): Json<GenerateBody>) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let r = filereview_core::describe::generate_description(&pool, std::path::Path::new(&b.path))?;
        Ok(serde_json::to_value(r)?)
    }).await.map_err(err)?.map(Json).map_err(err)
}

#[derive(Deserialize)] pub struct DescribeManyBody { pub where_sql: String, pub limit: Option<usize> }

pub async fn describe_many(State(s): State<AppState>, Json(b): Json<DescribeManyBody>) -> Result<Json<Value>, (StatusCode, String)> {
    let pool = s.pool.clone();
    tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
        let rs = filereview_core::describe::describe_many(&pool, &b.where_sql, b.limit.unwrap_or(20))?;
        Ok(serde_json::to_value(rs)?)
    }).await.map_err(err)?.map(Json).map_err(err)
}

pub async fn config_get(State(_s): State<AppState>) -> Result<Json<Value>, (StatusCode, String)> {
    let cfg = filereview_core::config::load_or_create().map_err(err)?;
    Ok(Json(serde_json::to_value(cfg).map_err(err)?))
}

pub async fn config_set(State(_s): State<AppState>, Json(b): Json<Value>) -> Result<Json<Value>, (StatusCode, String)> {
    let cfg: filereview_core::config::AiConfig = serde_json::from_value(b).map_err(err)?;
    filereview_core::config::save(&cfg).map_err(err)?;
    Ok(Json(serde_json::to_value(cfg).map_err(err)?))
}
```

Register routes in `main.rs`:

```rust
.route("/api/describe/generate", post(routes::describe_generate))
.route("/api/describe/many",     post(routes::describe_many))
.route("/api/config",            get(routes::config_get).post(routes::config_set))
```

- [ ] **Step 6: Add "Generate description" button to Browse drawer**

Modify `crates/filereview-web/assets/app.js` to add a button in the file-detail drawer that calls `POST /api/describe/generate {path}` and shows the returned description inline. Plus a small Settings page (new `#page-settings`) that GETs `/api/config` and POSTs changes for provider and model.

- [ ] **Step 7: Build and smoke-test with a real Ollama**

Prereq: `ollama serve` is running locally, and `ollama pull llama3.2:3b` has been run.

```bash
cargo build --workspace --release
./target/release/filereview-cli config show
echo "This is a quarterly budget summary for the marketing team covering Q3 2024." > /tmp/fr_budget.txt
./target/release/filereview-cli scan /tmp
./target/release/filereview-cli generate-description /tmp/fr_budget.txt
```

Expected: JSON with `provider: "ollama"`, `model: "llama3.2:3b"`, and a `description` that mentions "budget" or "marketing" or "Q3".

- [ ] **Step 8: Commit**

```bash
git add crates/filereview-core crates/filereview-cli crates/filereview-mcp crates/filereview-web
git commit -m "feat: ollama-powered generate_description across cli, mcp, and web"
```

---

# Milestone 12 — Network drive integration

End state: `scan` and `hash_candidates` branch on `is_network_volume`; GC defaults differ; extractors skip oversized files; `prepare_delete` per-file network check adds the warning.

## Task 12.1: Walker thread clamp and default GC on network roots

**Files:** Modify: `crates/filereview-core/src/scan.rs`, `crates/filereview-core/src/roots.rs`.

- [ ] **Step 1: In `scan()`, after computing `threads`, override for network roots**

```rust
let threads = {
    let desired = opts.thread_count.unwrap_or_else(num_cpus::get).max(1);
    if crate::paths::is_network_volume(root) { desired.min(2) } else { desired }
};
```

- [ ] **Step 2: Add default-GC override at call sites**

Create a helper on `ScanOptions`:

```rust
impl ScanOptions {
    pub fn for_root(root: &Path, override_gc: Option<bool>) -> Self {
        let gc = override_gc.unwrap_or_else(|| !crate::paths::is_network_volume(root));
        Self { gc, thread_count: None }
    }
}
```

Update CLI `Scan` command and MCP `scan` tool and web `/api/scan` to construct with `ScanOptions::for_root(root, explicit_gc_flag_opt)`.

- [ ] **Step 3: Test**

Write a test in `scan.rs` that flips `is_network_volume` via a feature-test stub (simplest: add a `#[cfg(test)] pub fn set_force_network(flag: bool)` thread-local override, use it in a test). Assert GC is skipped by default when flag is on.

If adding a test override is too invasive, document the behavior and rely on the acceptance criterion in Task 13 to validate manually.

- [ ] **Step 4: Commit**

```bash
git add crates/filereview-core crates/filereview-cli crates/filereview-mcp crates/filereview-web
git commit -m "feat(core): network-root walker clamp and GC default"
```

## Task 12.2: Per-file hash timeout on network roots

**Files:** Modify: `crates/filereview-core/src/duplicates.rs`

- [ ] **Step 1: Use network-aware timeout**

In `find_duplicates`, after loading candidate paths, choose the timeout based on whether *any* candidate is on a network volume:

```rust
let any_network = {
    let conn = pool.0.get().map_err(|e| FrError::Db(e.to_string()))?;
    let mut stmt = conn.prepare("SELECT path FROM files WHERE sha256 IS NULL AND size_bytes >= ?1 LIMIT 1000").map_err(|e| FrError::Db(e.to_string()))?;
    let mut rows = stmt.query(rusqlite::params![min_size_bytes]).map_err(|e| FrError::Db(e.to_string()))?;
    let mut hit = false;
    while let Some(r) = rows.next().map_err(|e| FrError::Db(e.to_string()))? {
        let p: String = r.get(0).unwrap();
        if crate::paths::is_network_volume(std::path::Path::new(&p)) { hit = true; break; }
    }
    hit
};
let timeout = if any_network { Some(std::time::Duration::from_secs(60)) } else { None };
hash_candidates(pool, min_size_bytes, timeout)?;
```

- [ ] **Step 2: Commit**

```bash
git add crates/filereview-core
git commit -m "feat(core): apply per-file hash timeout when any network candidate exists"
```

## Task 12.3: Extractor size skip over network

**Files:** Modify: `crates/filereview-core/src/describe.rs`

- [ ] **Step 1: Add size-skip branch**

Before calling `extract_peek`, check:

```rust
let over_net = crate::paths::is_network_volume(path) && row.size_bytes > 100 * 1024 * 1024;
if over_net {
    let v = serde_json::json!({ "extractor": "skipped", "skipped": "size_over_network", "size_bytes": row.size_bytes });
    conn.execute("UPDATE files SET metadata_json = ?1 WHERE path = ?2",
        rusqlite::params![v.to_string(), path.to_string_lossy()])
        .map_err(|e| FrError::Db(e.to_string()))?;
    match depth {
        DescribeDepth::Peek => return Ok(v),
        DescribeDepth::Ai { .. } => return Ok(serde_json::json!({ "peek": v, "snippet": null })),
    }
}
```

- [ ] **Step 2: Commit**

```bash
git add crates/filereview-core
git commit -m "feat(core): skip deep extractors for oversized files over the network"
```

## Task 12.4: Per-file network check in prepare_delete

This is already implemented in Task 7.2's `is_network_volume(&n)` loop — verify it stays in. Add a test in `deletion.rs` that simulates a network path (by constructing a `/Volumes/<fake>/...` path that does not exist and asserting `prepare_delete` fails cleanly with `NotFound` rather than panicking; and a second path under `/Volumes/<name>` IN the files table should produce the warning). If the test is impractical without a real mount, document and move on.

Commit if changed: `test(core): network warning covered in prepare_delete`.

---

# Milestone 13 — Final acceptance

End state: full acceptance criteria from the spec are verified end-to-end.

## Task 13.1: End-to-end integration test exercising web and MCP handlers

**Files:**
- Create: `crates/filereview-web/tests/end_to_end.rs`
- Create: `crates/filereview-mcp/tests/end_to_end.rs`

**Interfaces:** none new.

The point of this task is to prove the web and MCP surfaces produce identical output for the same operation — not by calling the core function twice, but by driving each surface and comparing results.

- [ ] **Step 1: Web end-to-end test**

```rust
use axum::body::to_bytes;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

#[tokio::test]
async fn find_duplicates_via_http() {
    let td = tempfile::tempdir().unwrap();
    let docs = td.path().join("Documents");
    let dls = td.path().join("Downloads");
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::create_dir_all(&dls).unwrap();
    std::fs::write(docs.join("r.pdf"), b"same bytes payload").unwrap();
    std::fs::write(dls.join("r.pdf"), b"same bytes payload").unwrap();

    // Build an in-process router with an in-memory DB (expose a test helper in main.rs: `pub fn build_test_router(pool: Arc<DbPool>) -> Router`).
    let pool = std::sync::Arc::new(filereview_core::db::open_in_memory().unwrap());
    filereview_core::scan::scan(&pool, td.path(), &filereview_core::scan::ScanOptions { gc: true, thread_count: None }).unwrap();
    let app = filereview_web::build_test_router(pool);

    let req = Request::builder().method("POST").uri("/api/duplicates")
        .header("content-type", "application/json").body("{}".into()).unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v.as_array().unwrap().len(), 1);
}
```

Add `tower = "0.5"` as a dev-dep in `filereview-web/Cargo.toml`. Export `build_test_router` from `main.rs` behind `#[cfg(any(test, feature = "test-helpers"))]`.

- [ ] **Step 2: MCP end-to-end test**

```rust
use rmcp::{model::*, ServiceExt};

#[tokio::test]
async fn find_duplicates_via_mcp() {
    let td = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(td.path().join("Documents")).unwrap();
    std::fs::create_dir_all(td.path().join("Downloads")).unwrap();
    std::fs::write(td.path().join("Documents/r.pdf"), b"same bytes payload").unwrap();
    std::fs::write(td.path().join("Downloads/r.pdf"), b"same bytes payload").unwrap();

    let pool = std::sync::Arc::new(filereview_core::db::open_in_memory().unwrap());
    filereview_core::scan::scan(&pool, td.path(), &filereview_core::scan::ScanOptions { gc: true, thread_count: None }).unwrap();

    // Build the server with in-memory transport (rmcp provides an in-memory duplex).
    let (client_io, server_io) = tokio::io::duplex(64 * 1024);
    let server = filereview_mcp::FileReviewServer::for_test(pool);
    let _handle = tokio::spawn(async move { server.serve(server_io).await.unwrap().waiting().await });
    let client = rmcp::service::serve_client((), client_io).await.unwrap();

    let result = client.call_tool(CallToolRequestParam {
        name: "find_duplicates".into(),
        arguments: Some(serde_json::json!({ "min_size_bytes": 0 }).as_object().unwrap().clone()),
    }).await.unwrap();
    let text = result.content.first().and_then(|c| c.as_text()).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text.text).unwrap();
    assert_eq!(v.as_array().unwrap().len(), 1);
}
```

Export `FileReviewServer::for_test(pool)` from `filereview-mcp` behind `#[cfg(any(test, feature = "test-helpers"))]`.

- [ ] **Step 3: Run**

Run: `cargo test -p filereview-web --test end_to_end -p filereview-mcp --test end_to_end`
Expected: both tests pass.

- [ ] **Step 4: Commit**

```bash
git add crates/filereview-web crates/filereview-mcp
git commit -m "test: web and mcp end-to-end find_duplicates via live handlers"
```

## Task 13.2: End-to-end acceptance walkthrough

Manual verification against spec §"Acceptance Criteria". This is a read-the-list-and-check task.

- [ ] **Step 1: Build release binaries**

```bash
cargo build --workspace --release
```

Expected: `target/release/filereview-cli`, `target/release/filereview-mcp`, `target/release/filereview-web` all exist.

- [ ] **Step 2: Install MCP in Claude Code**

```bash
claude mcp add filereview-mcp -- $(pwd)/target/release/filereview-mcp
```

In Claude Code: list tools, confirm all MCP tools appear.

- [ ] **Step 3: Start web UI**

```bash
./target/release/filereview-web &
open http://127.0.0.1:4280
```

Confirm dashboard loads, add `~/Documents` as a scan root, trigger scan, verify files appear in Browse.

- [ ] **Step 4: Verify duplicates path**

Create two identical files (one in `~/Documents`, one in `~/Downloads`) plus one unique. Scan. Open Duplicates page; confirm one group, keeper is the `~/Documents` copy.

Query `sha256` for the unique file in Browse — should be empty (unhashed because its size was unique).

- [ ] **Step 5: Verify describe extractors**

Call `describe_file` (via CLI, MCP, and web) on a JPG, MP3, and PDF. Confirm each returns the expected shape.

- [ ] **Step 6: Verify quarantine round trip**

Quarantine the duplicate from `~/Downloads`. Confirm file gone from disk and listed in Quarantine page. Restore batch; confirm file back.

- [ ] **Step 7: Verify delete to Trash**

Quarantine again, then delete via the two-step flow. Confirm the file appears in macOS Trash (`~/.Trash`).

- [ ] **Step 8: Verify safety rejections**

- `./target/release/filereview-cli roots add /System` → errors with "safety violation".
- In Browse search, enter `; DROP TABLE files` as a filter → server returns 500 with validator error; database intact.

- [ ] **Step 9: Verify network drive path** (requires an SMB mount)

Mount an SMB share from a Windows host under `/Volumes/<share>`. Add a scan root under it. Scan completes. `find_duplicates` returns groups. `quarantine_files` creates `/Volumes/<share>/.filereview_quarantine/<batch_id>/`. `prepare_delete` response includes the `warning` line. For an Office doc authored on the Windows host, `describe_file(peek)` returns an `author` field from `core.xml` even though `owner_name` reflects only the Mac mount uid (this is the spec's "who created it" expectation for network roots).

- [ ] **Step 10: Verify Ollama provider end to end** (prereq: `ollama serve` running, `llama3.2:3b` pulled)

```bash
./target/release/filereview-cli config show
echo "This is a quarterly budget summary for the marketing team covering Q3 2024." > /tmp/fr_budget.txt
./target/release/filereview-cli scan /tmp
./target/release/filereview-cli generate-description /tmp/fr_budget.txt
```

Expected: JSON with `provider: "ollama"`, `description` mentions "budget", "marketing", or "Q3". Verify with Little Snitch or `lsof -i -P | grep filereview` that no outbound traffic goes beyond `127.0.0.1:11434`.

Switch provider:

```bash
./target/release/filereview-cli config set-provider claude_snippet
```

Confirm `generate-description` now returns the "use describe_file(ai)" error, and `describe-file /tmp/fr_budget.txt --ai` returns a snippet payload (the Claude-driven path still works).

Switch back:

```bash
./target/release/filereview-cli config set-provider ollama
```

- [ ] **Step 11: Commit acceptance notes to the plan**

If any step reveals issues, create a follow-up task in a new plan. Otherwise:

```bash
git commit --allow-empty -m "chore: v1 acceptance walkthrough passed"
```
