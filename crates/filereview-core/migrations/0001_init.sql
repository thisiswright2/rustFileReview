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
