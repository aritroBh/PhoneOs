//! Bounded memory: after it is made, the engine asks for none.

#![allow(clippy::unwrap_used)]

mod support;

use std::alloc::System;

use jarvis_wake::Spotter;
use stats_alloc::{Region, StatsAlloc, INSTRUMENTED_SYSTEM};
use support::{samples, SAID};

#[global_allocator]
static ALLOCATOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

/// One test in this file, so no other thread allocates meanwhile.
#[test]
fn nothing_is_allocated_while_it_listens_and_it_stays_small() {
    let sound = samples(SAID);
    let making = Region::new(ALLOCATOR);
    let mut spotter = Spotter::hey_jarvis().unwrap();
    let made = making.change();
    // The weights as 32-bit numbers (6.3 MB) and about 0.3 MB of state.
    let kept = made.bytes_allocated - made.bytes_deallocated;
    assert!(kept < 7_000_000, "{kept} bytes");

    let listening = Region::new(ALLOCATOR);
    let mut heard = 0;
    for piece in sound.chunks(1_024) {
        spotter.feed(piece, |_| heard += 1);
    }
    spotter.reset();
    spotter.set_threshold(0.3);
    for piece in sound.chunks(333) {
        spotter.feed(piece, |_| heard += 1);
    }
    let used = listening.change();
    assert!(heard >= 6);
    assert_eq!((used.allocations, used.reallocations), (0, 0), "{used:?}");
}
