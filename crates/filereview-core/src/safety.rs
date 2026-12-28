use crate::error::{FrError, FrResult};
use std::path::{Path, PathBuf};

pub struct ExcludeSet {
    pub prefixes: Vec<PathBuf>,
    pub segments: Vec<String>,
    pub segment_suffixes: Vec<String>,
    pub skip_files: Vec<String>,
}

pub fn default_excludes(home: &Path) -> ExcludeSet {
    let prefixes_system: &[&str] = &[
        "/System", "/Library", "/Applications", "/private",
        "/usr", "/bin", "/sbin", "/opt", "/cores", "/dev", "/tmp",
        // Specific /var subdirs that are system-owned (not /var/folders which
        // is the macOS per-user temp directory).
        "/var/db", "/var/root", "/var/run", "/var/vm",
        "/var/log", "/var/spool",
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
