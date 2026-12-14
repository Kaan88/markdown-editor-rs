//! Own the lifetime of children across wrappers and any processes they start.

use std::io;
use std::process::{Child, Command};

#[cfg(windows)]
pub(crate) struct Tree(
    std::os::windows::io::OwnedHandle,
    std::sync::Mutex<Option<Vec<std::os::windows::io::OwnedHandle>>>,
);

#[cfg(unix)]
pub(crate) struct Tree(Option<i32>);

impl Tree {
    /// An editor-owned Unix engine puts all its providers in its process group. A standalone
    /// engine can still give its individual providers their own groups.
    #[cfg(unix)]
    pub(crate) fn spawn(command: &mut Command, engine: bool) -> io::Result<(Child, Self)> {
        use std::os::unix::process::CommandExt;
        let supervised = !engine && std::env::var_os("MDEDIT_AI_OWN_GROUP").is_some();
        if !supervised {
            command.process_group(0);
        }
        if engine {
            command.env("MDEDIT_AI_OWN_GROUP", "1");
        }
        let child = command.spawn()?;
        let group = if supervised {
            None
        } else {
            i32::try_from(child.id()).ok()
        };
        Ok((child, Self(group)))
    }

    #[cfg(windows)]
    pub(crate) fn spawn(command: &mut Command, engine: bool) -> io::Result<(Child, Self)> {
        use std::os::windows::{
            io::{AsRawHandle, FromRawHandle},
            process::CommandExt,
        };
        use windows_sys::Win32::System::{
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                SetInformationJobObject,
            },
            Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED},
        };
        // SAFETY: null arguments create an unnamed job with the default security descriptor.
        let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: this successful CreateJobObjectW returned a uniquely owned handle.
        let tree = Self(
            unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(job) },
            std::sync::Mutex::new(None),
        );
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        // The editor owns the outer job. A provider exiting normally may have opened a
        // login window, so dropping its inner job must leave that window running.
        if engine {
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        }
        // SAFETY: the job is live and the info pointer points to a complete value.
        if unsafe {
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                size_of_val(&info) as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let mut child = command
            .creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED)
            .spawn()?;
        // SAFETY: both handles are live. The child has not run, so it cannot have spawned outside
        // this job before assignment. Neither the parent job nor this job allows breakaway.
        let ready = if unsafe { AssignProcessToJobObject(job, child.as_raw_handle()) } == 0 {
            Err(io::Error::last_os_error())
        } else {
            resume(child.id())
        };
        if let Err(e) = ready {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
        Ok((child, tree))
    }

    /// Signal the processes in this job or group.
    fn terminate(&self) -> io::Result<()> {
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::System::JobObjects::TerminateJobObject;
            let mut members = self.1.lock().unwrap_or_else(|e| e.into_inner());
            if members.is_none() {
                *members = Some(self.members()?);
            }
            // SAFETY: the owned handle is live throughout the call.
            if unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) } == 0 && self.active()? {
                return Err(io::Error::last_os_error());
            }
        }
        #[cfg(unix)]
        if let Some(group) = self.0 {
            // SAFETY: a negative, nonzero pid addresses that group only.
            if unsafe { libc::kill(-group, libc::SIGKILL) } != 0 {
                let err = io::Error::last_os_error();
                if err.raw_os_error() == Some(libc::ESRCH) {
                    return Ok(());
                }
                return Err(err);
            }
        }
        Ok(())
    }

    #[cfg(windows)]
    fn members(&self) -> io::Result<Vec<std::os::windows::io::OwnedHandle>> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::{
            Foundation::ERROR_MORE_DATA,
            System::{
                JobObjects::{
                    IsProcessInJob, JobObjectBasicProcessIdList, QueryInformationJobObject,
                },
                Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE},
            },
        };
        let job = self.0.as_raw_handle();
        let header = size_of::<[u32; 2]>().div_ceil(size_of::<usize>());
        let mut slots = vec![0usize; header + 16];
        loop {
            let len = u32::try_from(size_of_val(slots.as_slice())).map_err(io::Error::other)?;
            // SAFETY: slots is aligned for the header and the pointer-sized IDs in the result.
            let ok = unsafe {
                QueryInformationJobObject(
                    job,
                    JobObjectBasicProcessIdList,
                    slots.as_mut_ptr().cast(),
                    len,
                    std::ptr::null_mut(),
                )
            };
            if ok != 0 {
                break;
            }
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_MORE_DATA as i32) {
                return Err(error);
            }
            slots.resize(
                slots
                    .len()
                    .checked_mul(2)
                    .ok_or_else(|| io::Error::other("the job has too many processes"))?,
                0,
            );
        }
        Ok(slots[header..]
            .iter()
            .copied()
            .filter_map(|id| {
                let pid = u32::try_from(id).ok().filter(|&n| n != 0)?;
                // SAFETY: a non-null OpenProcess result is a newly owned handle.
                let process = unsafe {
                    let raw = OpenProcess(
                        PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                        0,
                        pid,
                    );
                    if raw.is_null() {
                        return None;
                    }
                    OwnedHandle::from_raw_handle(raw)
                };
                let mut member = 0;
                // SAFETY: both handles and the writable result remain valid.
                let ok = unsafe { IsProcessInJob(process.as_raw_handle(), job, &mut member) };
                (ok != 0 && member != 0).then_some(process)
            })
            .collect())
    }

    #[cfg(windows)]
    fn wait_members(&self, until: std::time::Instant) -> io::Result<()> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{
            Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
            System::Threading::WaitForSingleObject,
        };
        let members = self.1.lock().unwrap_or_else(|e| e.into_inner());
        for process in members.iter().flatten() {
            let remaining = until.saturating_duration_since(std::time::Instant::now());
            // SAFETY: the process handle is owned by the job's shutdown path.
            match unsafe {
                WaitForSingleObject(process.as_raw_handle(), remaining.as_millis() as u32)
            } {
                WAIT_OBJECT_0 => {}
                WAIT_TIMEOUT => return Err(io::ErrorKind::TimedOut.into()),
                _ => return Err(io::Error::last_os_error()),
            }
        }
        Ok(())
    }

    #[cfg(windows)]
    pub(crate) fn active(&self) -> io::Result<bool> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::{
            JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JobObjectBasicAccountingInformation,
            QueryInformationJobObject,
        };
        let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: the job and writable output structure remain valid for the call.
        if unsafe {
            QueryInformationJobObject(
                self.0.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&raw mut info).cast(),
                size_of_val(&info) as u32,
                std::ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(info.ActiveProcesses != 0)
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    fn active(&self) -> io::Result<bool> {
        let Some(group) = self.0 else {
            return Ok(false);
        };
        // SAFETY: signal zero queries the process group without signalling it.
        if unsafe { libc::kill(-group, 0) } != 0 {
            let e = io::Error::last_os_error();
            if e.raw_os_error() == Some(libc::ESRCH) {
                return Ok(false);
            }
            return Err(e);
        }
        #[cfg(target_os = "linux")]
        {
            // A container's init may keep zombies indefinitely. They hold no sockets, memory
            // or executing threads, so must not keep AI in "turning off".
            for entry in std::fs::read_dir("/proc")?.flatten() {
                if !entry
                    .file_name()
                    .as_encoded_bytes()
                    .iter()
                    .all(u8::is_ascii_digit)
                {
                    continue;
                }
                let Ok(stat) = std::fs::read_to_string(entry.path().join("stat")) else {
                    continue;
                };
                let Some((_, info)) = stat.rsplit_once(')') else {
                    continue;
                };
                let mut fields = info.split_ascii_whitespace();
                let state = fields.next();
                let pgid = fields.nth(1).and_then(|s| s.parse::<i32>().ok());
                if pgid == Some(group) && !matches!(state, Some("Z" | "X")) {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        #[cfg(not(target_os = "linux"))]
        {
            Ok(true)
        }
    }

    /// Observe the leader without releasing the Unix PID that names its group.
    pub(crate) fn leader_exited(child: &mut Child) -> io::Result<bool> {
        #[cfg(windows)]
        return child.try_wait().map(|status| status.is_some());
        #[cfg(unix)]
        {
            // SAFETY: waitid writes to this initialized siginfo. WNOWAIT leaves the
            // child waitable so the group ID cannot be reused before the final signal.
            let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
            loop {
                let result = unsafe {
                    libc::waitid(
                        libc::P_PID,
                        child.id() as libc::id_t,
                        &mut info,
                        libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
                    )
                };
                if result == 0 {
                    // SAFETY: si_pid is the waitid result, zero when no child exited.
                    return Ok(unsafe { info.si_pid() } != 0);
                }
                let error = io::Error::last_os_error();
                if error.kind() != io::ErrorKind::Interrupted {
                    return Err(error);
                }
            }
        }
    }

    /// The sole reaper signals before releasing the leader's PID, then waits within a deadline.
    pub(crate) fn end(&self, child: &mut Child) -> io::Result<std::process::ExitStatus> {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let retry = || {
            if std::time::Instant::now() >= until {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            true
        };
        let terminated = self.terminate();
        let _ = child.kill();
        #[cfg(target_os = "macos")]
        let terminated = if let Some(group) = self.0 {
            // Both SIGKILL and a signal-zero probe can see no signalable members before
            // the last descendant reaches SZOMB. Verify while we still hold the leader PID.
            confirm_mac_group_exit(terminated, || mac_group_has_ended(group), retry)
        } else {
            terminated
        };
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if !retry() {
                terminated?;
                return Err(io::ErrorKind::TimedOut.into());
            }
        };
        terminated?;
        #[cfg(windows)]
        self.wait_members(until)?;
        // No further group signal can be sent once the leader is reaped.
        #[cfg(not(target_os = "macos"))]
        while self.active()? {
            if !retry() {
                return Err(io::ErrorKind::TimedOut.into());
            }
        }
        Ok(status)
    }
}

/// Darwin's killpg1 skips members that proc_find can no longer look up. This can
/// happen before proc_exit marks them as zombies, so the first check can be too early.
/// Keep a permission error unless a later check confirms the whole group exited.
#[cfg(any(target_os = "macos", test))]
fn confirm_mac_group_exit(
    signalled: io::Result<()>,
    mut ended: impl FnMut() -> bool,
    mut retry: impl FnMut() -> bool,
) -> io::Result<()> {
    let denied = match signalled {
        Ok(()) => None,
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => Some(e),
        Err(e) => return Err(e),
    };
    while !ended() {
        if !retry() {
            return Err(denied.unwrap_or_else(|| io::ErrorKind::TimedOut.into()));
        }
    }
    Ok(())
}

/// Verify that every member has left the group or finished exiting.
#[cfg(target_os = "macos")]
fn mac_group_has_ended(group: libc::pid_t) -> bool {
    // SAFETY: a null buffer asks libproc for the number of slots to allocate.
    let slots = unsafe { libc::proc_listpgrppids(group, std::ptr::null_mut(), 0) };
    if slots <= 0 {
        return false;
    }
    let slots = slots as usize;
    let Ok(bytes) = i32::try_from(slots.saturating_mul(size_of::<libc::pid_t>())) else {
        return false;
    };
    let mut pids = vec![0; slots];
    // SAFETY: errno is local to this thread and pids is writable for bytes. Libproc
    // returns zero for both an empty group and a syscall failure that sets errno.
    let (count, failed) = unsafe {
        let errno = libc::__error();
        *errno = 0;
        let count = libc::proc_listpgrppids(group, pids.as_mut_ptr().cast(), bytes);
        (count, count == 0 && *errno != 0)
    };
    let Ok(count) = usize::try_from(count) else {
        return false;
    };
    if failed || count >= slots {
        return false; // The snapshot failed or might have been truncated.
    }
    pids[..count]
        .iter()
        .all(|&pid| match mac_process_info(pid) {
            Ok(info) => info.pbsi_pgid != group as u32 || info.pbsi_status == libc::SZOMB,
            Err(e) => e.raw_os_error() == Some(libc::ESRCH),
        })
}

#[cfg(target_os = "macos")]
fn mac_process_info(pid: libc::pid_t) -> io::Result<libc::proc_bsdshortinfo> {
    // SAFETY: libproc gets a writable struct of the specified size. Passing 1
    // includes zombies and processes that are still in the kernel's exit path.
    let mut info: libc::proc_bsdshortinfo = unsafe { std::mem::zeroed() };
    let size = size_of::<libc::proc_bsdshortinfo>() as i32;
    let read = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDT_SHORTBSDINFO,
            1,
            (&raw mut info).cast(),
            size,
        )
    };
    if read == size {
        Ok(info)
    } else if read == 0 {
        Err(io::Error::last_os_error())
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}

#[cfg(windows)]
fn resume(pid: u32) -> io::Result<()> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First,
                Thread32Next,
            },
            Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME},
        },
    };
    // SAFETY: the system takes a snapshot, returning an owned handle or INVALID_HANDLE_VALUE.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: checked the snapshot handle above.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot) };
    let mut entry = THREADENTRY32 {
        dwSize: size_of::<THREADENTRY32>() as u32,
        ..Default::default()
    };
    // SAFETY: the handle and output buffer are live for each call.
    let mut next = unsafe { Thread32First(snapshot.as_raw_handle(), &mut entry) };
    while next != 0 {
        if entry.th32OwnerProcessID == pid {
            // SAFETY: the thread belongs to the still-suspended child just created.
            let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
            if thread.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: the new handle is owned and stays valid for ResumeThread.
            let thread = unsafe { OwnedHandle::from_raw_handle(thread) };
            return match unsafe { ResumeThread(thread.as_raw_handle()) } {
                u32::MAX => Err(io::Error::last_os_error()),
                _ => Ok(()),
            };
        }
        entry.dwSize = size_of::<THREADENTRY32>() as u32;
        // SAFETY: unchanged initialized snapshot and output buffer.
        next = unsafe { Thread32Next(snapshot.as_raw_handle(), &mut entry) };
    }
    Err(io::Error::other(
        "The suspended process has no primary thread.",
    ))
}

#[cfg(test)]
#[test]
fn stopping_a_wrapper_confirms_its_descendant_is_gone() {
    use std::io::BufRead;
    use std::process::Stdio;

    #[cfg(windows)]
    let mut command = {
        let mut command = Command::new("powershell.exe");
        command.args(["-NoProfile", "-NonInteractive", "-Command",
            "$p = Start-Process powershell.exe -WindowStyle Hidden -PassThru -ArgumentList '-NoProfile','-Command','Start-Sleep 90'; Write-Output $p.Id; Wait-Process -Id $p.Id"]);
        command
    };
    #[cfg(unix)]
    let mut command = {
        let mut command = Command::new("sh");
        command.args(["-c", "sleep 90 & echo $!; wait"]);
        command
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let (mut wrapper, tree) = Tree::spawn(&mut command, true).expect("start a supervised wrapper");
    let read = std::io::BufReader::new(wrapper.stdout.take().unwrap());
    let (send, next) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let pid = read
            .lines()
            .next()
            .and_then(Result::ok)
            .and_then(|n| n.trim().parse::<u32>().ok());
        let _ = send.send(pid);
    });
    let Some(pid) = next
        .recv_timeout(std::time::Duration::from_secs(10))
        .ok()
        .flatten()
    else {
        let _ = tree.end(&mut wrapper);
        panic!("the wrapper did not publish its child's PID");
    };
    reader.join().unwrap();

    #[cfg(windows)]
    {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::{
            Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
            System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
        };
        // SAFETY: OpenProcess returns an owned process handle on success.
        let child = unsafe {
            let raw = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            assert!(!raw.is_null());
            OwnedHandle::from_raw_handle(raw)
        };
        // SAFETY: child stays open for both waits.
        assert_eq!(
            unsafe { WaitForSingleObject(child.as_raw_handle(), 0) },
            WAIT_TIMEOUT
        );
        tree.end(&mut wrapper).unwrap();
        assert_eq!(
            unsafe { WaitForSingleObject(child.as_raw_handle(), 0) },
            WAIT_OBJECT_0
        );
    }
    #[cfg(unix)]
    {
        // SAFETY: signal zero just probes the child reported by the supervised wrapper.
        assert_eq!(unsafe { libc::kill(pid as i32, 0) }, 0);
        tree.end(&mut wrapper).unwrap();
        assert!(wrapper.try_wait().unwrap().is_some());
        #[cfg(not(target_os = "macos"))]
        assert!(!tree.active().unwrap());
        #[cfg(target_os = "macos")]
        match mac_process_info(pid as i32) {
            Ok(info) => assert_eq!(info.pbsi_status, libc::SZOMB),
            Err(e) => assert_eq!(e.raw_os_error(), Some(libc::ESRCH)),
        }
    }
}

#[cfg(test)]
#[test]
fn darwin_permission_denied_waits_for_the_descendants_exit() {
    let mut observations = [false, true].into_iter();
    confirm_mac_group_exit(
        Err(io::ErrorKind::PermissionDenied.into()),
        || observations.next().unwrap(),
        || true,
    )
    .unwrap();
    assert!(observations.next().is_none());

    let denied = confirm_mac_group_exit(
        Err(io::ErrorKind::PermissionDenied.into()),
        || false,
        || false,
    )
    .unwrap_err();
    assert_eq!(denied.kind(), io::ErrorKind::PermissionDenied);
}

#[cfg(all(test, unix))]
#[test]
fn checking_exit_keeps_the_group_leader_waitable() {
    let (mut child, tree) = Tree::spawn(Command::new("sh").args(["-c", "exit 0"]), true).unwrap();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !Tree::leader_exited(&mut child).unwrap() {
        assert!(std::time::Instant::now() < until);
        std::thread::yield_now();
    }
    // SAFETY: signal zero probes the still-waitable leader without signalling it.
    assert_eq!(unsafe { libc::kill(child.id() as i32, 0) }, 0);
    assert!(tree.end(&mut child).unwrap().success());
}
