//! Linux: the process's allocator. As on Windows (`windows_main.rs`): the native renderer's
//! threads take their small blocks from slabs inside a `recslab::Scope`, everything else from
//! `heap` (mimalloc; `DS_ALLOC=system` the C library's).
//!
//! mimalloc hints its memory into 2-6 TiB, inside the guest range, which is reserved in one piece
//! later in the start (and that allocates): the first allocation holds the range with a plain
//! mapping, and `os::VirtualAlloc` puts the reservation in its place at once (`take_hold`).

use std::alloc::{GlobalAlloc, Layout};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::{heap::HostAlloc, recslab};

struct LinuxAlloc;

#[global_allocator]
static ALLOCATOR: LinuxAlloc = LinuxAlloc;

/// A slab's block for `l` when this thread is in a scope; null: take it from the heap.
#[inline]
fn slab(l: Layout) -> *mut u8 {
    if !recslab::here() || !recslab::fits(l.size(), l.align()) {
        return std::ptr::null_mut();
    }
    recslab::alloc(l.size(), l.align())
}

unsafe impl GlobalAlloc for LinuxAlloc {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = slab(l);
        if !p.is_null() {
            return p;
        }
        unsafe { HostAlloc.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        let p = slab(l);
        if !p.is_null() {
            unsafe { std::ptr::write_bytes(p, 0, l.size()) };
            return p;
        }
        unsafe { HostAlloc.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if recslab::owns(p) {
            recslab::free(p);
            return;
        }
        unsafe { HostAlloc.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new_size: usize) -> *mut u8 {
        if recslab::owns(p) {
            let q = unsafe { self.alloc(Layout::from_size_align_unchecked(new_size, l.align())) };
            if !q.is_null() {
                unsafe { std::ptr::copy_nonoverlapping(p, q, l.size().min(new_size)) };
                recslab::free(p);
            }
            return q;
        }
        unsafe { HostAlloc.realloc(p, l, new_size) }
    }
}

const BASE: usize = crate::mem::GUEST_BASE as usize;
const END: usize = crate::mem::GUEST_END as usize;
static HELD: AtomicBool = AtomicBool::new(false);

/// Holds the guest range until it is reserved. Allocates nothing.
pub fn hold_guest_range() -> bool {
    let flags = libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE | libc::MAP_FIXED_NOREPLACE;
    let p = unsafe { libc::mmap(BASE as _, END - BASE, libc::PROT_NONE, flags, -1, 0) };
    if p == libc::MAP_FAILED {
        return false;
    }
    if p as usize != BASE {
        unsafe { libc::munmap(p, END - BASE) };
        return false;
    }
    HELD.store(true, Ordering::Release);
    true
}

/// Whether a mapping of `a..e` takes the hold's place (once): it may replace what is there.
pub fn take_hold(a: usize, e: usize) -> bool {
    a == BASE && e == END && HELD.swap(false, Ordering::AcqRel)
}

/// `DS_ALLOC=system`, read without allocating.
pub fn env_is_system() -> bool {
    let v = unsafe { libc::getenv(c"DS_ALLOC".as_ptr()) };
    !v.is_null() && unsafe { std::ffi::CStr::from_ptr(v) } == c"system"
}
