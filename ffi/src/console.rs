//! Console sink callback interface and the adapter into the core
//! [`ConsoleCallback`] type.
//!
//! `into_core_callback` is consumed by later FFI tasks (controller wiring),
//! so suppress dead-code until then, matching the convention in `types.rs`.
#![allow(dead_code)]

use crate::types::FfiLevel;
use logpouch_core::level::Level;
use logpouch_core::sink::ConsoleCallback;

#[uniffi::export(callback_interface)]
pub trait ConsoleSink: Send + Sync {
    fn write(&self, level: FfiLevel, tag: String, message: String);
}

pub fn into_core_callback(cb: Option<Box<dyn ConsoleSink>>) -> Option<ConsoleCallback> {
    cb.map(|sink| {
        let boxed: ConsoleCallback = Box::new(move |level: Level, tag: &str, msg: &str| {
            sink.write(FfiLevel::from_core(level), tag.to_string(), msg.to_string());
        });
        boxed
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    struct Recorder(Arc<Mutex<Vec<String>>>);
    impl ConsoleSink for Recorder {
        fn write(&self, level: FfiLevel, tag: String, message: String) {
            let _ = level;
            self.0.lock().map(|mut g| g.push(format!("{tag}:{message}"))).ok();
        }
    }

    #[test]
    fn adapter_forwards_to_callback_interface() {
        let store = Arc::new(Mutex::new(Vec::new()));
        let cb = into_core_callback(Some(Box::new(Recorder(store.clone())))).unwrap();
        cb(Level::Info, "Net", "hi");
        assert_eq!(*store.lock().unwrap(), vec!["Net:hi".to_string()]);
    }

    #[test]
    fn none_maps_to_none() {
        assert!(into_core_callback(None).is_none());
    }
}
