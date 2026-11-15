//! The log of a test, for a test that something is, or is not, in it.

use std::sync::Arc;

/// What the code wrote to the log, every level, while this is held: on this
/// thread, where a `#[tokio::test]` runs its tasks (the handlers and the
/// servers made in the test). For a test that something is not in the log.
///
/// The subscriber is the process's (set once, by the first capture), and writes
/// an event into the buffer of the thread it happens on, if that thread is
/// capturing. A subscriber of this thread alone (`set_default`) would miss an
/// event whose place in the code was first reached by another test's thread:
/// with one scoped subscriber, tracing remembers such a place as never wanted.
pub struct Logs {
    written: Arc<parking_lot::Mutex<Vec<u8>>>,
}

thread_local! {
    static CAPTURED: std::cell::RefCell<Option<Arc<parking_lot::Mutex<Vec<u8>>>>> = const { std::cell::RefCell::new(None) };
}

/// Writes into the buffer of the thread it writes on, or nowhere.
struct LogWriter;

impl std::io::Write for LogWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        CAPTURED.with(|captured| {
            if let Some(written) = captured.borrow().as_ref() {
                written.lock().extend_from_slice(bytes);
            }
        });
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Logs {
    pub fn capture() -> Self {
        static INSTALLED: std::sync::Once = std::sync::Once::new();
        INSTALLED.call_once(|| {
            let subscriber = tracing_subscriber::fmt().with_max_level(tracing::Level::TRACE).with_ansi(false).with_writer(|| LogWriter).finish();
            tracing::subscriber::set_global_default(subscriber).expect("no other test sets the process's subscriber");
        });
        let written = Arc::new(parking_lot::Mutex::new(Vec::new()));
        CAPTURED.with(|captured| *captured.borrow_mut() = Some(written.clone()));
        Self { written }
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.written.lock()).to_string()
    }
}

impl Drop for Logs {
    fn drop(&mut self) {
        CAPTURED.with(|captured| *captured.borrow_mut() = None);
    }
}
