//! The local agent programs: Claude Code (`claude`) and Codex (`codex`), run once per rewrite
//! with no tools, so they can only answer with text. They use the user's own sign-in.
//!
//! Both run in the temporary directory, so no project's CLAUDE.md or AGENTS.md is read into the
//! rewrite.

use std::io::{self, Read, Write};
#[cfg(all(test, any(windows, target_os = "linux")))]
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use serde_json::Value;

use crate::Job;
use crate::pictures::{Ready, base64};
use crate::proto::{Cli, Fail};

impl Cli {
    fn name(self) -> &'static str {
        match self {
            Cli::ClaudeCode => "Claude Code",
            Cli::Codex => "Codex",
        }
    }
    fn program(self) -> &'static str {
        match self {
            Cli::ClaudeCode => "claude",
            Cli::Codex => "codex",
        }
    }
}

/// The places the installers put the programs, looked in after PATH (a program started from the
/// desktop does not always get the shell's PATH).
fn usual_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    let home =
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    if let Some(h) = &home {
        v.push(h.join(".local").join("bin"));
        v.push(h.join(".claude").join("local"));
        v.push(h.join(".npm-global").join("bin"));
        v.push(h.join(".bun").join("bin"));
        v.push(h.join(".volta").join("bin"));
    }
    if cfg!(windows) {
        if let Some(a) = std::env::var_os("APPDATA") {
            v.push(PathBuf::from(a).join("npm"));
        }
    } else {
        v.push("/opt/homebrew/bin".into());
        v.push("/usr/local/bin".into());
        v.push("/usr/bin".into());
    }
    v
}

fn candidates(dir: &Path, name: &str) -> Vec<PathBuf> {
    if cfg!(windows) {
        ["exe", "cmd", "bat"]
            .iter()
            .map(|e| dir.join(format!("{name}.{e}")))
            .collect()
    } else {
        vec![dir.join(name)]
    }
}

/// The program to run: the one set in Settings, or the first found on PATH or in the usual
/// places.
pub fn find(cli: Cli, configured: &str) -> Result<PathBuf, Fail> {
    let configured = configured.trim().trim_matches('"');
    if !configured.is_empty() {
        let p = PathBuf::from(configured);
        return if p.is_file() {
            Ok(p)
        } else {
            Err(Fail::new(
                "not_found",
                format!(
                    "{} was not found at {configured}. Check its program in Settings › AI.",
                    cli.name()
                ),
            ))
        };
    }
    let path_dirs = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .unwrap_or_default();
    for dir in path_dirs.iter().chain(usual_dirs().iter()) {
        for c in candidates(dir, cli.program()) {
            if c.is_file() {
                return Ok(c);
            }
        }
    }
    Err(Fail::new(
        "not_found",
        format!(
            "{} was not found. Install it, or set its program in Settings › AI.",
            cli.name()
        ),
    ))
}

fn command(program: &Path) -> Command {
    let mut c = Command::new(program);
    c.current_dir(std::env::temp_dir());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashes up for a console program.
        c.creation_flags(0x0800_0000);
    }
    c
}

/// The path and version of the program (`--version`).
pub fn detect(cli: Cli, configured: &str, job: &Job) -> Result<(String, String), Fail> {
    let program = find(cli, configured)?;
    let mut command = command(&program);
    command
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let stdout = start_job(job, &mut command, cli, &program, |child| {
        child.stdout.take()
    })?;
    let mut stdout = pipe_ready(job, stdout)?;
    let mut version = Vec::new();
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    let status = loop {
        drain_pipe(&mut stdout, |chunk| {
            append_bounded(&mut version, chunk, 64 * 1024)
        })
        .map_err(|e| stop_after_pipe_error(job, e))?;
        if let Some(status) = poll_job(job, Some(deadline))? {
            drain_pipe(&mut stdout, |chunk| {
                append_bounded(&mut version, chunk, 64 * 1024)
            })
            .map_err(pipe_failure)?;
            break status;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    if !status.success() {
        let how = status
            .code()
            .map_or_else(|| "was stopped".into(), |c| format!("exited with {c}"));
        return Err(Fail::new(
            "cli",
            format!(
                "{} did not run (--version {how}). Check the program in Settings › AI.",
                cli.name()
            ),
        ));
    }
    let version = String::from_utf8_lossy(&version)
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .to_string();
    Ok((program.to_string_lossy().into_owned(), version))
}

fn start_fail(cli: Cli, program: &Path, e: std::io::Error) -> Fail {
    Fail::new(
        "not_found",
        format!(
            "{} could not be started ({}): {e}",
            cli.name(),
            program.display()
        ),
    )
}

/// Serialize process creation and registration with cancellation. On Windows the tree
/// contains the still-suspended child before it can start a descendant.
fn start_job<T>(
    job: &Job,
    command: &mut Command,
    cli: Cli,
    path: &Path,
    pipes: impl FnOnce(&mut std::process::Child) -> T,
) -> Result<T, Fail> {
    let mut slot = job.child.lock().unwrap_or_else(|e| e.into_inner());
    let (mut child, tree) = job
        .send_with(|| crate::process_tree::Tree::spawn(command, false))?
        .map_err(|e| start_fail(cli, path, e))?;
    let result = pipes(&mut child);
    *slot = Some((child, tree));
    Ok(result)
}

fn finish_job(
    job: &Job,
    deadline: Option<std::time::Instant>,
) -> Result<std::process::ExitStatus, Fail> {
    loop {
        if let Some(status) = poll_job(job, deadline)? {
            return Ok(status);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn poll_job(
    job: &Job,
    deadline: Option<std::time::Instant>,
) -> Result<Option<std::process::ExitStatus>, Fail> {
    let fail = |e: std::io::Error| {
        Fail::new(
            "termination",
            format!("Could not confirm the provider stopped: {e}"),
        )
    };
    let mut slot = job.child.lock().unwrap_or_else(|e| e.into_inner());
    let (child, _) = slot
        .as_mut()
        .ok_or_else(|| Fail::new("cli", "The provider could not be tracked."))?;
    let cancelled = job.is_cancelled();
    if cancelled || deadline.is_some_and(|until| std::time::Instant::now() >= until) {
        let (mut child, tree) = slot
            .take()
            .ok_or_else(|| Fail::new("cli", "The provider could not be tracked."))?;
        #[cfg(target_os = "linux")]
        let (descendants, observer_error) = stop_linux_descendants(child.id());
        #[cfg(target_os = "macos")]
        let descendants = stop_macos_descendants(child.id());
        tree.end(&mut child).map_err(fail)?;
        #[cfg(target_os = "linux")]
        {
            wait_linux_descendants(descendants).map_err(fail)?;
            if let Some(error) = observer_error {
                return Err(fail(error));
            }
        }
        #[cfg(target_os = "macos")]
        wait_macos_descendants(descendants).map_err(fail)?;
        return Err(if cancelled {
            Fail::new("cancelled", "Cancelled.")
        } else {
            Fail::new("cli", "The program did not answer --version.")
        });
    }
    if crate::process_tree::Tree::leader_exited(child).map_err(fail)? {
        let (mut child, _job) = slot
            .take()
            .ok_or_else(|| Fail::new("cli", "The provider could not be tracked."))?;
        // A naturally exited wrapper may have opened a browser for login. Its inner
        // job closes without termination; the editor still owns its outer Windows job.
        return child.wait().map(Some).map_err(fail);
    }
    Ok(None)
}

#[cfg(target_os = "linux")]
fn stop_linux_descendants(root: u32) -> (Vec<std::os::fd::OwnedFd>, Option<io::Error>) {
    use std::os::fd::{AsRawFd, FromRawFd};
    fn birth(pid: u32) -> Option<(u32, u64)> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let mut fields = stat.rsplit_once(')')?.1.split_ascii_whitespace();
        let parent = fields.nth(1)?.parse().ok()?;
        Some((parent, fields.nth(17)?.parse().ok()?))
    }
    let entries = match std::fs::read_dir("/proc") {
        Ok(entries) => entries,
        Err(e) => return (Vec::new(), Some(e)),
    };
    let mut children = std::collections::HashMap::<u32, Vec<(u32, u64)>>::new();
    for entry in entries.flatten() {
        if let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse().ok())
            && let Some((parent, started)) = birth(pid)
        {
            children.entry(parent).or_default().push((pid, started));
        }
    }
    let mut pending = vec![root];
    let mut tracked = Vec::new();
    let mut observer_error = None;
    while let Some(parent) = pending.pop() {
        for (pid, started) in children.remove(&parent).unwrap_or_default() {
            // SAFETY: a successful pidfd_open returns a new descriptor for this process.
            let handle = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
            if handle < 0 {
                let e = io::Error::last_os_error();
                if birth(pid) == Some((parent, started)) {
                    observer_error.get_or_insert(e);
                    pending.push(pid);
                }
                continue;
            }
            let handle = unsafe { std::os::fd::OwnedFd::from_raw_fd(handle as i32) };
            if birth(pid) == Some((parent, started)) {
                pending.push(pid);
                tracked.push(handle);
            }
        }
    }
    // Send through the descriptors in reverse ancestry order. A numeric PID could have
    // been reused since the process list was read.
    for handle in tracked.iter().rev() {
        // SAFETY: the descriptor remains open and a null siginfo uses the default.
        unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                handle.as_raw_fd(),
                libc::SIGKILL,
                std::ptr::null::<libc::siginfo_t>(),
                0,
            );
        }
    }
    (tracked, observer_error)
}

#[cfg(target_os = "linux")]
fn wait_linux_descendants(tracked: Vec<std::os::fd::OwnedFd>) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    let until = std::time::Instant::now() + Duration::from_secs(2);
    for handle in tracked {
        let mut poll = libc::pollfd {
            fd: handle.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let millis = until
            .saturating_duration_since(std::time::Instant::now())
            .as_millis() as i32;
        // SAFETY: poll borrows one initialized descriptor for at most the remaining deadline.
        match unsafe { libc::poll(&mut poll, 1, millis) } {
            1 if poll.revents & libc::POLLIN != 0 => {}
            0 => return Err(std::io::ErrorKind::TimedOut.into()),
            _ => return Err(std::io::Error::last_os_error()),
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
type MacProcess = (i32, u64, u64);

#[cfg(target_os = "macos")]
fn mac_process(pid: i32) -> Option<(u32, MacProcess)> {
    // SAFETY: proc_pidinfo fills a proc_bsdinfo when it returns its exact size.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = size_of_val(&info) as i32;
    let got =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    // Darwin records a zombie as state 5. Its process has already exited.
    (got == size && info.pbi_status != 5).then_some((
        info.pbi_ppid,
        (pid, info.pbi_start_tvsec, info.pbi_start_tvusec),
    ))
}

#[cfg(target_os = "macos")]
fn stop_macos_descendants(root: u32) -> Vec<MacProcess> {
    let mut parents = vec![root];
    let mut tracked = Vec::new();
    let mut ids = [0i32; 1024];
    while let Some(parent) = parents.pop() {
        ids.fill(0);
        // SAFETY: the IDs buffer is writable for the specified byte length.
        let count = unsafe {
            libc::proc_listchildpids(
                parent as libc::pid_t,
                ids.as_mut_ptr().cast(),
                size_of_val(&ids) as i32,
            )
        };
        if count <= 0 {
            continue;
        }
        for pid in ids.iter().copied().filter(|&pid| pid > 0) {
            if let Some((ppid, observed)) = mac_process(pid)
                && ppid == parent
                && !tracked.contains(&observed)
            {
                parents.push(pid as u32);
                tracked.push(observed);
            }
        }
    }
    for observed in tracked.iter().rev() {
        if mac_process(observed.0).is_some_and(|(_, current)| current == *observed) {
            // SAFETY: the last identity check bound this PID to the observed descendant.
            unsafe { libc::kill(observed.0, libc::SIGKILL) };
        }
    }
    tracked
}

#[cfg(target_os = "macos")]
fn wait_macos_descendants(tracked: Vec<MacProcess>) -> std::io::Result<()> {
    let until = std::time::Instant::now() + Duration::from_secs(2);
    while tracked
        .iter()
        .any(|seen| mac_process(seen.0).is_some_and(|(_, current)| current == *seen))
    {
        if std::time::Instant::now() >= until {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

/// Owns the prompt and joins its writer, even when a helper keeps the pipe's
/// read end after the provider exits. Unix uses a nonblocking write end.
struct InputPump {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl InputPump {
    fn start(
        mut pipe: impl Write + Send + 'static,
        text: String,
        sent: impl FnOnce() + Send + 'static,
    ) -> io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let cancelled = stop.clone();
        let thread = std::thread::Builder::new()
            .name("provider-input".into())
            .spawn(move || {
                let mut bytes = text.as_bytes();
                while !bytes.is_empty() {
                    if cancelled.load(Ordering::Acquire) {
                        return;
                    }
                    match pipe.write(bytes) {
                        Ok(0) => return,
                        Ok(count) => bytes = &bytes[count..],
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(10));
                        }
                        Err(_) => return,
                    }
                }
                sent();
            })?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for InputPump {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let Some(thread) = self.thread.take() else {
            return;
        };
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::System::IO::CancelSynchronousIo;
            // Repeat until the writer observes stop. A single cancellation can
            // come just before the writer enters WriteFile.
            while !thread.is_finished() {
                // SAFETY: the join handle owns the live thread handle.
                unsafe { CancelSynchronousIo(thread.as_raw_handle()) };
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        let _ = thread.join();
    }
}

#[cfg(windows)]
fn provider_input_pipe() -> io::Result<(Stdio, std::fs::File)> {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::Pipes::CreatePipe;
    let mut read = std::ptr::null_mut();
    let mut write = std::ptr::null_mut();
    // CreatePipe is synchronous. Command gives the child an inheritable copy of the
    // read end. The parent writer is the handle CancelSynchronousIo can interrupt.
    // SAFETY: both outputs are writable; null security attributes make the handles private.
    if unsafe { CreatePipe(&raw mut read, &raw mut write, std::ptr::null(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: each successful output is a distinct owned handle.
    let read = unsafe { OwnedHandle::from_raw_handle(read) };
    let write = unsafe { OwnedHandle::from_raw_handle(write) };
    Ok((
        Stdio::from(std::fs::File::from(read)),
        std::fs::File::from(write),
    ))
}

#[cfg(unix)]
fn provider_input_pipe() -> io::Result<(Stdio, std::fs::File)> {
    let (reader, writer) = std::io::pipe()?;
    Ok((
        reader.into(),
        std::fs::File::from(std::os::fd::OwnedFd::from(writer)),
    ))
}

/// What a run of a CLI gave: its JSON lines are read by `line`, which returns the text so far
/// for progress.
fn run(
    cli: Cli,
    program: &str,
    args: &[String],
    stdin_text: &str,
    job: &Job,
    progress: &dyn Fn(usize),
    line: &mut dyn FnMut(&Value) -> usize,
) -> Result<(std::process::ExitStatus, String), Fail> {
    let program = find(cli, program)?;
    // A run cancelled before its program starts never starts it (review of #54, 12).
    if job.is_cancelled() {
        return Err(Fail::new("cancelled", "Cancelled."));
    }
    let mut command = command(&program);
    command.args(args);
    run_command(cli, &program, command, stdin_text, job, progress, line)
}

fn run_command(
    cli: Cli,
    program: &Path,
    mut command: Command,
    stdin_text: &str,
    job: &Job,
    progress: &dyn Fn(usize),
    line: &mut dyn FnMut(&Value) -> usize,
) -> Result<(std::process::ExitStatus, String), Fail> {
    let (reader, writer) = provider_input_pipe().map_err(pipe_failure)?;
    command
        .stdin(reader)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let (stdout, stderr) = start_job(job, &mut command, cli, program, |child| {
        (child.stdout.take(), child.stderr.take())
    })?;
    // Close the Command's copy of the read end. An exited wrapper without a helper
    // can then close the pipe in the ordinary way.
    drop(command);
    let mut stdout = pipe_ready(job, stdout)?;
    let mut stderr = pipe_ready(job, stderr)?;
    let writer = pipe_ready(job, Some(writer))?;
    let sender = job.clone();
    let _input = writer
        .map(|pipe| InputPump::start(pipe, stdin_text.to_owned(), move || sender.sending()))
        .transpose()
        .map_err(|e| stop_after_pipe_error(job, e))?;
    let mut error_text = Vec::new();
    let mut row = Vec::new();
    let mut overflow = false;
    let mut last = std::time::Instant::now();
    let mut read_stdout = |chunk: &[u8]| {
        for part in chunk.split_inclusive(|&b| b == b'\n') {
            overflow |= row.len().saturating_add(part.len()) > STDOUT_LINE_MAX;
            append_bounded(&mut row, part, STDOUT_LINE_MAX);
            if part.ends_with(b"\n") {
                if !overflow && let Ok(v) = serde_json::from_slice::<Value>(&row) {
                    let chars = line(&v);
                    if last.elapsed() >= Duration::from_millis(100) {
                        last = std::time::Instant::now();
                        progress(chars);
                    }
                }
                row.clear();
                overflow = false;
            }
        }
    };
    let mut read_stderr = |chunk: &[u8]| append_bounded(&mut error_text, chunk, STDERR_MAX);
    let status = loop {
        if job.is_cancelled() {
            break finish_job(job, None)?;
        }
        let output = drain_pipe(&mut stdout, &mut read_stdout)
            .and_then(|read| drain_pipe(&mut stderr, &mut read_stderr).map(|errors| read || errors))
            .map_err(|e| stop_after_pipe_error(job, e))?;
        if let Some(status) = poll_job(job, None)? {
            // The wrapper is gone. Drain available bytes without waiting for a login
            // browser or another helper that inherited the other ends.
            drain_pipe(&mut stdout, &mut read_stdout).map_err(pipe_failure)?;
            drain_pipe(&mut stderr, &mut read_stderr).map_err(pipe_failure)?;
            read_stdout(b"\n");
            break status;
        }
        if !output {
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    Ok((status, stderr_text(error_text)))
}

const STDOUT_LINE_MAX: usize = 16 * 1024 * 1024;

fn append_bounded(bytes: &mut Vec<u8>, chunk: &[u8], cap: usize) {
    bytes.extend_from_slice(&chunk[..chunk.len().min(cap.saturating_sub(bytes.len()))]);
}

fn pipe_failure(e: io::Error) -> Fail {
    Fail::new(
        "provider_io",
        format!("Could not use the provider's input or output: {e}"),
    )
}

fn stop_after_pipe_error(job: &Job, error: io::Error) -> Fail {
    job.cancel();
    match finish_job(job, None) {
        Err(fail) if fail.kind == "termination" => fail,
        _ => pipe_failure(error),
    }
}

#[cfg(unix)]
fn pipe_ready<P: std::os::fd::AsRawFd>(job: &Job, pipe: Option<P>) -> Result<Option<P>, Fail> {
    if let Some(pipe) = &pipe {
        // SAFETY: the descriptor belongs to the live pipe.
        let flags = unsafe { libc::fcntl(pipe.as_raw_fd(), libc::F_GETFL) };
        if flags < 0
            || unsafe { libc::fcntl(pipe.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0
        {
            return Err(stop_after_pipe_error(job, io::Error::last_os_error()));
        }
    }
    Ok(pipe)
}

#[cfg(windows)]
fn pipe_ready<P>(_: &Job, pipe: Option<P>) -> Result<Option<P>, Fail> {
    Ok(pipe)
}

fn drain_pipe<P: Read + PipeRead>(
    pipe: &mut Option<P>,
    mut handle: impl FnMut(&[u8]),
) -> io::Result<bool> {
    let Some(input) = pipe.as_mut() else {
        return Ok(false);
    };
    let mut buffer = [0u8; 8192];
    let mut any = false;
    // Even a pipe continuously fed by a detached process gets a bounded drain.
    for _ in 0..128 {
        match input.read_ready(&mut buffer) {
            Ok(0) => {
                *pipe = None;
                break;
            }
            Ok(n) => {
                any = true;
                handle(&buffer[..n]);
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(any)
}

trait PipeRead {
    fn read_ready(&mut self, buffer: &mut [u8]) -> io::Result<usize>;
}

#[cfg(unix)]
impl<P: Read> PipeRead for P {
    fn read_ready(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.read(buffer)
    }
}

#[cfg(windows)]
impl<P: Read + std::os::windows::io::AsRawHandle> PipeRead for P {
    fn read_ready(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        use windows_sys::Win32::{
            Foundation::{ERROR_BROKEN_PIPE, ERROR_PIPE_NOT_CONNECTED},
            System::Pipes::PeekNamedPipe,
        };
        let mut available = 0;
        // SAFETY: the read handle and available byte count remain live for this call.
        if unsafe {
            PeekNamedPipe(
                self.as_raw_handle(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                &mut available,
                std::ptr::null_mut(),
            )
        } == 0
        {
            let e = io::Error::last_os_error();
            if matches!(e.raw_os_error(), Some(code) if code == ERROR_BROKEN_PIPE as i32 || code == ERROR_PIPE_NOT_CONNECTED as i32)
            {
                return Ok(0);
            }
            return Err(e);
        }
        if available == 0 {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let n = buffer.len().min(available as usize);
        self.read(&mut buffer[..n])
    }
}

/// The most of a program's stderr that is read.
const STDERR_MAX: usize = 256 * 1024;

/// What a program wrote to stderr as text. When the read stopped at [`STDERR_MAX`], the line at
/// the cut goes: part of a key there could not be found and hidden (audit 1 round 4, #6).
fn stderr_text(mut b: Vec<u8>) -> String {
    if b.len() >= STDERR_MAX {
        b.truncate(b.iter().rposition(|&c| c == b'\n').unwrap_or(0));
    }
    String::from_utf8_lossy(&b).into_owned()
}

/// The last lines of what a program wrote to stderr, for a message.
fn tail(stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let start = lines.len().saturating_sub(3);
    lines[start..].join(" ")
}

/// A sign-in problem in what a CLI said becomes an `auth` failure.
fn classify(cli: Cli, msg: &str) -> Fail {
    let low = msg.to_lowercase();
    let kind = if [
        "/login",
        "log in",
        "login",
        "not logged",
        "api key",
        "authenticat",
        "unauthorized",
    ]
    .iter()
    .any(|k| low.contains(k))
    {
        "auth"
    } else if low.contains("rate limit")
        || low.contains("usage limit")
        || low.contains("overloaded")
    {
        "rate"
    } else {
        "cli"
    };
    let msg = if msg.trim().is_empty() {
        "it stopped without saying why".to_string()
    } else {
        msg.trim().to_string()
    };
    Fail::new(kind, format!("{}: {msg}", cli.name()))
}

/// Claude Code's arguments. `--tools ""` turns off its own tools and `--strict-mcp-config`, with
/// no `--mcp-config`, the MCP servers of the user's configuration (D-213). With pictures the
/// input is one stream-json line (D-221).
pub fn claude_args(model: &str, effort: &str, system: &str, with_images: bool) -> Vec<String> {
    let mut a: Vec<String> = [
        "-p",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--tools",
        "",
        "--strict-mcp-config",
        "--no-session-persistence",
        "--system-prompt",
        system,
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if with_images {
        a.extend(["--input-format".into(), "stream-json".into()]);
    }
    if !model.is_empty() {
        a.extend(["--model".into(), model.into()]);
    }
    if !effort.is_empty() {
        a.extend(["--effort".into(), effort.into()]);
    }
    a
}

/// What Claude Code reads on stdin for a run with pictures: one user message whose content is
/// the pictures, then the text.
pub fn claude_input(prompt: &str, images: &[Ready]) -> String {
    let mut content: Vec<Value> = images
        .iter()
        .map(|r| {
            serde_json::json!({"type": "image", "source": {
                "type": "base64", "media_type": r.mime, "data": base64(&r.bytes)}})
        })
        .collect();
    content.push(serde_json::json!({"type": "text", "text": prompt}));
    let line = serde_json::json!({
        "type": "user",
        "message": {"role": "user", "content": content},
    });
    format!("{line}\n")
}

/// Claude Code's stream-json lines: text deltas for progress, then one `result` line.
#[derive(Default)]
pub struct ClaudeLines {
    pub streamed: String,
    pub result: Option<Result<String, String>>,
}

impl ClaudeLines {
    pub fn line(&mut self, v: &Value) -> usize {
        match v["type"].as_str().unwrap_or("") {
            "stream_event" => {
                let e = &v["event"];
                if e["type"] == "content_block_delta" && e["delta"]["type"] == "text_delta" {
                    self.streamed
                        .push_str(e["delta"]["text"].as_str().unwrap_or(""));
                }
            }
            "result" => {
                let text = v["result"].as_str().unwrap_or("").to_string();
                let failed = v["is_error"] == true
                    || v["subtype"]
                        .as_str()
                        .is_some_and(|s| s.starts_with("error"));
                self.result = Some(if failed {
                    let errs = v["errors"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|e| e.as_str())
                                .collect::<Vec<_>>()
                                .join(" ")
                        })
                        .unwrap_or_default();
                    Err(if text.is_empty() { errs } else { text })
                } else {
                    Ok(text)
                });
            }
            _ => {}
        }
        self.streamed.chars().count()
    }
}

#[allow(clippy::too_many_arguments)]
pub fn run_claude(
    program: &str,
    model: &str,
    effort: &str,
    system: &str,
    prompt: &str,
    images: &[Ready],
    job: &Job,
    progress: &dyn Fn(usize),
) -> Result<String, Fail> {
    let cli = Cli::ClaudeCode;
    let mut lines = ClaudeLines::default();
    let input = if images.is_empty() {
        prompt.to_string()
    } else {
        claude_input(prompt, images)
    };
    let r = run(
        cli,
        program,
        &claude_args(model, effort, system, !images.is_empty()),
        &input,
        job,
        progress,
        &mut |v| lines.line(v),
    );
    if job.is_cancelled() {
        return Err(Fail::new("cancelled", "Cancelled."));
    }
    let (status, stderr) = r?;
    match lines.result {
        Some(Ok(text)) => Ok(text),
        Some(Err(msg)) => Err(classify(cli, &msg)),
        None => Err(classify(cli, &said(status, &stderr))),
    }
}

/// The program's own words on stderr, or how it ended.
fn said(status: std::process::ExitStatus, stderr: &str) -> String {
    let t = tail(stderr);
    if t.is_empty() {
        format!("it ended ({status}) without an answer")
    } else {
        t
    }
}

/// Codex's arguments: one `--image` per picture file, and the prompt on stdin (`-`), after `--`
/// when there are pictures, since `--image` takes several values.
pub fn codex_args(model: &str, effort: &str, images: &[PathBuf]) -> Vec<String> {
    let mut a: Vec<String> = [
        "exec",
        "--json",
        "--skip-git-repo-check",
        "--ephemeral",
        "--sandbox",
        "read-only",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if !model.is_empty() {
        a.extend(["-m".into(), model.into()]);
    }
    if !effort.is_empty() {
        a.extend(["-c".into(), format!("model_reasoning_effort=\"{effort}\"")]);
    }
    for p in images {
        a.extend(["--image".into(), p.to_string_lossy().into_owned()]);
    }
    if !images.is_empty() {
        a.push("--".into());
    }
    // The prompt is read from stdin.
    a.push("-".into());
    a
}

/// The start of the name of a folder that holds a Codex run's pictures.
pub const PICTURES_DIR: &str = "mdedit-ai-pictures-";

/// A folder older than this is a run's that never cleaned up (the engine was killed): the
/// longest a run can take is far below it.
pub const PICTURES_STALE: Duration = Duration::from_secs(6 * 3600);

/// The runs' folders of this engine, counted, so two in one tick of the clock are two (Fable's
/// review of V1, 20).
static PICTURES_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A new private folder under the temp folder with a run's pictures in it, as `1.jpg`, `2.png`…;
/// removed when it is dropped.
pub struct PictureFiles {
    pub dir: PathBuf,
    pub files: Vec<PathBuf>,
}

impl PictureFiles {
    pub fn write(images: &[Ready]) -> Result<PictureFiles, Fail> {
        let temp = std::env::temp_dir();
        sweep(&temp, PICTURES_STALE);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let seq = PICTURES_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = temp.join(format!(
            "{PICTURES_DIR}{}-{nanos}-{seq}",
            std::process::id()
        ));
        let fail = |e: std::io::Error| {
            Fail::new(
                "image",
                format!("The pictures could not be written for Codex: {e}"),
            )
        };
        let b = std::fs::DirBuilder::new();
        #[cfg(unix)]
        let b = {
            use std::os::unix::fs::DirBuilderExt;
            let mut b = b;
            b.mode(0o700);
            b
        };
        b.create(&dir).map_err(fail)?;
        let mut me = PictureFiles {
            dir,
            files: Vec::new(),
        };
        if me.dir.to_string_lossy().contains(',') {
            return Err(Fail::new(
                "image",
                "Codex cannot be sent pictures from a temp folder whose path has a comma in it.",
            ));
        }
        for (i, r) in images.iter().enumerate() {
            let f = me.dir.join(format!("{}.{}", i + 1, r.ext));
            std::fs::write(&f, &r.bytes).map_err(fail)?;
            me.files.push(f);
        }
        Ok(me)
    }
}

impl Drop for PictureFiles {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Removes the picture folders runs left behind (an engine that was killed): those under `temp`
/// named for them and older than `stale`. Called before each Codex run with pictures and, on
/// its own thread, when the engine starts (Fable's review of V1, 18: a killed engine's folder
/// waited for a next Codex run that might never come).
pub fn sweep(temp: &Path, stale: Duration) {
    let Ok(rd) = std::fs::read_dir(temp) else {
        return;
    };
    for e in rd.flatten() {
        // The name first (Fable's review of V1 round 2, 5): the rest of the temp folder is not
        // looked at.
        if !e.file_name().to_string_lossy().starts_with(PICTURES_DIR) {
            continue;
        }
        let stale = e
            .metadata()
            .ok()
            .filter(|m| m.is_dir())
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age >= stale);
        if stale {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Codex's `exec --json` lines: `item.completed` items of type `agent_message` carry the answer;
/// `turn.failed` and `error` the failures.
#[derive(Default)]
pub struct CodexLines {
    pub text: Option<String>,
    pub error: Option<String>,
}

impl CodexLines {
    pub fn line(&mut self, v: &Value) -> usize {
        match v["type"].as_str().unwrap_or("") {
            "item.completed" if v["item"]["type"] == "agent_message" => {
                self.text = v["item"]["text"].as_str().map(str::to_string);
            }
            "turn.failed" => {
                self.error = v["error"]["message"].as_str().map(str::to_string);
            }
            "error" => {
                self.error = v["message"].as_str().map(str::to_string);
            }
            _ => {}
        }
        self.text.as_deref().map_or(0, |t| t.chars().count())
    }
}

#[allow(clippy::too_many_arguments)]
pub fn run_codex(
    program: &str,
    model: &str,
    effort: &str,
    system: &str,
    prompt: &str,
    images: &[Ready],
    job: &Job,
    progress: &dyn Fn(usize),
) -> Result<String, Fail> {
    let cli = Cli::Codex;
    let mut lines = CodexLines::default();
    // Codex takes no system prompt on its command line: the rules go first in the prompt.
    let input = format!("{system}\n\n{prompt}");
    // Kept to the end of the run: the folder goes when this does.
    let pictures = if images.is_empty() {
        None
    } else {
        Some(PictureFiles::write(images)?)
    };
    let files = pictures.as_ref().map_or(&[][..], |p| &p.files[..]);
    let r = run(
        cli,
        program,
        &codex_args(model, effort, files),
        &input,
        job,
        progress,
        &mut |v| lines.line(v),
    );
    if job.is_cancelled() {
        return Err(Fail::new("cancelled", "Cancelled."));
    }
    let (status, stderr) = r?;
    if let Some(e) = lines.error {
        return Err(classify(cli, &e));
    }
    match lines.text {
        Some(t) if status.success() => Ok(t),
        _ => Err(classify(cli, &said(status, &stderr))),
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[test]
fn cancelling_detection_stops_the_registered_version_process() {
    let path = std::env::temp_dir().join(format!("mdedit-ai-slow-version-{}", std::process::id()));
    #[cfg(windows)]
    let path = path.with_extension("cmd");
    #[cfg(windows)]
    std::fs::write(
        &path,
        "@powershell.exe -NoProfile -NonInteractive -Command \"Start-Sleep 14\"\r\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(&path, "#!/bin/sh\nsleep 14\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let job = Job::default();
    let detector = job.clone();
    let program = path.to_string_lossy().into_owned();
    let (finished, result) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        finished
            .send(detect(Cli::ClaudeCode, &program, &detector))
            .unwrap();
    });
    let until = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if job.child.lock().unwrap().is_some() {
            break;
        }
        assert!(
            std::time::Instant::now() < until,
            "the version process was never registered"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    job.cancel();
    assert!(
        result
            .recv_timeout(Duration::from_secs(3))
            .unwrap()
            .is_err()
    );
    worker.join().unwrap();
    assert!(job.child.lock().unwrap().is_none());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn input_pump_stops_with_a_full_pipe_and_open_reader() {
    struct WatchedWriter(std::io::PipeWriter, Arc<AtomicBool>);

    impl Write for WatchedWriter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            self.0.flush()
        }
    }

    impl Drop for WatchedWriter {
        fn drop(&mut self) {
            self.1.store(true, Ordering::Release);
        }
    }

    let (mut read, write) = std::io::pipe().unwrap();
    let (finished, done) = std::sync::mpsc::channel();
    let sent = Arc::new(AtomicBool::new(false));
    let signal = sent.clone();
    let released = Arc::new(AtomicBool::new(false));
    let watch = released.clone();
    let thread = std::thread::spawn(move || {
        let write = pipe_ready(&Job::default(), Some(write))
            .ok()
            .flatten()
            .unwrap();
        let pump = InputPump::start(
            WatchedWriter(write, watch),
            "x".repeat(1024 * 1024),
            move || {
                signal.store(true, Ordering::Release);
            },
        )
        .unwrap();
        // Let the pump begin writing while the original reader is still open.
        std::thread::sleep(Duration::from_millis(80));
        drop(pump);
        finished.send(()).unwrap();
    });
    let mut first = [0];
    read.read_exact(&mut first).unwrap();
    assert_eq!(first, [b'x']);
    let stopped = done.recv_timeout(Duration::from_secs(3));
    let released_while_open = released.load(Ordering::Acquire);
    drop(read);
    thread.join().unwrap();
    assert!(
        released_while_open,
        "the writer kept the prompt and pipe after the wrapper exited"
    );
    assert!(
        stopped.is_ok(),
        "the writer remained blocked while the reader was open"
    );
    assert!(!sent.load(Ordering::Acquire));
}

#[test]
fn inherited_stdin_helper() {
    let Some(dir) = std::env::var_os("MDEDIT_TEST_INHERITED_STDIN") else {
        return;
    };
    let dir = PathBuf::from(dir);
    if std::env::var_os("MDEDIT_TEST_STDIN_READER").is_some() {
        let mut first = [0];
        std::io::stdin().read_exact(&mut first).unwrap();
        std::fs::write(dir.join("reader"), first).unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(8);
        while !dir.join("stop").exists() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::write(dir.join("exited"), b"done").unwrap();
    } else {
        let executable = std::env::current_exe().unwrap();
        let mut child = command(&executable);
        child
            .args(["--exact", "cli::inherited_stdin_helper"])
            .env("MDEDIT_TEST_STDIN_READER", "1")
            .stdin(Stdio::inherit())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = child.spawn().unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(3);
        while !dir.join("reader").exists() {
            if std::time::Instant::now() >= until {
                let _ = child.kill();
                let _ = child.wait();
                panic!("the child did not receive the provider's input");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        // Leave the actual child holding its inherited reader on wrapper exit.
        std::mem::drop(child);
    }
}

#[test]
fn a_provider_wrapper_exits_with_its_child_still_holding_stdin() {
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "mdedit-provider-stdin-{}-{time}",
        std::process::id()
    ));
    std::fs::create_dir(&dir).unwrap();
    let folder = dir.clone();
    let (finished, done) = std::sync::mpsc::channel();
    let job = Job::default();
    let sent = Arc::new(AtomicBool::new(false));
    let report = sent.clone();
    *job.on_send.lock().unwrap() = Some(Box::new(move || report.store(true, Ordering::Release)));
    let worker = std::thread::spawn(move || {
        let executable = std::env::current_exe().unwrap();
        let mut wrapper = command(&executable);
        wrapper
            .args(["--exact", "cli::inherited_stdin_helper"])
            .env("MDEDIT_TEST_INHERITED_STDIN", folder);
        let prompt = "x".repeat(1024 * 1024);
        let result = run_command(
            Cli::Codex,
            &executable,
            wrapper,
            &prompt,
            &job,
            &|_| {},
            &mut |_| 0,
        );
        let _ = finished.send(
            result
                .map(|(status, _)| status.success())
                .map_err(|e| e.message),
        );
    });
    let finished = done.recv_timeout(Duration::from_secs(4));
    let read = std::fs::read(dir.join("reader"));
    std::fs::write(dir.join("stop"), b"stop").unwrap();
    worker.join().unwrap();
    let until = std::time::Instant::now() + Duration::from_secs(2);
    while !dir.join("exited").exists() && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    if dir.join("exited").exists() {
        for name in ["exited", "stop", "reader"] {
            let _ = std::fs::remove_file(dir.join(name));
        }
        let _ = std::fs::remove_dir(dir);
    }
    assert_eq!(read.unwrap(), b"x");
    assert!(matches!(finished, Ok(Ok(true))), "{finished:?}");
    assert!(!sent.load(Ordering::Acquire));
}
