//! @brief Unified single-line logger following ProdFlow log-req.md format.
//! Format: `{YYYY-MM-DD HH:MM:SS.mmm} | [{module}] {LEVEL} {line} {message}`

use chrono::Local;

/// @brief Write a formatted log line to stderr without trailing punctuation or secrets.
/// @param module Logical module tag such as `"config"` or `"llm"`.
/// @param level Severity string (`INFO`, `WARN`, `ERROR`, `DEBUG`).
/// @param line Source line number provided by `line!()`.
/// @param message English lowercase message body without trailing period.
pub fn write_log(module: &str, level: &str, line: u32, message: &str) {
    let ts = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
    eprintln!("{ts} | [{module}] {level} {line} {message}");
}

#[macro_export]
macro_rules! log_info {
    ($module:expr, $($arg:tt)*) => {{
        $crate::logging::write_log($module, "INFO", line!(), &format!($($arg)*));
    }};
}

#[macro_export]
macro_rules! log_warn {
    ($module:expr, $($arg:tt)*) => {{
        $crate::logging::write_log($module, "WARN", line!(), &format!($($arg)*));
    }};
}

#[macro_export]
macro_rules! log_error {
    ($module:expr, $($arg:tt)*) => {{
        $crate::logging::write_log($module, "ERROR", line!(), &format!($($arg)*));
    }};
}
