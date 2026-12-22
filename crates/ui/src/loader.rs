//! Runs the inventory collection on its own thread, off the render loop.

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

/// Result of one collection.
#[derive(Debug, Default)]
pub struct Snapshot {
    pub inventory: model::Inventory,
    /// Sources that could not be read, ready for display.
    pub problems: Vec<String>,
}

impl Snapshot {
    /// Collects from the running system.
    pub fn from_system() -> Self {
        let providers = core_info::providers(
            &core_info::SysRoot::system(),
            core_info::Session::from_env(),
        );
        let (inventory, failures) = core_info::collect_all(&providers);
        Self {
            inventory,
            problems: failures.iter().map(describe).collect(),
        }
    }
}

/// `provider: error: cause`.
fn describe(failure: &core_info::ProviderFailure) -> String {
    let mut text = format!("{}: {}", failure.provider, failure.error);
    let mut source = std::error::Error::source(&failure.error);
    while let Some(cause) = source {
        text.push_str(&format!(": {cause}"));
        source = cause.source();
    }
    text
}

/// The collector stopped without delivering anything.
#[derive(Debug, PartialEq, Eq)]
pub struct CollectorFailed;

/// Pending collection. The thread is detached: reading `/sys` is short, and
/// closing the window must not wait for it.
pub struct Loader(Receiver<Snapshot>);

impl Loader {
    /// Starts `collect`; `wake` is called once a result can be polled.
    pub fn spawn(
        collect: impl FnOnce() -> Snapshot + Send + 'static,
        wake: impl FnOnce() + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        // If the thread cannot start, `tx` is dropped and `poll` reports it.
        let _ = thread::Builder::new()
            .name("inventory".into())
            .spawn(move || {
                // Wakes the UI even if `collect` panics.
                let _wake = Wake(Some(wake));
                let tx = tx;
                let _ = tx.send(collect());
            });
        Self(rx)
    }

    /// Never blocks; `None` while still collecting.
    pub fn poll(&self) -> Option<Result<Snapshot, CollectorFailed>> {
        match self.0.try_recv() {
            Ok(snapshot) => Some(Ok(snapshot)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(CollectorFailed)),
        }
    }
}

/// Calls the closure on drop, after the sender declared later is gone.
struct Wake<F: FnOnce()>(Option<F>);

impl<F: FnOnce()> Drop for Wake<F> {
    fn drop(&mut self) {
        if let Some(wake) = self.0.take() {
            wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const WAIT: Duration = Duration::from_secs(5);

    #[test]
    fn delivers_without_blocking_the_caller() {
        let (release, gate) = mpsc::channel::<()>();
        let (woke, awake) = mpsc::channel();
        let loader = Loader::spawn(
            move || {
                gate.recv().unwrap();
                Snapshot::default()
            },
            move || woke.send(()).unwrap(),
        );
        assert!(loader.poll().is_none());
        release.send(()).unwrap();
        awake.recv_timeout(WAIT).unwrap();
        assert!(matches!(loader.poll(), Some(Ok(_))));
    }

    #[test]
    fn a_panicking_collector_is_reported() {
        let (woke, awake) = mpsc::channel();
        let loader = Loader::spawn(
            || panic!("expected by the test"),
            move || woke.send(()).unwrap(),
        );
        awake.recv_timeout(WAIT).unwrap();
        assert!(matches!(loader.poll(), Some(Err(CollectorFailed))));
    }
}
