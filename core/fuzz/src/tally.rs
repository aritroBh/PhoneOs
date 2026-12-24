//! What the checks came across, counted by name: a property that holds says nothing when
//! the case it is about never came up. `soak` prints the counts.

use std::collections::BTreeMap;
use std::sync::Mutex;

static COUNTS: Mutex<BTreeMap<&str, u64>> = Mutex::new(BTreeMap::new());

/// Counts one case of `name`.
pub fn count(name: &'static str) {
    if let Ok(mut c) = COUNTS.lock() {
        *c.entry(name).or_default() += 1;
    }
}

/// Every count so far, and starts again from nothing.
pub fn take() -> BTreeMap<&'static str, u64> {
    COUNTS
        .lock()
        .map(|mut c| std::mem::take(&mut *c))
        .unwrap_or_default()
}
