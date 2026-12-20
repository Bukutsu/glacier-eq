//! File access for persisted app data. Desktop uses the filesystem; the wasm
//! build keeps the same paths as keys in browser localStorage.

use std::io;
use std::path::Path;

#[cfg(target_family = "wasm")]
fn key(path: &Path) -> String {
    format!(
        "glacier-gpui-file:{}",
        path.file_name().unwrap_or_default().to_string_lossy()
    )
}

#[cfg(target_family = "wasm")]
pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    match crate::web_storage::read(&key(path)) {
        Ok(Some(value)) => Ok(value.into_bytes()),
        Ok(None) => Err(io::Error::new(io::ErrorKind::NotFound, "not found")),
        Err(error) => Err(io::Error::other(error)),
    }
}

#[cfg(target_family = "wasm")]
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    crate::web_storage::write(&key(path), &String::from_utf8_lossy(bytes))
        .map_err(io::Error::other)
}

#[cfg(target_family = "wasm")]
pub fn remove(path: &Path) -> io::Result<()> {
    crate::web_storage::remove(&key(path)).map_err(io::Error::other)
}

#[cfg(target_family = "wasm")]
pub fn exists(path: &Path) -> bool {
    matches!(crate::web_storage::read(&key(path)), Ok(Some(_)))
}

#[cfg(not(target_family = "wasm"))]
pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    std::fs::read(path)
}

/// Read at most `max` bytes; larger files fail with InvalidData instead of
/// being allocated whole. Shared by desktop and web callers.
pub fn read_bounded(path: &Path, max: usize) -> io::Result<Vec<u8>> {
    #[cfg(target_family = "wasm")]
    {
        let bytes = read(path)?;
        if bytes.len() > max {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "file too large"));
        }
        Ok(bytes)
    }
    #[cfg(not(target_family = "wasm"))]
    {
        use std::io::Read as _;
        let file = std::fs::File::open(path)?;
        let mut bytes = Vec::new();
        file.take(max as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > max {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "file too large"));
        }
        Ok(bytes)
    }
}

#[cfg(not(target_family = "wasm"))]
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    std::fs::write(path, bytes)
}

#[cfg(not(target_family = "wasm"))]
pub fn remove(path: &Path) -> io::Result<()> {
    std::fs::remove_file(path)
}

#[cfg(not(target_family = "wasm"))]
pub fn exists(path: &Path) -> bool {
    path.is_file()
}
