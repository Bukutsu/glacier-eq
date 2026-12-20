//! One clock import for every target. std has no time on wasm32-unknown-unknown;
//! web-time implements it over the browser's clock, exactly as GPUI does.

#[cfg(not(target_family = "wasm"))]
pub use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
#[cfg(target_family = "wasm")]
pub use web_time::{Duration, Instant, SystemTime, UNIX_EPOCH};
