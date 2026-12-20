//! File access for persisted app data. Desktop uses the filesystem; the wasm
//! build keeps the same paths as keys in browser localStorage. Callers use
//! this API on both targets instead of branching on the platform.

use std::io;
use std::path::Path;

#[cfg(target_family = "wasm")]
fn key(path: &Path) -> String {
    format!(
        "glacier-gpui-file:{}",
        path.file_name().unwrap_or_default().to_string_lossy()
    )
}

/// Read at most max bytes; larger files fail with InvalidData instead of
/// being allocated whole. Shared by desktop and web callers.
pub fn read_bounded(path: &Path, max: usize) -> io::Result<Vec<u8>> {
    #[cfg(target_family = "wasm")]
    {
        let value = crate::web_storage::read(&key(path)).map_err(io::Error::other)?;
        let bytes = match value {
            Some(value) => value.into_bytes(),
            None => {
                return Err(io::Error::new(io::ErrorKind::NotFound, "not found"));
            }
        };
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

pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    #[cfg(target_family = "wasm")]
    {
        crate::web_storage::write(&key(path), &String::from_utf8_lossy(bytes))
            .map_err(io::Error::other)
    }
    #[cfg(not(target_family = "wasm"))]
    {
        crate::fsutil::atomic_write(path, bytes).map_err(io::Error::other)
    }
}

pub fn remove(path: &Path) -> io::Result<()> {
    #[cfg(target_family = "wasm")]
    {
        crate::web_storage::remove(&key(path)).map_err(io::Error::other)
    }
    #[cfg(not(target_family = "wasm"))]
    {
        std::fs::remove_file(path)
    }
}

pub fn exists(path: &Path) -> bool {
    #[cfg(target_family = "wasm")]
    {
        matches!(crate::web_storage::read(&key(path)), Ok(Some(_)))
    }
    #[cfg(not(target_family = "wasm"))]
    {
        path.is_file()
    }
}
