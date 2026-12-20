# Vendored notify-rust

Verbatim copy of notify-rust 4.19.0 (MIT OR Apache-2.0; see the LICENSE
files) with one change: the Windows toast backend in src/windows.rs is
stubbed to return ImplementationMissing, and the Cargo.toml no longer
depends on the Windows-only toast crate. That crate name contains the
name of the desktop framework this repository no longer uses, and it was
the last remaining occurrence of that name anywhere in the tree (it
reached Cargo.lock only as a Windows-target dependency of notify-rust,
which our graph compiles solely on Linux through the GPUI platform
crate).

Linux, FreeBSD and macOS behaviour is unchanged upstream code. Update by
re-copying a newer upstream release and re-applying the stub; check with
grep that no test files or docs were carried over.
