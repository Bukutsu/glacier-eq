// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Crash-safe file replacement shared by settings, drafts, caches, exports
//! and update staging.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);

/// Writes to a unique sibling temp file, syncs it, then renames it into
/// place. Dropping without commit removes the temp file.
pub struct AtomicFile {
    destination: PathBuf,
    temporary: PathBuf,
    file: Option<File>,
    committed: bool,
}

impl AtomicFile {
    pub fn create(destination: &Path, prefix: &str) -> Result<Self, String> {
        let parent = destination.parent().ok_or_else(|| {
            format!(
                "Destination has no parent directory: {}",
                destination.display()
            )
        })?;
        fs::create_dir_all(parent)
            .map_err(|error| format!("Failed to create {}: {error}", parent.display()))?;
        for _ in 0..32 {
            let nonce = crate::clock::SystemTime::now()
                .duration_since(crate::clock::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
            let temporary = parent.join(format!("{prefix}{nonce}-{}-{id}.tmp", std::process::id()));
            match OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(&temporary)
            {
                Ok(file) => {
                    return Ok(Self {
                        destination: destination.to_path_buf(),
                        temporary,
                        file: Some(file),
                        committed: false,
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(format!(
                        "Failed to write temporary file {}: {error}",
                        temporary.display()
                    ));
                }
            }
        }
        Err("Failed to allocate a unique temporary file".to_string())
    }

    pub fn file_mut(&mut self) -> &mut File {
        self.file
            .as_mut()
            .expect("AtomicFile file handle is present until commit")
    }

    pub fn write_all(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.file_mut()
            .write_all(bytes)
            .map_err(|error| format!("Failed to write temporary file: {error}"))
    }

    pub fn rewind(&mut self) -> Result<(), String> {
        use std::io::{Seek, SeekFrom};
        self.file_mut()
            .flush()
            .map_err(|error| format!("Failed to flush temporary file: {error}"))?;
        self.file_mut()
            .seek(SeekFrom::Start(0))
            .map_err(|error| format!("Failed to rewind temporary file: {error}"))?;
        Ok(())
    }

    pub fn commit(mut self, executable: bool) -> Result<(), String> {
        if let Some(file) = self.file.take() {
            file.sync_all()
                .map_err(|error| format!("Failed to sync temporary file: {error}"))?;
            drop(file);
        }
        #[cfg(unix)]
        if executable {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.temporary, fs::Permissions::from_mode(0o755))
                .map_err(|error| format!("Could not mark update executable: {error}"))?;
        }
        #[cfg(not(unix))]
        let _ = executable;
        fs::rename(&self.temporary, &self.destination).map_err(|error| {
            format!("Failed to replace {}: {error}", self.destination.display())
        })?;
        self.committed = true;
        #[cfg(unix)]
        if let Some(parent) = self.destination.parent()
            && let Ok(directory) = File::open(parent)
        {
            let _ = directory.sync_all();
        }
        Ok(())
    }
}

impl Drop for AtomicFile {
    fn drop(&mut self) {
        if !self.committed {
            if let Some(file) = self.file.take() {
                drop(file);
            }
            let _ = fs::remove_file(&self.temporary);
        }
    }
}

pub fn atomic_write(path: &Path, contents: &[u8]) -> Result<(), String> {
    #[cfg(target_family = "wasm")]
    return crate::platform_fs::write(path, contents)
        .map_err(|error| format!("Failed to write {}: {error}", path.display()));
    #[cfg(not(target_family = "wasm"))]
    {
        let mut file = AtomicFile::create(path, ".glacier-eq-atomic-")?;
        file.write_all(contents)?;
        file.commit(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_cleans_temp_on_error_and_replaces_file() {
        let directory = std::env::temp_dir().join(format!(
            "glacier-eq-fsutil-test-{}-{}",
            std::process::id(),
            crate::clock::SystemTime::now()
                .duration_since(crate::clock::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        let destination = directory.join("file.txt");
        atomic_write(&destination, b"one").unwrap();
        atomic_write(&destination, b"two").unwrap();
        assert_eq!(fs::read(&destination).unwrap(), b"two");
        let before: Vec<_> = fs::read_dir(&directory).unwrap().collect();
        assert_eq!(before.len(), 1);
        let failing_destination = directory.join("dir-target");
        fs::create_dir(&failing_destination).unwrap();
        let mut staged = AtomicFile::create(&failing_destination, ".test-").unwrap();
        staged.write_all(b"data").unwrap();
        assert!(staged.commit(false).is_err());
        let names: Vec<_> = fs::read_dir(&directory)
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(!names.iter().any(|name| name.starts_with(".test-")));
        let _ = fs::remove_dir_all(&directory);
    }
}
