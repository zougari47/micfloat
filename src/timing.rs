//! Startup timings on stderr, enabled with `MICFLOAT_TIMING=1`.

use std::sync::OnceLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

static START: OnceLock<Option<Instant>> = OnceLock::new();

/// Call first thing in `main`.
pub fn start() {
    let enabled = std::env::var_os("MICFLOAT_TIMING").is_some_and(|value| value != "0");
    let _ = START.set(enabled.then(Instant::now));
    mark("main");
}

/// Prints the time since `main`, plus the wall clock so that a launcher which
/// noted the time before `exec` can include process creation and linking.
pub fn mark(what: &str) {
    if let Some(Some(start)) = START.get() {
        let since_main = start.elapsed().as_secs_f64() * 1000.0;
        let epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |time| time.as_secs_f64() * 1000.0);
        eprintln!("[timing] {what}: {since_main:.1} ms (epoch {epoch:.1})");
    }
}
