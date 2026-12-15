//! Lease operation directories by resolved path, never by reusable course id.
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct Use {
    count: usize,
    remove: bool,
}
#[derive(Clone, Default)]
pub struct Artifacts(Arc<Mutex<HashMap<PathBuf, Use>>>);
pub struct Lease {
    artifacts: Artifacts,
    path: PathBuf,
}

fn remove(path: &Path, active: &mut HashMap<PathBuf, Use>) -> io::Result<()> {
    if let Some(entry) = active.get_mut(path) {
        entry.remove = true;
        return Ok(());
    }
    if !active.keys().any(|p| p.starts_with(path)) {
        return fs::remove_dir_all(path);
    }
    for e in fs::read_dir(path)? {
        let e = e?;
        if e.file_type()?.is_dir() {
            remove(&e.path(), active)?
        } else {
            fs::remove_file(e.path())?
        }
    }
    Ok(())
}

impl Artifacts {
    pub fn prepare(&self, root: &Path, parts: &[&str]) -> io::Result<Operation> {
        let mut active = self.0.lock().unwrap();
        let mut parent = dunce::canonicalize(root)?;
        for part in parts {
            if !crate::library::safe_id(part) || matches!(*part, "." | "..") {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            parent.push(part);
            if parent.is_symlink() {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            fs::create_dir_all(&parent)?;
            if dunce::canonicalize(&parent)? != parent {
                return Err(io::ErrorKind::InvalidInput.into());
            }
        }
        let path = parent.join(crate::id());
        fs::create_dir(&path)?;
        active.entry(path.clone()).or_default().count += 1;
        Ok(Operation {
            lease: Lease {
                artifacts: self.clone(),
                path,
            },
            keep: false,
        })
    }
    pub fn lease(&self, path: &Path) -> io::Result<Lease> {
        let mut active = self.0.lock().unwrap();
        let path = dunce::canonicalize(path)?;
        active.entry(path.clone()).or_default().count += 1;
        Ok(Lease {
            artifacts: self.clone(),
            path,
        })
    }
    pub(crate) fn remove_tree(&self, path: &Path) -> io::Result<()> {
        let mut active = self.0.lock().unwrap();
        if path.is_dir() && !path.is_symlink() {
            remove(&dunce::canonicalize(path)?, &mut active)?
        }
        Ok(())
    }
    pub fn cleanup_audio(&self, root: &Path) -> u64 {
        let active = self.0.lock().unwrap();
        let mut bytes = 0;
        for path in navigator_shared::cache_files(root) {
            let Ok(real) = dunce::canonicalize(&path) else {
                continue;
            };
            if active.keys().any(|dir| real.starts_with(dir)) {
                continue;
            }
            if let Ok(meta) = path.metadata() {
                if fs::remove_file(path).is_ok() {
                    bytes += meta.len();
                }
            }
        }
        if active.is_empty() && !root.is_symlink() {
            navigator_shared::prune_empty_dirs(root);
        }
        bytes
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        let mut active = self.artifacts.0.lock().unwrap();
        let entry = active.get_mut(&self.path).unwrap();
        entry.count -= 1;
        if entry.count == 0 {
            let pending = active.remove(&self.path).unwrap().remove;
            if pending {
                // A parent lease can finish before a nested one.
                if !self.path.is_symlink() {
                    let _ = remove(&self.path, &mut active);
                }
            }
        }
    }
}

pub struct Operation {
    lease: Lease,
    keep: bool,
}
impl Operation {
    pub fn path(&self) -> &Path {
        &self.lease.path
    }
    pub fn commit(mut self) {
        self.keep = true
    }
}
impl Drop for Operation {
    fn drop(&mut self) {
        if !self.keep {
            let _ = self.lease.artifacts.remove_tree(&self.lease.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cleanup_observes_nested_leases_and_new_operations() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let old = root.join("old");
        let new = root.join("new");
        fs::create_dir(&old).unwrap();
        let a = Artifacts::default();
        let lease = a.lease(&old).unwrap();
        let inner = a.lease(&old).unwrap();
        fs::write(old.join("next.wav"), b"keep").unwrap();
        fs::write(root.join("other.aac"), b"old").unwrap();
        assert_eq!(a.cleanup_audio(root), 3);
        a.remove_tree(root).unwrap();
        fs::create_dir(&new).unwrap();
        fs::write(new.join("next.wav"), b"new").unwrap();
        drop(lease);
        assert!(old.join("next.wav").is_file());
        drop(inner);
        assert!(!old.exists());
        assert!(new.join("next.wav").is_file());
    }
}

