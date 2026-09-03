pub mod devices;
pub mod driver_detect;
pub mod input;
pub mod output;
pub mod virtual_output;
pub mod wasapi_loopback;

use std::sync::atomic::AtomicU64;
pub static LAST_PLAYED: AtomicU64 = AtomicU64::new(0);
