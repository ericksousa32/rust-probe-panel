//! `rust-probe-helper`: runs as root through `pkexec`, prints one JSON report
//! and exits. It takes no arguments, reads no input or environment, writes no
//! files, runs no commands and opens no connections.
//!
//! Exit codes avoid 126 and 127, which `pkexec` uses for itself.

use model::privileged::MAX_OUTPUT_BYTES;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

const EXIT_USAGE: u8 = 2;
const EXIT_OUTPUT: u8 = 3;
const EXIT_TIMEOUT: i32 = 4;
const DEADLINE: Duration = Duration::from_secs(10);

fn main() -> ExitCode {
    if std::env::args_os().len() > 1 {
        eprintln!("rust-probe-helper takes no arguments");
        return ExitCode::from(EXIT_USAGE);
    }
    std::thread::spawn(|| {
        std::thread::sleep(DEADLINE);
        std::process::exit(EXIT_TIMEOUT);
    });

    let report = helper::collect(Path::new("/"));
    let written = serde_json::to_vec(&report)
        .ok()
        .filter(|json| json.len() <= MAX_OUTPUT_BYTES)
        .is_some_and(|json| {
            let mut out = std::io::stdout().lock();
            out.write_all(&json).and_then(|()| out.flush()).is_ok()
        });
    if written {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(EXIT_OUTPUT)
    }
}
