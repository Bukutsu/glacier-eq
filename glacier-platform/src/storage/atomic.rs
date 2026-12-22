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
            // The handle closes here: Windows cannot rename an open file.
            file.sync_all()
                .map_err(|error| format!("Failed to sync temporary file: {error}"))?;
        }
        #[cfg(unix)]
        if executable {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&self.temporary, fs::Permissions::from_mode(0o755))
                .map_err(|error| format!("Could not mark update executable: {error}"))?;
        }
        #[cfg(not(unix))]
        let _ = executable;
        replace_file(&self.temporary, &self.destination).map_err(|error| {
            format!("Failed to replace {}: {error}", self.destination.display())
        })?;
        self.committed = true;
        Ok(())
    }
}

pub(crate) fn replace_file(temporary: &Path, destination: &Path) -> std::io::Result<()> {
    // std::fs::rename replaces an existing destination on Windows
    // (MoveFileExW with MOVEFILE_REPLACE_EXISTING), so no pre-delete is
    // needed: deleting first would leave the destination missing if we crash
    // before the rename.
    std::fs::rename(temporary, destination)?;
    // Persist the rename: without a directory fsync, power loss can silently
    // revert the destination to its previous contents.
    #[cfg(unix)]
    if let Some(parent) = destination.parent()
        && let Ok(dir) = std::fs::File::open(parent)
    {
        let _ = dir.sync_all();
    }
    Ok(())
}

impl Drop for AtomicFile {
    fn drop(&mut self) {
        if !self.committed {
            // Close before removing: Windows cannot delete an open file.
            self.file = None;
            let _ = fs::remove_file(&self.temporary);
        }
    }
}
