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

    // Check if this is exactly /Volumes or /Volumes/ (normalized removes trailing slash)
    if s == "/Volumes" {
        return Err(FrError::Path(format!("empty volume name: {}", s)));
    }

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
fn statfs_flag(p: &Path, flag: i32) -> Option<bool> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let c = CString::new(p.as_os_str().as_bytes()).ok()?;
    unsafe {
        let mut buf: libc::statfs = std::mem::zeroed();
        if libc::statfs(c.as_ptr(), &mut buf) != 0 {
            return None;
        }
        Some((buf.f_flags & flag as u32) != 0)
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
