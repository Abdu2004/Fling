//! Android startup glue: logcat logging and a panic hook.
//!
//! A panic inside the release `.so` aborts the whole app, and by default the
//! message only reaches a stdout redirect that some OEM builds drop. Installing
//! a panic hook that writes to the Android log makes the next crash readable:
//!
//! ```text
//! adb logcat -s Fling:V
//! ```

#![cfg(target_os = "android")]

use std::panic;

/// Tag used for every line Fling writes to logcat.
pub const LOG_TAG: &str = "Fling";

/// Install the logcat logger and a panic hook. Safe to call more than once.
pub fn install() {
    let mut config = android_logger::Config::default()
        .with_tag(LOG_TAG)
        .with_max_level(log::LevelFilter::Debug);
    // Debug builds prefix the level and target; release lines stay short.
    if cfg!(debug_assertions) {
        config = config.format(|buf, record| {
            use std::fmt::Write as _;
            writeln!(
                buf,
                "[{}] {}: {}",
                record.level(),
                record.target(),
                record.args()
            )
        });
    }
    android_logger::init_once(config);

    let default_hook = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_else(|| "unknown location".to_string());
        let message = payload(info.payload());
        // Two lines so the message survives logcat's per-line truncation.
        log::error!("PANIC at {location}");
        log::error!("PANIC {message}");
        if let Some(thread) = std::thread::current().name() {
            log::error!("PANIC thread {thread}");
        }
        default_hook(info);
    }));

    log::info!("Fling {} starting on Android", env!("CARGO_PKG_VERSION"));
}

fn payload(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "<non-string panic payload>".to_string()
    }
}
