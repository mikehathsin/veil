use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

struct LogSink {
    file: Option<BufWriter<File>>,
    console: bool,
    start: Instant,
}

static LOGGER: OnceLock<Mutex<LogSink>> = OnceLock::new();

pub fn default_log_path() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local).join("veil").join("veil.log")
    } else {
        std::env::temp_dir().join("veil.log")
    }
}

pub fn init(console: bool) {
    let path = default_log_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let file = File::create(&path).ok().map(BufWriter::new);
    let _ = LOGGER.set(Mutex::new(LogSink {
        file,
        console: console || cfg!(debug_assertions),
        start: Instant::now(),
    }));
}

pub fn write_line(level: &str, msg: &str) {
    let Some(lock) = LOGGER.get() else {
        return;
    };
    if let Ok(mut sink) = lock.lock() {
        let elapsed = sink.start.elapsed();
        let line = format!("[{:>8.3}s] [{level}] {msg}\n", elapsed.as_secs_f64());
        if sink.console {
            let _ = std::io::stderr().write_all(line.as_bytes());
        }
        if let Some(ref mut f) = sink.file {
            let _ = f.write_all(line.as_bytes());
            let _ = f.flush();
        }
    }
}

#[macro_export]
macro_rules! log_info {
    ($($arg:tt)*) => {
        $crate::log::write_line("INFO", &format!($($arg)*))
    };
}

#[macro_export]
macro_rules! log_warn {
    ($($arg:tt)*) => {
        $crate::log::write_line("WARN", &format!($($arg)*))
    };
}

#[macro_export]
macro_rules! log_error {
    ($($arg:tt)*) => {
        $crate::log::write_line("ERROR", &format!($($arg)*))
    };
}
