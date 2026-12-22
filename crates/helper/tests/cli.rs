//! The binary's contract with its caller.

use std::process::Command;

#[test]
fn any_argument_is_refused_without_output() {
    for arg in ["--help", "-v", "/etc/shadow", ""] {
        let out = Command::new(env!("CARGO_BIN_EXE_rust-probe-helper"))
            .arg(arg)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{arg:?}");
        assert!(out.stdout.is_empty());
    }
}
