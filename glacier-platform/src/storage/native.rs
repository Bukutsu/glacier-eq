// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Native storage: crash-safe filesystem writes.

use std::io;
use std::path::Path;

use super::AtomicFile;

pub fn atomic_write(path: &Path, contents: &[u8]) -> Result<(), String> {
    let mut file = AtomicFile::create(path, ".glacier-eq-atomic-")?;
    file.write_all(contents)?;
    file.commit(false)
}

/// Read at most max bytes; larger files fail with InvalidData instead of
/// being allocated whole.
pub fn read_bounded(path: &Path, max: usize) -> io::Result<Vec<u8>> {
    use std::io::Read as _;
    let file = std::fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(max as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > max {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "file too large"));
    }
    Ok(bytes)
}

pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    atomic_write(path, bytes).map_err(io::Error::other)
}

pub fn remove(path: &Path) -> io::Result<()> {
    std::fs::remove_file(path)
}

pub fn exists(path: &Path) -> bool {
    path.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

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
