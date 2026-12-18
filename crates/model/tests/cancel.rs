use model::CancelToken;
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn wait_times_out_when_not_cancelled() {
    let token = CancelToken::new();
    assert!(!token.wait_timeout(Duration::from_millis(10)));
    assert!(!token.is_cancelled());
}

#[test]
fn cancel_wakes_waiting_thread() {
    let token = CancelToken::new();
    let waiter = token.clone();
    let start = Instant::now();
    let handle = thread::spawn(move || waiter.wait_timeout(Duration::from_secs(30)));
    thread::sleep(Duration::from_millis(20));
    token.cancel();
    assert!(handle.join().unwrap());
    assert!(start.elapsed() < Duration::from_secs(5));
}
