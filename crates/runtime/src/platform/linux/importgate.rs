//! Guest memory kept still while the driver takes it: Linux's form of `native_rt::importgate`.
//!
//! Windows probes each page of an import by reading its first byte and writing it back, so a
//! store made in between is undone, and the title's threads are suspended for each import there.
//! Linux pins the pages (a dma-buf of the guest's shared memory, or the driver's host pointer)
//! without writing them, so nothing needs to be held still: the import is made at once and the
//! guards cost nothing.

/// A file read into guest memory (`mem::kernel_io`): nothing to wait for on Linux.
pub struct IoGuard;

pub fn io(_base: u64, _len: u64) -> IoGuard {
    IoGuard
}

/// Held around a store of ours into guest memory: nothing to hold on Linux.
pub struct StoreGuard;

pub fn store() -> StoreGuard {
    StoreGuard
}

/// Runs `make`, an import of guest [lo, hi): at once on Linux.
pub fn import<T>(_lo: u64, _hi: u64, _touch: bool, make: impl FnOnce() -> T) -> Option<T> {
    Some(make())
}

pub fn status() -> String {
    "not needed on Linux (its imports pin pages without writing them)".to_string()
}
