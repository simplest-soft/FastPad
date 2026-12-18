//! The panic hook: crash.log in the data folder.

use crate::app::logic;
use crate::platform;
use std::path::PathBuf;

/// Writes `crash.log` and keeps the default panic output.
pub fn install_panic_hook(dir: PathBuf) {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let t = platform::local_time();
        let bt = std::backtrace::Backtrace::force_capture();
        let msg =
            format!("[{}] Lightpad {} panicked: {info}\nthread: {}\n{bt}\n\n", logic::datetime_text(t), env!("CARGO_PKG_VERSION"), std::thread::current().name().unwrap_or("?"));
        let _ = std::fs::create_dir_all(&dir);
        let log = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("crash.log"));
        let _ = log.and_then(|mut f| std::io::Write::write_all(&mut f, msg.as_bytes()));
        prev(info);
    }));
}
