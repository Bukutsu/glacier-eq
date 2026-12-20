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
