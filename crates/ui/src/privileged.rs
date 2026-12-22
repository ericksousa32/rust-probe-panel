//! Asking the privileged helper for the restricted fields. The panel never
//! runs as root: it starts the installed helper through `pkexec` and treats
//! what comes back as untrusted.

use model::privileged::{Applied, HelperReport, MAX_OUTPUT_BYTES};
use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

const PKEXEC: &str = "/usr/bin/pkexec";
const HELPER: &str = "/usr/libexec/rust-probe-panel/rust-probe-helper";
/// The helper's own deadline ends with this code.
const HELPER_TIMED_OUT: i32 = 4;
/// `pkexec`: the user closed the authentication dialog.
const DISMISSED: i32 = 126;
/// `pkexec`: not authorized, no agent, or the program could not be run.
const NOT_AUTHORIZED: i32 = 127;

/// Whether the helper can be asked at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    Ready,
    NoPkexec,
    NotInstalled,
    Unsafe,
    SampleData,
}

impl Availability {
    /// Why the button is disabled.
    pub fn explanation(self) -> Option<&'static str> {
        match self {
            Self::Ready => None,
            Self::NoPkexec => Some("pkexec (polkit) is not installed on this system."),
            Self::NotInstalled => Some("The privileged helper is not installed."),
            Self::Unsafe => Some(
                "The installed helper is not protected: it and its folders must belong to \
                 root and not be writable by others.",
            ),
            Self::SampleData => Some("Not available with sample data."),
        }
    }
}

/// What the ownership check needs to know about one path.
#[derive(Debug, Clone, Copy)]
struct Stat {
    uid: u32,
    mode: u32,
    is_dir: bool,
    is_file: bool,
}

fn stat(path: &Path) -> io::Result<Stat> {
    // Does not follow links, so a symlink is neither a directory nor a file.
    let meta = fs::symlink_metadata(path)?;
    Ok(Stat {
        uid: meta.uid(),
        mode: meta.mode(),
        is_dir: meta.file_type().is_dir(),
        is_file: meta.file_type().is_file(),
    })
}

/// The helper and every directory above it must be real (no symlinks), owned
/// by root and not writable by group or others. The helper itself must not be
/// setuid or setgid: its rights come from `pkexec` only.
fn check_helper(path: &Path, stat: impl Fn(&Path) -> io::Result<Stat>) -> Availability {
    for (depth, part) in path.ancestors().enumerate() {
        let meta = match stat(part) {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Availability::NotInstalled,
            Err(_) => return Availability::Unsafe,
        };
        let right_kind = if depth == 0 {
            meta.is_file && meta.mode & 0o111 != 0
        } else {
            meta.is_dir
        };
        let set_id = depth == 0 && meta.mode & 0o6000 != 0;
        if !right_kind || set_id || meta.uid != 0 || meta.mode & 0o022 != 0 {
            return Availability::Unsafe;
        }
    }
    Availability::Ready
}

/// How the process ended and what it printed.
#[derive(Debug)]
pub struct Output {
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
}

/// Why no data came back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Unavailable(Availability),
    NotAuthorized,
    Launch,
    TimedOut,
    Helper,
    Oversized,
    Invalid,
}

impl Failure {
    pub fn message(self) -> &'static str {
        match self {
            Self::Unavailable(why) => why.explanation().unwrap_or("The helper is unavailable."),
            Self::NotAuthorized => {
                "Permission was not granted: authorization failed, no authentication agent \
                 is running, or the helper could not start."
            }
            Self::Launch => "The permission request could not be started.",
            Self::TimedOut => "The privileged helper took too long.",
            Self::Helper => "The privileged helper failed.",
            Self::Oversized => "The privileged helper returned too much data.",
            Self::Invalid => "The privileged helper returned invalid data.",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Reply {
    Data(Box<HelperReport>),
    /// The user closed the dialog; nothing to report.
    Dismissed,
    Failed(Failure),
}

/// Turns the result of one run into a reply. `pkexec` passes the helper's exit
/// code through, so 126 and 127 are only its own when nothing was printed (the
/// helper itself never uses them).
pub fn interpret(result: Result<Output, Failure>) -> Reply {
    let output = match result {
        Ok(output) => output,
        Err(failure) => return Reply::Failed(failure),
    };
    if output.stdout.len() > MAX_OUTPUT_BYTES {
        return Reply::Failed(Failure::Oversized);
    }
    let silent = output.stdout.is_empty();
    match output.code {
        Some(0) => match serde_json::from_slice::<HelperReport>(&output.stdout) {
            Ok(report) if report.validate().is_ok() => Reply::Data(Box::new(report)),
            _ => Reply::Failed(Failure::Invalid),
        },
        Some(DISMISSED) if silent => Reply::Dismissed,
        Some(NOT_AUTHORIZED) if silent => Reply::Failed(Failure::NotAuthorized),
        Some(HELPER_TIMED_OUT) => Reply::Failed(Failure::TimedOut),
        _ => Reply::Failed(Failure::Helper),
    }
}

/// Runs the helper; replaced by a fake in tests.
pub trait Executor: Send + Sync {
    fn availability(&self) -> Availability;
    /// Blocks until the user answers and the helper exits.
    fn run(&self) -> Result<Output, Failure>;
}

/// Sample data: there is nothing real to unlock.
pub struct SampleExecutor;

impl Executor for SampleExecutor {
    fn availability(&self) -> Availability {
        Availability::SampleData
    }

    fn run(&self) -> Result<Output, Failure> {
        Err(Failure::Unavailable(Availability::SampleData))
    }
}

/// `pkexec` and the helper at their fixed absolute paths.
pub struct SystemExecutor;

impl Executor for SystemExecutor {
    fn availability(&self) -> Availability {
        if !Path::new(PKEXEC).is_file() {
            return Availability::NoPkexec;
        }
        check_helper(Path::new(HELPER), stat)
    }

    fn run(&self) -> Result<Output, Failure> {
        // Checked again right before the call.
        let availability = self.availability();
        if availability != Availability::Ready {
            return Err(Failure::Unavailable(availability));
        }
        let mut child = Command::new(PKEXEC)
            // Without a desktop agent, fail instead of prompting on a terminal.
            .arg("--disable-internal-agent")
            .arg(HELPER)
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| Failure::Launch)?;
        let mut stdout = Vec::new();
        let read = match child.stdout.take() {
            // The pipe closes when this arm ends, so a runaway writer stops.
            Some(pipe) => pipe
                .take(MAX_OUTPUT_BYTES as u64 + 1)
                .read_to_end(&mut stdout),
            None => Err(io::ErrorKind::BrokenPipe.into()),
        };
        let status = child.wait().map_err(|_| Failure::Launch)?;
        read.map_err(|_| Failure::Launch)?;
        Ok(Output {
            code: status.code(),
            stdout,
        })
    }
}

enum State {
    Idle,
    Waiting(Receiver<Reply>),
    Failed(Failure),
    /// Authorized, but the helper could not read some or all of it.
    Unread(&'static str),
}

const NOTHING_READ: &str = "Permission was granted, but the information could not be read.";
const PARTLY_READ: &str = "Permission was granted, but only part of the information could be read.";

/// The request shown in the banner.
pub struct Request {
    executor: Arc<dyn Executor>,
    availability: Availability,
    state: State,
    /// A new availability check in progress.
    checking: Option<Receiver<Availability>>,
    /// An earlier report resolved something.
    read_any: bool,
    /// The user closed the banner for this session.
    pub dismissed: bool,
}

impl Request {
    pub fn new(executor: Arc<dyn Executor>) -> Self {
        Self {
            availability: executor.availability(),
            executor,
            state: State::Idle,
            checking: None,
            read_any: false,
            dismissed: false,
        }
    }

    pub fn availability(&self) -> Availability {
        self.availability
    }

    pub fn is_checking(&self) -> bool {
        self.checking.is_some()
    }

    /// Looks for the helper again, off the render loop, e.g. after the user
    /// installed it.
    pub fn recheck(&mut self, wake: impl FnOnce() + Send + 'static) {
        if self.is_waiting() || self.is_checking() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let executor = Arc::clone(&self.executor);
        let spawned = thread::Builder::new()
            .name("helper-check".into())
            .spawn(move || {
                let _ = tx.send(executor.availability());
                wake();
            });
        if spawned.is_ok() {
            self.checking = Some(rx);
        }
    }

    fn poll_check(&mut self) {
        let Some(rx) = &self.checking else {
            return;
        };
        match rx.try_recv() {
            Ok(availability) => {
                self.availability = availability;
                self.state = State::Idle;
                self.checking = None;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => self.checking = None,
        }
    }

    pub fn is_waiting(&self) -> bool {
        matches!(self.state, State::Waiting(_))
    }

    /// What went wrong with the last request, for the banner.
    pub fn problem(&self) -> Option<&'static str> {
        match self.state {
            State::Failed(failure) => Some(failure.message()),
            State::Unread(message) => Some(message),
            _ => None,
        }
    }

    /// Records how much of the last report could be used.
    pub fn applied(&mut self, applied: Applied) {
        self.read_any |= applied != Applied::Nothing;
        self.state = match applied {
            Applied::Complete => State::Idle,
            // Nothing new does not undo what an earlier report filled in.
            Applied::Nothing if !self.read_any => State::Unread(NOTHING_READ),
            Applied::Partial | Applied::Nothing => State::Unread(PARTLY_READ),
        };
    }

    /// Asks on a detached thread, so neither the window nor closing it waits
    /// for the dialog. Ignored while a request is pending.
    pub fn start(&mut self, wake: impl FnOnce() + Send + 'static) {
        if self.is_waiting() || self.is_checking() || self.availability != Availability::Ready {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let executor = Arc::clone(&self.executor);
        let spawned = thread::Builder::new()
            .name("privileged".into())
            .spawn(move || {
                let _ = tx.send(interpret(executor.run()));
                wake();
            });
        self.state = match spawned {
            Ok(_) => State::Waiting(rx),
            Err(_) => State::Failed(Failure::Launch),
        };
    }

    /// Never blocks; returns the report once, when it arrives.
    pub fn poll(&mut self) -> Option<Box<HelperReport>> {
        self.poll_check();
        let State::Waiting(rx) = &self.state else {
            return None;
        };
        let reply = match rx.try_recv() {
            Ok(reply) => reply,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Reply::Failed(Failure::Launch),
        };
        match reply {
            Reply::Data(report) => {
                self.state = State::Idle;
                Some(report)
            }
            Reply::Dismissed => {
                self.state = State::Idle;
                None
            }
            Reply::Failed(failure) => {
                if let Failure::Unavailable(why) = failure {
                    self.availability = why;
                }
                self.state = State::Failed(failure);
                None
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use model::privileged::{PROTOCOL_VERSION, Reading};
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    /// Answers each run with the next queued result, once released.
    pub(crate) struct Fake {
        replies: Mutex<Receiver<Result<Output, Failure>>>,
        pub(crate) runs: AtomicUsize,
        pub(crate) available: Mutex<Availability>,
    }

    pub(crate) fn fake(
        available: Availability,
    ) -> (Arc<Fake>, mpsc::Sender<Result<Output, Failure>>) {
        let (tx, rx) = mpsc::channel();
        let fake = Fake {
            replies: Mutex::new(rx),
            runs: AtomicUsize::new(0),
            available: Mutex::new(available),
        };
        (Arc::new(fake), tx)
    }

    impl Executor for Fake {
        fn availability(&self) -> Availability {
            *self.available.lock().unwrap()
        }

        fn run(&self) -> Result<Output, Failure> {
            self.runs.fetch_add(1, Ordering::SeqCst);
            let replies = self.replies.lock().unwrap();
            replies.recv().unwrap_or(Err(Failure::Launch))
        }
    }

    fn report() -> HelperReport {
        HelperReport {
            protocol_version: PROTOCOL_VERSION,
            system_serial: Reading::Value("FIXTURE".into()),
            board_serial: Reading::Missing,
            chassis_serial: Reading::Missing,
            memory_modules: Reading::Missing,
        }
    }

    pub(crate) fn exit(code: i32, stdout: impl Into<Vec<u8>>) -> Result<Output, Failure> {
        Ok(Output {
            code: Some(code),
            stdout: stdout.into(),
        })
    }

    pub(crate) fn success() -> Result<Output, Failure> {
        exit(0, serde_json::to_vec(&report()).unwrap())
    }

    fn settle(request: &mut Request) -> Option<Box<HelperReport>> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while request.is_waiting() {
            assert!(Instant::now() < deadline);
            if let Some(report) = request.poll() {
                return Some(report);
            }
            thread::yield_now();
        }
        None
    }

    #[test]
    fn exit_codes_and_output_are_interpreted() {
        assert_eq!(interpret(success()), Reply::Data(Box::new(report())));
        assert_eq!(interpret(exit(126, "")), Reply::Dismissed);
        let failed = |result, failure| assert_eq!(interpret(result), Reply::Failed(failure));
        failed(exit(127, ""), Failure::NotAuthorized);
        // Output means the helper ran, so the code is not pkexec's.
        failed(exit(126, "{"), Failure::Helper);
        failed(exit(127, "x"), Failure::Helper);
        failed(exit(4, ""), Failure::TimedOut);
        failed(exit(3, ""), Failure::Helper);
        failed(exit(101, ""), Failure::Helper);
        failed(
            Ok(Output {
                code: None,
                stdout: Vec::new(),
            }),
            Failure::Helper,
        );
        failed(exit(0, ""), Failure::Invalid);
        failed(exit(0, "not json"), Failure::Invalid);
        let mut future = report();
        future.protocol_version = 99;
        failed(
            exit(0, serde_json::to_vec(&future).unwrap()),
            Failure::Invalid,
        );
        let extra = serde_json::to_string(&report())
            .unwrap()
            .replacen('{', "{\"extra\":true,", 1);
        failed(exit(0, extra), Failure::Invalid);
        failed(
            exit(0, vec![b' '; MAX_OUTPUT_BYTES + 1]),
            Failure::Oversized,
        );
    }

    #[test]
    fn one_request_at_a_time_then_data() {
        let (fake, answer) = fake(Availability::Ready);
        let mut request = Request::new(fake.clone());
        request.start(|| {});
        request.start(|| {});
        assert!(request.is_waiting());
        assert!(request.poll().is_none());
        answer.send(success()).unwrap();
        assert!(settle(&mut request).is_some());
        assert_eq!(fake.runs.load(Ordering::SeqCst), 1);
        assert!(!request.is_waiting() && request.problem().is_none());
    }

    #[test]
    fn dismissal_is_silent_and_failures_can_be_retried() {
        let (fake, answer) = fake(Availability::Ready);
        let mut request = Request::new(fake.clone());
        for (result, expected) in [
            (exit(126, ""), None),
            (exit(127, ""), Some(Failure::NotAuthorized)),
            (exit(4, ""), Some(Failure::TimedOut)),
        ] {
            answer.send(result).unwrap();
            request.start(|| {});
            assert!(settle(&mut request).is_none());
            assert_eq!(request.problem(), expected.map(Failure::message));
        }
        assert_eq!(fake.runs.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn nothing_runs_when_unavailable() {
        for why in [
            Availability::NoPkexec,
            Availability::NotInstalled,
            Availability::Unsafe,
            Availability::SampleData,
        ] {
            let (fake, _answer) = fake(why);
            let mut request = Request::new(fake.clone());
            request.start(|| {});
            assert!(!request.is_waiting());
            assert!(why.explanation().is_some());
            assert_eq!(fake.runs.load(Ordering::SeqCst), 0);
        }
    }

    #[test]
    fn closing_does_not_wait_for_a_pending_request() {
        let (fake, _answer) = fake(Availability::Ready);
        let mut request = Request::new(fake);
        request.start(|| {});
        drop(request); // would hang if it joined the thread
    }

    #[test]
    fn a_helper_installed_later_is_found_on_request() {
        let (fake, _answer) = fake(Availability::NotInstalled);
        let mut request = Request::new(fake.clone());
        *fake.available.lock().unwrap() = Availability::Ready;
        assert_eq!(request.availability(), Availability::NotInstalled);
        request.recheck(|| {});
        let deadline = Instant::now() + Duration::from_secs(5);
        while request.is_checking() {
            assert!(Instant::now() < deadline);
            request.poll();
        }
        assert_eq!(request.availability(), Availability::Ready);
    }

    #[test]
    fn helper_ownership_and_permissions() {
        let helper = Path::new("/usr/libexec/example/helper");
        let good = |path: &Path| Stat {
            uid: 0,
            mode: 0o755,
            is_dir: path != helper,
            is_file: path == helper,
        };
        assert_eq!(check_helper(helper, |p| Ok(good(p))), Availability::Ready);
        // Every level matters, the root directory included.
        let parts: Vec<PathBuf> = helper.ancestors().map(Path::to_path_buf).collect();
        for bad in &parts {
            let breakages: [fn(&mut Stat); 4] = [
                |s| s.uid = 1000,
                |s| s.mode = 0o775,
                |s| s.mode = 0o757,
                // What a symlink looks like.
                |s| (s.is_dir, s.is_file) = (false, false),
            ];
            for breakage in breakages {
                let result = check_helper(helper, |p| {
                    let mut stat = good(p);
                    if p == bad {
                        breakage(&mut stat);
                    }
                    Ok(stat)
                });
                assert_eq!(result, Availability::Unsafe, "{bad:?}");
            }
        }
        for mode in [0o4755, 0o2755, 0o6755] {
            let result = check_helper(helper, |p| {
                let mut stat = good(p);
                if p == helper {
                    stat.mode = mode;
                }
                Ok(stat)
            });
            assert_eq!(result, Availability::Unsafe, "{mode:o}");
        }
        let missing = check_helper(helper, |_| Err(io::ErrorKind::NotFound.into()));
        assert_eq!(missing, Availability::NotInstalled);
    }

    #[test]
    fn a_symlink_is_not_followed() {
        let link = std::env::temp_dir().join(format!("probe-link-{}", std::process::id()));
        std::os::unix::fs::symlink("/bin/sh", &link).unwrap();
        let meta = stat(&link).unwrap();
        fs::remove_file(&link).unwrap();
        assert!(!meta.is_file && !meta.is_dir);
    }

    /// Real `pkexec`, installed helper and polkit. Only for a disposable
    /// container; `EXPECT` is `granted` or `refused`.
    #[test]
    #[ignore = "needs pkexec, polkit and the installed helper"]
    fn end_to_end_in_a_container() {
        let reply = interpret(SystemExecutor.run());
        // Only the kind of reply is printed: a report holds serial numbers.
        let got = kind(&reply);
        match std::env::var("EXPECT").as_deref() {
            Ok("granted") => assert!(got == "data", "got {got}"),
            Ok("refused") => assert!(got == "Failed(NotAuthorized)", "got {got}"),
            _ => panic!("set EXPECT"),
        }
    }

    /// A reply described without its contents.
    fn kind(reply: &Reply) -> String {
        match reply {
            Reply::Data(_) => "data".into(),
            Reply::Dismissed => "dismissed".into(),
            Reply::Failed(failure) => format!("Failed({failure:?})"),
        }
    }

    #[test]
    fn e2e_messages_never_carry_the_report() {
        assert_eq!(kind(&interpret(success())), "data");
    }
}
