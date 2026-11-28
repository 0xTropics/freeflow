use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tracing::warn;

/// Platform-specific clipboard backend abstraction.
/// Implementations should set OS privacy hints (`ExcludeClipboardContentFromMonitorProcessing`,
/// `org.nspasteboard.ConcealedType`, etc.) when writing secrets.
pub trait ClipboardBackend: Send + Sync {
    fn read_text(&self) -> Result<String, String>;
    fn write_secret_text(&self, text: &str) -> Result<(), String>;
    fn clear(&self) -> Result<(), String>;
}

/// Coordinates secret clipboard writes with generation-guarded auto-clearing so newer
/// copies are never wiped by an older copy's stale timer.
#[derive(Clone)]
pub struct ClipboardCoordinator {
    backend: Arc<dyn ClipboardBackend>,
    generation: Arc<AtomicU64>,
}

impl ClipboardCoordinator {
    pub fn new(backend: Arc<dyn ClipboardBackend>) -> Self {
        Self {
            backend,
            generation: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn read_text(&self) -> Result<String, String> {
        self.backend.read_text()
    }

    pub fn clear_now(&self) -> Result<(), String> {
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.backend.clear()
    }

    pub fn copy_with_auto_clear(&self, text: &str, auto_clear_secs: u64) -> Result<u64, String> {
        let dur = if auto_clear_secs == 0 {
            None
        } else {
            Some(Duration::from_secs(auto_clear_secs))
        };
        self.copy_with_auto_clear_duration(text, dur)
    }

    pub fn copy_with_auto_clear_duration(
        &self,
        text: &str,
        auto_clear: Option<Duration>,
    ) -> Result<u64, String> {
        self.backend.write_secret_text(text)?;
        let my_gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;

        if let Some(delay) = auto_clear
            && !delay.is_zero()
            && let Ok(handle) = tokio::runtime::Handle::try_current()
        {
            let backend = Arc::clone(&self.backend);
            let generation = Arc::clone(&self.generation);
            handle.spawn(async move {
                tokio::time::sleep(delay).await;
                if generation.load(Ordering::SeqCst) == my_gen
                    && let Err(err) = backend.clear()
                {
                    warn!(error = %err, "clipboard auto-clear failed");
                }
            });
        }

        Ok(my_gen)
    }
}
