use crate::{Error, Result};
use std::{
    ffi::{OsStr, OsString},
    fs,
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

/// Maximum time to wait for a quitting application to exit before proceeding.
pub const SETTLE_TIMEOUT: Duration = Duration::from_secs(10);
/// Interval between process-exit polls while waiting for an application to quit.
pub const SETTLE_POLL_INTERVAL: Duration = Duration::from_millis(50);

pub trait Runner {
    fn output(
        &self,
        program: &OsStr,
        args: &[OsString],
        token: &CancellationToken,
    ) -> Result<Vec<u8>>;
    /// Sleeps between polling attempts while honoring cancellation.
    /// Test runners inherit this no-op default so polling loops stay fast.
    fn sleep(&self, _duration: Duration, token: &CancellationToken) -> Result<()> {
        check(token)
    }
    /// Waits for an application that was asked to quit to exit, up to a bounded timeout.
    fn settle(&self, process_name: &str, token: &CancellationToken) -> Result<()> {
        wait_for_exit(
            self,
            process_name,
            SETTLE_TIMEOUT,
            SETTLE_POLL_INTERVAL,
            token,
        )
    }
}
pub struct SystemRunner {
    pub scratch: PathBuf,
}
impl Default for SystemRunner {
    fn default() -> Self {
        Self {
            scratch: PathBuf::from(".tmp/process"),
        }
    }
}
impl Runner for SystemRunner {
    fn output(
        &self,
        program: &OsStr,
        args: &[OsString],
        token: &CancellationToken,
    ) -> Result<Vec<u8>> {
        check(token)?;
        fs::create_dir_all(&self.scratch)?;
        let mut stdout = tempfile::NamedTempFile::new_in(&self.scratch)?;
        let mut stderr = tempfile::NamedTempFile::new_in(&self.scratch)?;
        let mut command = Command::new(program);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command
            .args(args)
            .stdin(Stdio::null())
            .stdout(stdout.as_file().try_clone()?)
            .stderr(stderr.as_file().try_clone()?)
            .spawn()?;
        let status = loop {
            if token.is_cancelled() {
                #[cfg(unix)]
                // SAFETY: the child leads its own process group; negative PID targets only that group.
                unsafe {
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::Cancelled);
            }
            if let Some(status) = child.try_wait()? {
                break status;
            }
            thread::sleep(Duration::from_millis(10));
        };
        if !status.success() {
            stderr.seek(SeekFrom::Start(0))?;
            let mut message = String::new();
            stderr.read_to_string(&mut message)?;
            return Err(Error::Process {
                program: program.to_string_lossy().into_owned(),
                message: format!("{status}: {}", message.trim()),
            });
        }
        stdout.seek(SeekFrom::Start(0))?;
        let mut result = Vec::new();
        stdout.read_to_end(&mut result)?;
        Ok(result)
    }
    fn sleep(&self, duration: Duration, token: &CancellationToken) -> Result<()> {
        let deadline = Instant::now() + duration;
        loop {
            check(token)?;
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Ok(());
            }
            thread::sleep(remaining.min(Duration::from_millis(10)));
        }
    }
}
fn escape_ere(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        if matches!(
            ch,
            '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|' | '^' | '$'
        ) {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}
fn process_running(
    runner: &(impl Runner + ?Sized),
    pattern: &str,
    token: &CancellationToken,
) -> Result<bool> {
    let args = [
        OsString::from("-x"),
        OsString::from("--"),
        OsString::from(pattern),
    ];
    match run(runner, "pgrep", &args, token) {
        Ok(stdout) => Ok(!stdout.iter().all(u8::is_ascii_whitespace)),
        Err(Error::Cancelled) => Err(Error::Cancelled),
        // `pgrep` exits 1 when no process matches; treat other non-cancellation
        // probe failures as settled rather than aborting a quit-and-restart sequence.
        Err(_) => Ok(false),
    }
}
/// Polls `pgrep -x` via `runner` until `process_name` exits or the bounded timeout elapses.
pub fn wait_for_exit(
    runner: &(impl Runner + ?Sized),
    process_name: &str,
    timeout: Duration,
    poll_interval: Duration,
    token: &CancellationToken,
) -> Result<()> {
    check(token)?;
    if process_name.is_empty() {
        return Ok(());
    }
    let pattern = escape_ere(process_name);
    let interval = poll_interval.max(Duration::from_millis(1));
    let max_polls = (timeout.as_millis() / interval.as_millis()).max(1) as usize;
    let deadline = Instant::now() + timeout;
    for attempt in 0..max_polls {
        if !process_running(runner, &pattern, token)? {
            return Ok(());
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if attempt + 1 >= max_polls || remaining.is_zero() {
            break;
        }
        runner.sleep(interval.min(remaining), token)?;
    }
    Ok(())
}
pub(crate) fn check(token: &CancellationToken) -> Result<()> {
    if token.is_cancelled() {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}
pub(crate) fn run(
    runner: &(impl Runner + ?Sized),
    program: &str,
    args: &[OsString],
    token: &CancellationToken,
) -> Result<Vec<u8>> {
    runner.output(OsStr::new(program), args, token)
}
