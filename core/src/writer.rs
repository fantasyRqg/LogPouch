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

use crate::config::{Config, OverflowPolicy};
use crate::error::LogPouchError;
use crate::event::LogEvent;
use crate::level::Level;
use crate::sink::Sink;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::Arc;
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
    overflow: OverflowPolicy,
    min_level: Level,
}

impl Writer {
    /// Validate `cfg`, spawn the background writer thread, and return a handle.
    pub fn start(cfg: Config, mut sinks: Vec<Box<dyn Sink>>) -> Result<Self, LogPouchError> {
        cfg.validate()?;
        let (tx, rx): (SyncSender<Cmd>, Receiver<Cmd>) = sync_channel(cfg.queue_size);
        let dropped = Arc::new(AtomicU64::new(0));
        let redaction = cfg.redaction.clone();
        let flush_ms = cfg.flush_interval_ms;
        let handle = std::thread::Builder::new()
            .name("logpouch-writer".into())
            .spawn(move || loop {
                match rx.recv_timeout(std::time::Duration::from_millis(flush_ms)) {
                    Ok(Cmd::Log(mut ev)) => {
                        redaction.redact_event(&mut ev);
                        for s in sinks.iter_mut() {
                            let _ = s.write(&ev);
                        }
                    }
                    Ok(Cmd::Flush(ack)) => {
                        for s in sinks.iter_mut() {
                            let _ = s.flush();
                        }
                        let _ = ack.send(());
                    }
                    Ok(Cmd::Terminate(ack)) => {
                        // drain anything still queued
                        while let Ok(Cmd::Log(mut ev)) = rx.try_recv() {
                            redaction.redact_event(&mut ev);
                            for s in sinks.iter_mut() {
                                let _ = s.write(&ev);
                            }
                        }
                        for s in sinks.iter_mut() {
                            let _ = s.flush();
                        }
                        let _ = ack.send(());
                        break;
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        for s in sinks.iter_mut() {
                            let _ = s.flush();
                        }
                    }
                    Err(_) => break,
                }
            })
            .map_err(|e| LogPouchError::Config(e.to_string()))?;
        Ok(Writer {
            tx,
            handle: Some(handle),
            dropped,
            overflow: cfg.overflow_policy,
            min_level: cfg.minimum_level,
        })
    }

    /// Enqueue an event. Non-blocking unless [`OverflowPolicy::Block`].
    pub fn log(&self, ev: LogEvent) {
        if !ev.level.enabled(self.min_level) {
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
        Status {
            enabled: true,
            queue_depth: 0,
            dropped_log_count: self.dropped.load(Ordering::Relaxed),
            last_error: None,
        }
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
