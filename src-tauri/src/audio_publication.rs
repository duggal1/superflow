//! Publish only synced audio. A bounded wake queue coalesces notifications.
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
    mpsc::{self, Receiver, SyncSender},
};
use std::time::Duration;
#[derive(Clone)]
pub struct Writer {
    samples: Arc<AtomicU64>,
    wake: SyncSender<()>,
}
pub struct Reader {
    samples: Arc<AtomicU64>,
    wake: std::sync::Mutex<Receiver<()>>,
}
pub fn channel() -> (Writer, Reader) {
    let samples = Arc::new(AtomicU64::new(0));
    let (tx, rx) = mpsc::sync_channel(1);
    (
        Writer {
            samples: samples.clone(),
            wake: tx,
        },
        Reader {
            samples,
            wake: std::sync::Mutex::new(rx),
        },
    )
}
impl Writer {
    pub fn publish(&self, count: u64) {
        self.samples.fetch_max(count, Ordering::Release);
        self.notify()
    }
    pub fn notify(&self) {
        let _ = self.wake.try_send(());
    }
}
impl Reader {
    pub fn samples(&self) -> u64 {
        self.samples.load(Ordering::Acquire)
    }
    pub fn wait(&self) {
        let _ = self
            .wake
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .recv_timeout(Duration::from_millis(100));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coalesces_latest_count() {
        let (w, r) = channel();
        w.publish(1280);
        w.publish(2560);
        w.publish(1280);
        r.wait();
        assert_eq!(r.samples(), 2560);
    }
    #[test]
    fn wakes_reader() {
        let (w, r) = channel();
        let t = std::thread::spawn(move || w.publish(1280));
        r.wait();
        t.join().unwrap();
        assert_eq!(r.samples(), 1280);
    }
}
