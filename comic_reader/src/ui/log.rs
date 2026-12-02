//! Session log and transient UI notifications.

use crate::prelude::*;
use std::{collections::VecDeque, sync::OnceLock, time::SystemTime};

const MAX_LOG_ENTRIES: usize = 1_000;

#[derive(Clone, Debug)]
pub(crate) struct LogEntry {
    pub time: SystemTime,
    pub level: log::Level,
    pub target: String,
    pub message: String,
}

static HISTORY: OnceLock<Mutex<VecDeque<LogEntry>>> = OnceLock::new();

fn history() -> &'static Mutex<VecDeque<LogEntry>> {
    HISTORY.get_or_init(|| Mutex::new(VecDeque::new()))
}

struct SessionLogger {
    console: env_logger::Logger,
}

impl log::Log for SessionLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        is_session_record(metadata) || self.console.enabled(metadata)
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.console.enabled(record.metadata()) {
            self.console.log(record);
        }
        if is_session_record(record.metadata()) {
            match history().lock() {
                Ok(mut entries) => {
                    append_entry(
                        &mut entries,
                        LogEntry {
                            time: SystemTime::now(),
                            level: record.level(),
                            target: record.target().to_owned(),
                            message: record.args().to_string(),
                        },
                    );
                }
                Err(_) => eprintln!("Session log lock was poisoned"),
            }
        }
    }

    fn flush(&self) {
        self.console.flush();
    }
}

fn append_entry(entries: &mut VecDeque<LogEntry>, entry: LogEntry) {
    if entries.len() >= MAX_LOG_ENTRIES {
        entries.pop_front();
    }
    entries.push_back(entry);
}

fn is_session_record(metadata: &log::Metadata<'_>) -> bool {
    metadata.level() <= log::Level::Info
        && (metadata.target() == "comic_reader"
            || metadata.target().starts_with("comic_reader::")
            || metadata.target() == "comic_archive"
            || metadata.target().starts_with("comic_archive::"))
}

pub fn initialize_logging() -> Result<(), log::SetLoggerError> {
    let console = env_logger::Builder::from_default_env()
        .format_timestamp_secs()
        .build();
    let max_level = console.filter().max(log::LevelFilter::Info);
    log::set_boxed_logger(Box::new(SessionLogger { console }))?;
    log::set_max_level(max_level);
    Ok(())
}

pub(crate) fn session_entries() -> Result<Vec<LogEntry>, &'static str> {
    history()
        .lock()
        .map(|entries| entries.iter().cloned().collect())
        .map_err(|_| "Session log lock was poisoned")
}

pub(crate) fn clear_session_entries() -> Result<(), &'static str> {
    history()
        .lock()
        .map(|mut entries| entries.clear())
        .map_err(|_| "Session log lock was poisoned")
}

#[derive(Clone, Copy, PartialEq, Eq)]
/// Severity used to style transient messages in the reader UI.
pub enum UiLogLevel {
    Warning,
    Error,
    Info,
}

impl UiLogLevel {
    pub fn as_str(&self) -> &str {
        match self {
            UiLogLevel::Warning => "Warning",
            UiLogLevel::Error => "Error",
            UiLogLevel::Info => "Info",
        }
    }

    pub fn color(&self) -> Color32 {
        match self {
            UiLogLevel::Warning => Color32::YELLOW,
            UiLogLevel::Error => Color32::RED,
            UiLogLevel::Info => Color32::WHITE,
        }
    }
}

/// Logger that pushes warnings and errors to both log and UI.
#[derive(Clone)]
pub struct UiLogger {
    pub message: Option<(String, UiLogLevel)>,
    message_time: Option<Instant>,
    pub timeout_override: Option<u64>,
}

impl UiLogger {
    /// Create a new UI logger.
    pub fn new() -> Self {
        Self {
            message: None,
            message_time: None,
            timeout_override: None,
        }
    }

    /// Internal helper to set message and timestamp.
    fn set_message(&mut self, msg: String, level: UiLogLevel, timeout: Option<u64>) {
        self.message = Some((msg, level));
        self.message_time = Some(Instant::now());
        self.timeout_override = timeout;
    }

    /// Log a warning (to log and UI).
    pub fn warn(&mut self, msg: impl Into<String>, timeout: Option<u64>) {
        let msg = msg.into();
        log::warn!("{}", msg);
        self.set_message(msg, UiLogLevel::Warning, timeout);
    }

    /// Log an error (to log and UI).
    pub fn error(&mut self, msg: impl Into<String>, timeout: Option<u64>) {
        let msg = msg.into();
        log::error!("{}", msg);
        self.set_message(msg, UiLogLevel::Error, timeout);
    }

    /// Log info (to log and UI).
    pub fn info(&mut self, msg: impl Into<String>, timeout: Option<u64>) {
        let msg = msg.into();
        log::info!("{}", msg);
        self.set_message(msg, UiLogLevel::Info, timeout);
    }

    /// Call this regularly (e.g., every UI frame) to clear old messages.
    pub fn clear_expired(&mut self) {
        if let Some(t) = self.message_time {
            let timeout = self.timeout_override.unwrap_or(LOG_TIMEOUT as u64);
            if t.elapsed() >= Duration::from_secs(timeout) {
                self.message = None;
                self.message_time = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use log::Log;

    #[test]
    fn session_log_captures_reader_messages_without_console_filtering() {
        let console = env_logger::Builder::new()
            .filter_level(log::LevelFilter::Off)
            .build();
        let logger = SessionLogger { console };
        let message = "unique session log test message";
        for level in [log::Level::Info, log::Level::Warn, log::Level::Error] {
            let record = log::Record::builder()
                .args(format_args!("unique session log test message"))
                .level(level)
                .target("comic_reader::test")
                .build();
            assert!(logger.enabled(record.metadata()));
            logger.log(&record);
        }
        let entries = session_entries().unwrap();
        for level in [log::Level::Info, log::Level::Warn, log::Level::Error] {
            assert!(
                entries
                    .iter()
                    .any(|entry| entry.message == message && entry.level == level)
            );
        }
        assert!(!is_session_record(
            &log::Metadata::builder()
                .level(log::Level::Debug)
                .target("comic_reader")
                .build()
        ));
        assert!(!is_session_record(
            &log::Metadata::builder()
                .level(log::Level::Warn)
                .target("third_party")
                .build()
        ));
        assert!(is_session_record(
            &log::Metadata::builder()
                .level(log::Level::Info)
                .target("comic_archive::web_archive")
                .build()
        ));
    }

    #[test]
    fn session_log_keeps_only_the_latest_entries() {
        let mut entries = VecDeque::new();
        for index in 0..=MAX_LOG_ENTRIES {
            append_entry(
                &mut entries,
                LogEntry {
                    time: SystemTime::now(),
                    level: log::Level::Info,
                    target: "comic_reader".to_owned(),
                    message: index.to_string(),
                },
            );
        }
        assert_eq!(entries.len(), MAX_LOG_ENTRIES);
        assert_eq!(entries.front().unwrap().message, "1");
        assert_eq!(entries.back().unwrap().message, MAX_LOG_ENTRIES.to_string());
    }
}
