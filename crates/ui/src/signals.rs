//! Clean shutdown on `SIGINT` and `SIGTERM`.

use signal_hook::consts::{SIGINT, SIGTERM};
use signal_hook::flag;
use signal_hook::iterator::Signals;
use std::io;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::thread;

/// Calls `shutdown` once, on its own thread, at the first of the two signals.
/// A second one terminates the process the default way, in case the clean
/// shutdown is stuck.
pub fn on_termination(shutdown: impl FnOnce() + Send + 'static) -> io::Result<()> {
    let received = Arc::new(AtomicBool::new(false));
    for signal in [SIGINT, SIGTERM] {
        // Order matters: the first signal finds the flag still unset.
        flag::register_conditional_default(signal, Arc::clone(&received))?;
        flag::register(signal, Arc::clone(&received))?;
    }
    let mut signals = Signals::new([SIGINT, SIGTERM])?;
    thread::Builder::new()
        .name("signals".into())
        .spawn(move || {
            if signals.forever().next().is_some() {
                shutdown();
            }
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use signal_hook::low_level::raise;
    use std::process::Command;
    use std::time::Duration;

    const CHILD: &str = "PROBE_SIGNAL_CHILD";

    /// The signals are raised in a child process, away from the other tests.
    #[test]
    fn both_signals_ask_for_a_clean_shutdown() {
        if let Ok(signal) = std::env::var(CHILD) {
            on_termination(|| std::process::exit(7)).unwrap();
            raise(signal.parse().unwrap()).unwrap();
            thread::sleep(Duration::from_secs(5));
            std::process::exit(1);
        }
        for signal in [SIGINT, SIGTERM] {
            let status = Command::new(std::env::current_exe().unwrap())
                .args(["signals::tests::both_signals", "--test-threads=1"])
                .env(CHILD, signal.to_string())
                .status()
                .unwrap();
            assert_eq!(status.code(), Some(7), "signal {signal}: {status}");
        }
    }
}
