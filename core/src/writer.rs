//! Writer engine: the concurrency layer for LogPouch.
//!
//! A [`Writer`] owns a bounded queue (`std::sync::mpsc::sync_channel`) and a
//! single background thread. Callers enqueue [`LogEvent`]s via [`Writer::log`]
//! (non-blocking, except under [`OverflowPolicy::Block`]); the background
//! thread redacts each event and fans it out to every [`Sink`]. The thread
//! also flushes all sinks periodically (every `flush_interval_ms`) and on an
//! explicit [`Writer::flush`].
//!
//! # v0.1 overflow limitation
//!
//! When the queue is full, [`OverflowPolicy::Block`] blocks the caller (via the
//! channel's blocking `send`). The remaining policies —
//! [`OverflowPolicy::DropNewest`], [`OverflowPolicy::DropOldest`], and
//! [`OverflowPolicy::DropLowestLevel`] — all currently degrade to
//! drop-and-count: the just-rejected event is dropped and `dropped_log_count`
//! is incremented. The richer eviction semantics (evicting the oldest, or the
//! lowest-level, already-queued event) require a custom queue rather than
//! `std::sync::mpsc::sync_channel`, and are deferred to v0.2. For the same
//! reason, [`Status::queue_depth`] reports `0` in v0.1. This is a deliberate,
//! disclosed simplification, not a defect; it still satisfies the core
//! bounded-memory / never-block-unless-`Block` / count-drops guarantee.
//!
//! # v0.1 status field coverage
//!
//! [`Status::last_error`] and [`Status::dropped_log_count`] are live: the
//! former carries the most recent sink write/flush error, the latter the
//! running drop count. The remaining [`Status`] fields are v0.1 placeholders
//! that always report `0`: [`Status::queue_depth`] (see above), plus
//! `current_file_path`, `current_file_size`, and `rotated_file_count` — none of
//! which the writer currently tracks (the active-file bookkeeping lives in the
//! `FileSink`, not the writer). Surfacing those is deferred to a later version.

use crate::config::{Config, OverflowPolicy};
use crate::error::LogPouchError;
use crate::event::LogEvent;
use crate::level::Level;
use crate::sink::Sink;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// A point-in-time snapshot of the writer's state.
#[derive(Clone, Debug, Default)]
pub struct Status {
    pub enabled: bool,
    pub queue_depth: usize,
    pub dropped_log_count: u64,
    pub last_error: Option<String>,
}

enum Cmd {
    Log(Box<LogEvent>),
    Flush(SyncSender<()>),
    Terminate(SyncSender<()>),
}

/// Owns the background writer thread and the bounded command queue.
pub struct Writer {
    tx: SyncSender<Cmd>,
    handle: Option<JoinHandle<()>>,
    dropped: Arc<AtomicU64>,
    last_error: Arc<Mutex<Option<String>>>,
    overflow: OverflowPolicy,
    min_level: Arc<AtomicU8>,
    disabled: Arc<AtomicBool>,
}

impl Writer {
    /// Validate `cfg`, spawn the background writer thread, and return a handle.
    pub fn start(cfg: Config, mut sinks: Vec<Box<dyn Sink>>) -> Result<Self, LogPouchError> {
        cfg.validate()?;
        let (tx, rx): (SyncSender<Cmd>, Receiver<Cmd>) = sync_channel(cfg.queue_size);
        let dropped = Arc::new(AtomicU64::new(0));
        let last_error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let worker_last_error = Arc::clone(&last_error);
        let redaction = cfg.redaction.clone();
        let flush_ms = cfg.flush_interval_ms;
        let handle = std::thread::Builder::new()
            .name("logpouch-writer".into())
            // Record the most recent sink error (write or flush) into the shared
            // slot so `Writer::status().last_error` can surface it (FR-THR-3 /
            // FR-CTL-2). A poisoned lock is ignored (best-effort diagnostics).
            .spawn(move || {
                let record = |e: &LogPouchError| {
                    if let Ok(mut slot) = worker_last_error.lock() {
                        *slot = Some(e.to_string());
                    }
                };
                loop {
                    match rx.recv_timeout(std::time::Duration::from_millis(flush_ms)) {
                        Ok(Cmd::Log(mut ev)) => {
                            redaction.redact_event(&mut ev);
                            for s in sinks.iter_mut() {
                                if let Err(e) = s.write(&ev) {
                                    record(&e);
                                }
                            }
                        }
                        Ok(Cmd::Flush(ack)) => {
                            for s in sinks.iter_mut() {
                                if let Err(e) = s.flush() {
                                    record(&e);
                                }
                            }
                            let _ = ack.send(());
                        }
                        Ok(Cmd::Terminate(ack)) => {
                            // drain anything still queued
                            while let Ok(Cmd::Log(mut ev)) = rx.try_recv() {
                                redaction.redact_event(&mut ev);
                                for s in sinks.iter_mut() {
                                    if let Err(e) = s.write(&ev) {
                                        record(&e);
                                    }
                                }
                            }
                            for s in sinks.iter_mut() {
                                if let Err(e) = s.flush() {
                                    record(&e);
                                }
                            }
                            let _ = ack.send(());
                            break;
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                            for s in sinks.iter_mut() {
                                if let Err(e) = s.flush() {
                                    record(&e);
                                }
                            }
                        }
                        Err(_) => break,
                    }
                }
            })
            .map_err(|e| LogPouchError::Config(e.to_string()))?;
        Ok(Writer {
            tx,
            handle: Some(handle),
            dropped,
            last_error,
            overflow: cfg.overflow_policy,
            min_level: Arc::new(AtomicU8::new(cfg.minimum_level as u8)),
            disabled: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Raise or lower the runtime minimum level gate.
    pub fn set_minimum_level(&self, level: Level) {
        self.min_level.store(level as u8, Ordering::Relaxed);
    }

    /// Permanently gate every event (until process restart): a disabled writer
    /// drops all logs regardless of level (FR-CTL-1).
    pub fn disable(&self) {
        self.disabled.store(true, Ordering::Relaxed);
    }

    /// Enqueue an event. Non-blocking unless [`OverflowPolicy::Block`].
    pub fn log(&self, ev: LogEvent) {
        if self.disabled.load(Ordering::Relaxed) {
            return;
        }
        let min = level_from_u8(self.min_level.load(Ordering::Relaxed));
        if !ev.level.enabled(min) {
            return;
        }
        match self.tx.try_send(Cmd::Log(Box::new(ev))) {
            Ok(()) => {}
            Err(TrySendError::Full(cmd)) => match self.overflow {
                OverflowPolicy::Block => {
                    let _ = self.tx.send(cmd);
                }
                _ => {
                    self.dropped.fetch_add(1, Ordering::Relaxed);
                }
            },
            Err(TrySendError::Disconnected(_)) => {}
        }
    }

    /// Flush all sinks and block until the writer thread acknowledges.
    pub fn flush(&self) -> Result<(), LogPouchError> {
        let (ack, wait) = sync_channel(0);
        self.tx
            .send(Cmd::Flush(ack))
            .map_err(|_| LogPouchError::NotConfigured)?;
        wait.recv().map_err(|_| LogPouchError::NotConfigured)
    }

    /// Terminate the writer: drain remaining logs, flush, and join the thread.
    pub fn shutdown(mut self) -> Result<(), LogPouchError> {
        let (ack, wait) = sync_channel(0);
        let _ = self.tx.send(Cmd::Terminate(ack));
        let _ = wait.recv();
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        Ok(())
    }

    /// Snapshot the writer's current status.
    pub fn status(&self) -> Status {
        let last_error = self
            .last_error
            .lock()
            .ok()
            .and_then(|slot| slot.clone());
        Status {
            enabled: true,
            queue_depth: 0,
            dropped_log_count: self.dropped.load(Ordering::Relaxed),
            last_error,
        }
    }
}

fn level_from_u8(v: u8) -> Level {
    match v {
        0 => Level::Trace,
        1 => Level::Debug,
        2 => Level::Info,
        3 => Level::Notice,
        4 => Level::Warning,
        5 => Level::Error,
        6 => Level::Critical,
        _ => Level::Fault,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::redaction::RedactionPolicy;
    use std::fs;
    use std::sync::Mutex;

    struct MemSink(Arc<Mutex<Vec<String>>>);
    impl Sink for MemSink {
        fn write(&mut self, ev: &LogEvent) -> Result<(), LogPouchError> {
            self.0.lock().unwrap().push(ev.message.clone());
            Ok(())
        }
        fn flush(&mut self) -> Result<(), LogPouchError> {
            Ok(())
        }
    }

    struct FailingSink;
    impl Sink for FailingSink {
        fn write(&mut self, _ev: &LogEvent) -> Result<(), LogPouchError> {
            Err(LogPouchError::Io(std::io::Error::other("boom")))
        }
        fn flush(&mut self) -> Result<(), LogPouchError> {
            Ok(())
        }
    }

    fn cfg(name: &str) -> Config {
        let d = std::env::temp_dir().join(format!("lp_wr_{}_{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let mut c = Config::release_default(d);
        c.minimum_level = Level::Trace;
        c.redaction = RedactionPolicy::none();
        c
    }

    #[test]
    fn logs_flow_through_to_sink_after_flush() {
        let store = Arc::new(Mutex::new(Vec::new()));
        let sink: Box<dyn Sink> = Box::new(MemSink(store.clone()));
        let w = Writer::start(cfg("flow"), vec![sink]).unwrap();
        w.log(LogEvent::new(0, Level::Info, "T", "hello", "S"));
        w.flush().unwrap();
        w.shutdown().unwrap();
        assert_eq!(*store.lock().unwrap(), vec!["hello".to_string()]);
    }

    #[test]
    fn shutdown_drains_remaining() {
        let store = Arc::new(Mutex::new(Vec::new()));
        let sink: Box<dyn Sink> = Box::new(MemSink(store.clone()));
        let w = Writer::start(cfg("drain"), vec![sink]).unwrap();
        for i in 0..50 {
            w.log(LogEvent::new(0, Level::Info, "T", &format!("m{i}"), "S"));
        }
        w.shutdown().unwrap();
        assert_eq!(store.lock().unwrap().len(), 50);
    }

    #[test]
    fn runtime_sink_error_surfaces_in_status() {
        let w = Writer::start(cfg("lasterr"), vec![Box::new(FailingSink)]).unwrap();
        assert!(w.status().last_error.is_none(), "no error before any write");
        w.log(LogEvent::new(0, Level::Info, "T", "boom-trigger", "S"));
        w.flush().unwrap();
        let status = w.status();
        w.shutdown().unwrap();
        assert!(status.last_error.is_some(), "runtime sink error must surface");
        assert!(status.last_error.unwrap().contains("boom"));
    }

    #[test]
    fn set_minimum_level_changes_gate_at_runtime() {
        let store = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink: Box<dyn Sink> = Box::new(MemSink(store.clone()));
        let mut c = cfg("setlevel");
        c.minimum_level = Level::Trace;
        let w = Writer::start(c, vec![sink]).unwrap();
        w.set_minimum_level(Level::Error);          // raise the bar at runtime
        w.log(LogEvent::new(0, Level::Info, "T", "dropped", "S"));   // below Error → gated
        w.log(LogEvent::new(0, Level::Error, "T", "kept", "S"));
        w.flush().unwrap();
        w.shutdown().unwrap();
        let got = store.lock().unwrap();
        assert_eq!(*got, vec!["kept".to_string()]);
    }

    #[test]
    fn redaction_applied_before_sink() {
        let store = Arc::new(Mutex::new(Vec::new()));
        let sink: Box<dyn Sink> = Box::new(MemSink(store.clone()));
        let mut c = cfg("redact");
        c.redaction = RedactionPolicy::mobile_safe();
        let w = Writer::start(c, vec![sink]).unwrap();
        w.log(LogEvent::new(0, Level::Info, "T", "mail user@example.com", "S"));
        w.flush().unwrap();
        w.shutdown().unwrap();
        assert!(!store.lock().unwrap()[0].contains("user@example.com"));
    }
}
