// Copyright (c) 2026 Bukutsu
// SPDX-License-Identifier: GPL-3.0-only

//! Returning memory to the OS while the app is idle.

/// Drop free heap pages and page out read-only file mappings (executable,
/// GPU driver libraries). They stay in the page cache and fault back in on
/// use; measured on a debug build this takes idle RSS from 185 to 85 MB.
/// Does nothing outside Linux with glibc.
pub fn release_idle_pages() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // SAFETY: malloc_trim has no preconditions.
        unsafe {
            libc::malloc_trim(0);
        }
        let Ok(maps) = std::fs::read_to_string("/proc/self/maps") else {
            return;
        };
        for (start, end) in maps.lines().filter_map(read_only_file_mapping) {
            // SAFETY: MADV_PAGEOUT never changes memory contents, and a range
            // unmapped since the read above only makes the call fail.
            unsafe {
                libc::madvise(
                    start as *mut std::ffi::c_void,
                    end - start,
                    libc::MADV_PAGEOUT,
                );
            }
        }
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn read_only_file_mapping(line: &str) -> Option<(usize, usize)> {
    let mut columns = line.split_whitespace();
    let range = columns.next()?;
    let writable = columns.next()?.contains('w');
    // offset, device, inode, then the pathname only file mappings have.
    columns.nth(3)?;
    let (start, end) = range.split_once('-')?;
    let start = usize::from_str_radix(start, 16).ok()?;
    let end = usize::from_str_radix(end, 16).ok()?;
    (!writable && end > start).then_some((start, end))
}

#[cfg(all(test, target_os = "linux", target_env = "gnu"))]
mod tests {
    use super::read_only_file_mapping;

    #[test]
    fn only_read_only_file_mappings_are_paged_out() {
        assert_eq!(
            read_only_file_mapping("1000-3000 r-xp 00000000 08:01 42   /usr/lib/libc.so"),
            Some((0x1000, 0x3000))
        );
        for skipped in [
            "1000-3000 rw-p 00000000 08:01 42   /usr/lib/libc.so",
            "1000-3000 r--p 00000000 00:00 0",
            "nonsense",
        ] {
            assert_eq!(read_only_file_mapping(skipped), None, "{skipped}");
        }
    }
}
