//! Wait for the viewer lifetime without sending it periodic requests.
use std::path::{Path, PathBuf};

pub(crate) fn settings() -> Option<PathBuf> {
    std::env::var_os("MD_SISTER_MDVIEW_SETTINGS")
        .map(PathBuf::from)
        .or_else(|| mdshared_app::settings::default_settings_path("mdview"))
}

fn endpoint_dirs(settings: &Path) -> impl Iterator<Item = PathBuf> {
    let parent = settings
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let folder = mdshared_app::paths::comparable(parent);
    let hash = mdshared_app::update::sha256_hex(folder.as_os_str().as_encoded_bytes());
    let name = format!("mdshared-instance-v2-{hash}");
    std::iter::once(parent.join("instance-v2"))
        .chain(runtime_dirs().into_iter().map(move |dir| dir.join(&name)))
}

#[cfg(windows)]
fn runtime_dirs() -> Vec<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|p| PathBuf::from(p).join("mdshared-instance-v2"))
        .into_iter()
        .collect()
}

#[cfg(target_os = "linux")]
fn runtime_dirs() -> Vec<PathBuf> {
    // SAFETY: geteuid takes no arguments and cannot access Rust memory.
    let uid = unsafe { libc::geteuid() };
    vec![
        format!("/run/user/{uid}").into(),
        format!("/tmp/mdshared-runtime-{uid}").into(),
    ]
}

#[cfg(target_os = "macos")]
fn runtime_dirs() -> Vec<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let mut path = vec![0; libc::PATH_MAX as usize];
    // SAFETY: path has space for the result and its terminating NUL.
    let len = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_TEMP_DIR,
            path.as_mut_ptr().cast(),
            path.len(),
        )
    };
    if !(2..=path.len()).contains(&len) {
        return Vec::new();
    }
    path.truncate(len - 1);
    vec![std::ffi::OsString::from_vec(path).into()]
}

fn records(settings: &Path) -> impl Iterator<Item = PathBuf> {
    endpoint_dirs(settings).flat_map(|dir| {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .take(128)
            .filter_map(Result::ok)
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .is_some_and(|n| n.starts_with("instance.port."))
            })
            .map(|e| e.path())
    })
}

pub(crate) type Wait = Box<dyn FnOnce() -> bool + Send>;

#[cfg(unix)]
pub(crate) fn observe(settings: &Path) -> Option<Wait> {
    // The pinned registration keeps an exclusive lock on this descriptor for the listener's
    // lifetime. Waiting for a shared lock neither opens a socket nor wakes the viewer.
    let mut held = records(settings).filter_map(|record| {
        let suffix = record
            .file_name()?
            .to_str()?
            .strip_prefix("instance.port")?;
        let path = record.with_file_name(format!("instance.lock{suffix}"));
        held_lock(&path)
    });
    let file = held
        .next()
        .or_else(|| held_lock(&settings.with_file_name("instance.lock")))?;
    if held.next().is_some() {
        return None;
    }
    Some(Box::new(move || file.lock_shared().is_ok()))
}

#[cfg(unix)]
fn held_lock(path: &Path) -> Option<std::fs::File> {
    let (file, _) = crate::library_pane::open_regular(path).ok()?;
    matches!(
        file.try_lock_shared(),
        Err(std::fs::TryLockError::WouldBlock)
    )
    .then_some(file)
}

#[cfg(windows)]
pub(crate) fn observe(settings: &Path) -> Option<Wait> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Foundation::WAIT_OBJECT_0,
        System::Threading::{
            INFINITE, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
            QueryFullProcessImageNameW, WaitForSingleObject,
        },
    };
    let mut pids = records(settings)
        .filter_map(|record| {
            let bytes = crate::library_pane::read_regular_own_path(&record, 34).ok()?;
            (bytes.len() == 34).then(|| u16::from_be_bytes([bytes[0], bytes[1]]))
        })
        .chain(
            std::iter::once_with(|| {
                crate::library_pane::read_regular_own_path(
                    &settings.with_file_name("instance.port"),
                    16,
                )
                .ok()
                .and_then(|bytes| std::str::from_utf8(&bytes).ok()?.trim().parse().ok())
            })
            .flatten(),
        )
        .filter_map(listener_pid)
        .filter_map(|pid| {
            // SAFETY: OpenProcess returns a new owned handle or null.
            let raw = unsafe {
                OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                    0,
                    pid,
                )
            };
            if raw.is_null() {
                return None;
            }
            // SAFETY: raw is the newly owned process handle.
            let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
            let mut path = vec![0u16; 32768];
            let mut len = path.len() as u32;
            // SAFETY: the handle and writable UTF-16 buffer are live.
            if unsafe { QueryFullProcessImageNameW(raw, 0, path.as_mut_ptr(), &mut len) } == 0 {
                return None;
            }
            let exe = PathBuf::from(String::from_utf16_lossy(&path[..len as usize]));
            let viewer = mdshared_app::sister::find("mdview");
            (exe.file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("mdview.exe"))
                || viewer.is_some_and(|p| mdshared_app::paths::same_path(&p, &exe)))
            .then_some((pid, handle))
        });
    let (pid, handle) = pids.next()?;
    if pids.any(|(other, _)| other != pid) {
        return None;
    }
    // SAFETY: the closure owns the process handle throughout the wait.
    Some(Box::new(move || unsafe {
        WaitForSingleObject(handle.as_raw_handle(), INFINITE) == WAIT_OBJECT_0
    }))
}

#[cfg(windows)]
fn listener_pid(port: u16) -> Option<u32> {
    use windows_sys::Win32::{
        Foundation::{ERROR_INSUFFICIENT_BUFFER, FreeLibrary, HMODULE, NO_ERROR},
        NetworkManagement::IpHelper::{
            MIB_TCPROW_OWNER_PID, TCP_TABLE_CLASS, TCP_TABLE_OWNER_PID_LISTENER,
        },
        Networking::WinSock::AF_INET,
        System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    };
    struct Module(HMODULE);

    impl Drop for Module {
        fn drop(&mut self) {
            // SAFETY: this releases the successful LoadLibraryExW call below exactly once.
            unsafe { FreeLibrary(self.0) };
        }
    }

    // Looking up the listener is the only user of IP Helper. Keep it off the launch path.
    // SAFETY: the constant is NUL-terminated and the search is restricted to System32.
    let module = unsafe {
        LoadLibraryExW(
            windows_sys::w!("iphlpapi.dll"),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    };
    if module.is_null() {
        return None;
    }
    let module = Module(module);
    // SAFETY: module is loaded and the symbol name is NUL-terminated.
    let address = unsafe { GetProcAddress(module.0, c"GetExtendedTcpTable".as_ptr().cast()) }?;
    type GetTable = unsafe extern "system" fn(
        *mut std::ffi::c_void,
        *mut u32,
        i32,
        u32,
        TCP_TABLE_CLASS,
        u32,
    ) -> u32;
    // SAFETY: the named System32 entry point has this signature, and module outlives each call.
    let get_table: GetTable = unsafe { std::mem::transmute(address) };
    let mut bytes = 0;
    let family = u32::from(AF_INET);
    let class = TCP_TABLE_OWNER_PID_LISTENER;
    // SAFETY: null buffer queries the required size.
    if unsafe { get_table(std::ptr::null_mut(), &mut bytes, 0, family, class, 0) }
        != ERROR_INSUFFICIENT_BUFFER
    {
        return None;
    }
    for _ in 0..3 {
        if !(4..=8 * 1024 * 1024).contains(&bytes) {
            return None;
        }
        let mut data = vec![0u32; (bytes as usize).div_ceil(4)];
        // SAFETY: data is aligned and has at least bytes writable bytes.
        match unsafe { get_table(data.as_mut_ptr().cast(), &mut bytes, 0, family, class, 0) } {
            ERROR_INSUFFICIENT_BUFFER => continue,
            NO_ERROR => {
                let size = size_of::<MIB_TCPROW_OWNER_PID>() / size_of::<u32>();
                let rows = data.get(1..)?.chunks_exact(size).take(data[0] as usize);
                for row in rows {
                    // SAFETY: the table rows are initialized C structs of u32 fields.
                    let row = unsafe { row.as_ptr().cast::<MIB_TCPROW_OWNER_PID>().read() };
                    if row.dwLocalAddr == u32::from_ne_bytes([127, 0, 0, 1])
                        && u16::from_be(row.dwLocalPort as u16) == port
                    {
                        return Some(row.dwOwningPid);
                    }
                }
                return None;
            }
            _ => return None,
        }
    }
    None
}

#[cfg(all(windows, test))]
#[test]
fn windows_registry_finds_the_owner_of_the_exact_loopback_listener() {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    assert_eq!(listener_pid(port), Some(std::process::id()));
    drop(listener);
    assert_eq!(listener_pid(0), None);
}

#[cfg(all(unix, test))]
#[test]
fn viewer_lifetime_lock_signals_without_a_socket() {
    let dir = std::env::temp_dir().join(format!("mdedit-viewer-lock-{}", std::process::id()));
    let registry = dir.join("instance-v2");
    std::fs::create_dir_all(&registry).unwrap();
    let lock = registry.join("instance.lock.test");
    let record = registry.join("instance.port.test");
    let file = std::fs::File::create(lock).unwrap();
    file.lock().unwrap();
    std::fs::write(record, [0; 34]).unwrap();
    let wait = observe(&dir.join("settings.ini")).unwrap();
    let (ended, end) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || ended.send(wait()).unwrap());
    assert!(
        end.recv_timeout(std::time::Duration::from_millis(150))
            .is_err()
    );
    drop(file);
    assert!(end.recv_timeout(std::time::Duration::from_secs(5)).unwrap());
    thread.join().unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}
