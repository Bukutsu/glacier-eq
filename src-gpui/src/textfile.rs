// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Bounded, non-blocking text-file reads for user imports. Runs in a
//! background task at every call site; never reads more than 1 MiB.

use std::fs;
use std::io::Read;
use std::path::Path;

pub const MAX_IMPORT_BYTES: u64 = 1_048_576;

pub fn read_import_file(path: &Path) -> Result<String, String> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options
        .open(path)
        .map_err(|error| format!("Failed to open file: {error}"))?;
    let metadata = file
        .metadata()
        .map_err(|error| format!("Failed to inspect file: {error}"))?;
    if !metadata.is_file() {
        return Err("Selected path is not a regular file".to_string());
    }
    if metadata.len() > MAX_IMPORT_BYTES {
        return Err(format!(
            "File exceeds maximum size ({} bytes)",
            MAX_IMPORT_BYTES
        ));
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_IMPORT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Failed to read file: {error}"))?;
    if bytes.len() as u64 > MAX_IMPORT_BYTES {
        return Err(format!(
            "File exceeds maximum size ({} bytes)",
            MAX_IMPORT_BYTES
        ));
    }
    String::from_utf8(bytes).map_err(|error| format!("File is not valid UTF-8: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn reads_bounded_regular_files_and_rejects_non_files() {
        let directory =
            std::env::temp_dir().join(format!("glacier-eq-textfile-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        let text = directory.join("curve.txt");
        let mut file = fs::File::create(&text).unwrap();
        file.write_all(b"20,0\n1000,1\n").unwrap();
        drop(file);
        assert_eq!(read_import_file(&text).unwrap(), "20,0\n1000,1\n");
        assert!(read_import_file(&directory).is_err());
        let large = directory.join("large.txt");
        let file = fs::File::create(&large).unwrap();
        file.set_len(MAX_IMPORT_BYTES + 1).unwrap();
        drop(file);
        assert!(read_import_file(&large).is_err());
        let invalid = directory.join("bad.txt");
        fs::write(&invalid, [0xff, 0xfe]).unwrap();
        assert!(read_import_file(&invalid).is_err());
        let _ = fs::remove_dir_all(&directory);
    }
}
