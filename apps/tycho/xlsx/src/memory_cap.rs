//! A test process that holds more than [`MOST`] ends itself. A mutant can
//! make a loop endless while it fills a list, and `cargo mutants` limits its
//! time alone: some of them filled the machine's memory in seconds
//! (`apps/tycho/perf/CLAUDE.md`, "Mutation testing, by hand"). Its exit is a
//! failed test, so the mutant is caught.
//!
//! Built for tests alone, and in both of Tycho's crates (`crate/src/lib.rs`
//! names this file by its path).

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Over twice what the crates' whole suites hold at once (some 480 MB).
const MOST: usize = 1 << 30;

struct Capped;

#[global_allocator]
static ALLOCATOR: Capped = Capped;
static HELD: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" {
    /// Ends the process with nothing run on the way: no crash for the system
    /// to report, and nothing allocated.
    safe fn _exit(code: i32) -> !;
    /// `std`'s own way to say a line allocates, which would end here again.
    fn write(to: i32, bytes: *const std::ffi::c_void, count: usize) -> isize;
}

fn hold(bytes: usize) {
    if HELD.fetch_add(bytes, Relaxed).saturating_add(bytes) > MOST {
        const SAID: &[u8] = b"\nthe tests held over 1 GiB, and were ended\n";
        // SAFETY: the bytes are `SAID`'s, all of them; 2 is standard error.
        unsafe { write(2, SAID.as_ptr().cast(), SAID.len()) };
        _exit(101);
    }
}

// SAFETY: every call is `System`'s own, its bytes counted beside it.
unsafe impl GlobalAlloc for Capped {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        hold(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        hold(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        hold(size);
        HELD.fetch_sub(layout.size(), Relaxed);
        unsafe { System.realloc(at, layout, size) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        HELD.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(at, layout) }
    }
}
