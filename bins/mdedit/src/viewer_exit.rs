//! Wait for the viewer lifetime without sending it periodic requests.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};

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
    std::iter::once(parent.join("instance-v2")).chain(
        runtime_dirs()
            .into_iter()
            .filter(|dir| {
                #[cfg(unix)]
                return dir
                    .symlink_metadata()
                    .is_ok_and(|meta| private(&meta, true));
                #[cfg(windows)]
                {
                    let _ = dir;
                    true
                }
            })
            .map(move |dir| dir.join(&name)),
    )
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

#[cfg(windows)]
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

type Callback = dyn Fn() + Send + Sync;

pub(crate) struct Wait {
    endpoint: String,
    wait: Box<dyn FnOnce() -> bool + Send>,
}

type Observers = Mutex<HashMap<String, Vec<Weak<Callback>>>>;

impl Wait {
    pub(crate) fn new(endpoint: String, wait: impl FnOnce() -> bool + Send + 'static) -> Self {
        Self {
            endpoint,
            wait: Box::new(wait),
        }
    }

    /// One operating-system wait per registration. Subscriptions hold the callback, and
    /// unlinking drops it even when the viewer keeps running all day.
    pub(crate) fn subscribe(self, callback: &Arc<Callback>) -> bool {
        static WAITING: OnceLock<Observers> = OnceLock::new();
        let waiting = WAITING.get_or_init(Observers::default);
        let mut jobs = waiting.lock().unwrap();
        if let Some(subscribers) = jobs.get_mut(&self.endpoint) {
            subscribers.retain(|s| s.strong_count() != 0);
            subscribers.push(Arc::downgrade(callback));
            return true;
        }
        jobs.insert(self.endpoint.clone(), vec![Arc::downgrade(callback)]);
        let endpoint = self.endpoint.clone();
        let launched = std::thread::Builder::new()
            .name("viewer-exit".into())
            .spawn(move || {
                let exited = (self.wait)();
                let callbacks = waiting
                    .lock()
                    .unwrap()
                    .remove(&endpoint)
                    .unwrap_or_default();
                if exited {
                    for callback in callbacks.into_iter().filter_map(|c| c.upgrade()) {
                        callback();
                    }
                }
            });
        if launched.is_err() {
            jobs.remove(&self.endpoint);
        }
        launched.is_ok()
    }
}

#[cfg(unix)]
pub(crate) fn observe(settings: &Path) -> Option<Wait> {
    let scope = host_scope()?;
    // Match the pinned toolkit's private endpoint order and namespace. Foreign registrations
    // in synchronized settings and legacy decimal records cannot witness authenticated delivery.
    let mut endpoints = endpoint_dirs(settings).filter_map(|dir| {
        let m = dir.symlink_metadata().ok()?;
        if !private(&m, true) {
            return None;
        }
        let lock = dir.join(format!("instance.lock.{scope}"));
        let file = held_lock(&lock)?;
        let record = dir.join(format!("instance.port.{scope}"));
        Some((file, record, dir))
    });
    let (file, record, dir) = endpoints.next()?;
    if endpoints.next().is_some() {
        return None;
    }
    let (gate, meta) =
        crate::library_pane::open_regular_own(&dir.join(format!("publishing.lock.{scope}")))
            .ok()?;
    if !private(&meta, false) || gate.try_lock_shared().is_err() {
        return None;
    }
    let (mut port, meta) = crate::library_pane::open_regular_own(&record).ok()?;
    if !private(&meta, false) || meta.len() != 34 {
        return None;
    }
    use std::io::Read;
    let mut bytes = [0; 34];
    port.read_exact(&mut bytes).ok()?;
    if bytes[..2] == [0, 0] {
        return None;
    }
    let id = crate::docs::file_identity(&file).ok()?;
    let current = held_lock(&dir.join(format!("instance.lock.{scope}")))?;
    if crate::docs::file_identity(&current).ok()? != id {
        return None;
    }
    let key = format!("{id:?}-{}", mdshared_app::update::sha256_hex(&bytes));
    Some(Wait::new(key, move || file.lock_shared().is_ok()))
}

#[cfg(unix)]
fn private(meta: &std::fs::Metadata, directory: bool) -> bool {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: geteuid takes no arguments and returns the effective UID of this process.
    let owner = unsafe { libc::geteuid() };
    meta.uid() == owner
        && if directory {
            meta.is_dir() && meta.mode() & 0o777 == 0o700
        } else {
            meta.is_file() && meta.mode() & 0o077 == 0
        }
}

#[cfg(unix)]
fn held_lock(path: &Path) -> Option<std::fs::File> {
    if !path
        .symlink_metadata()
        .is_ok_and(|meta| private(&meta, false))
    {
        return None;
    }
    let (file, meta) = crate::library_pane::open_regular_own(path).ok()?;
    (private(&meta, false)
        && matches!(
            file.try_lock_shared(),
            Err(std::fs::TryLockError::WouldBlock)
        ))
    .then_some(file)
}

// Mirrors single/private_unix.rs at the pinned toolkit revision.
#[cfg(unix)]
fn host_scope() -> Option<String> {
    let host = system_id().or_else(|| {
        let mut name = [0; 256];
        // SAFETY: name is writable for the length passed to gethostname.
        if unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len()) } != 0 {
            return None;
        }
        let name = name.split(|&c| c == 0).next()?;
        (!name.is_empty()).then(|| mdshared_app::update::sha256_hex(&[b"hostname:", name].concat()))
    })?;
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(ns) = std::fs::metadata("/proc/self/ns/net") {
            return Some(format!("{host}.{}", ns.ino()));
        }
    }
    Some(host)
}

#[cfg(target_os = "linux")]
fn system_id() -> Option<String> {
    let id = ["/etc/machine-id", "/var/lib/dbus/machine-id"]
        .into_iter()
        .find_map(|path| {
            let id = crate::library_pane::read_regular_bounded(Path::new(path), 128).ok()?;
            let id = id.trim_ascii();
            (id.len() == 32
                && id.iter().all(u8::is_ascii_hexdigit)
                && id.iter().any(|&b| b != b'0'))
            .then(|| id.to_ascii_lowercase())
        })?;
    Some(mdshared_app::update::sha256_hex(
        &[b"machine:", id.as_slice()].concat(),
    ))
}

#[cfg(target_os = "macos")]
fn system_id() -> Option<String> {
    static HOST: OnceLock<String> = OnceLock::new();
    if let Some(id) = HOST.get() {
        return Some(id.clone());
    }
    let mut id = [0u8; 16];
    let timeout = libc::timespec {
        tv_sec: 0,
        tv_nsec: 100_000_000,
    };
    // SAFETY: gethostuuid writes a 16-byte UUID and reads the live timeout.
    if unsafe { libc::gethostuuid(id.as_mut_ptr(), &timeout) } != 0 || id == [0; 16] {
        return None;
    }
    Some(
        HOST.get_or_init(|| mdshared_app::update::sha256_hex(&[b"uuid:", id.as_slice()].concat()))
            .clone(),
    )
}

#[cfg(windows)]
pub(crate) fn observe(settings: &Path) -> Option<Wait> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Foundation::WAIT_OBJECT_0,
        System::Threading::{
            GetProcessTimes, INFINITE, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, WaitForSingleObject,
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
    let (mut birth, mut exit, mut kernel, mut user) = (
        Default::default(),
        Default::default(),
        Default::default(),
        Default::default(),
    );
    // SAFETY: the handle is live and all four output FILETIMEs are writable.
    if unsafe {
        GetProcessTimes(
            handle.as_raw_handle(),
            &mut birth,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    } == 0
    {
        return None;
    }
    let key = format!("{pid}-{}-{}", birth.dwHighDateTime, birth.dwLowDateTime);
    // SAFETY: the closure owns the process handle throughout the wait.
    Some(Wait::new(key, move || unsafe {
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
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let scope = host_scope().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let registry = dir.path().join("instance-v2");
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&registry)
        .unwrap();
    let register = |scope: &str| {
        std::fs::File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(registry.join(format!("publishing.lock.{scope}")))
            .unwrap();
        let file = std::fs::File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(registry.join(format!("instance.lock.{scope}")))
            .unwrap();
        file.lock().unwrap();
        let record = std::fs::File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(registry.join(format!("instance.port.{scope}")))
            .unwrap();
        use std::io::Write;
        (&record).write_all(&[9; 34]).unwrap();
        file
    };
    let foreign = register("another-host");
    let settings = dir.path().join("settings.ini");
    assert!(observe(&settings).is_none());
    let local = register(&scope);
    let wait = observe(&settings).unwrap();
    let (ended, end) = std::sync::mpsc::channel();
    let callback: Arc<Callback> = Arc::new(move || ended.send(()).unwrap());
    assert!(wait.subscribe(&callback));
    assert!(
        end.recv_timeout(std::time::Duration::from_millis(150))
            .is_err()
    );
    drop(local);
    assert!(end.recv_timeout(std::time::Duration::from_secs(5)).is_ok());
    drop(foreign);
}

#[cfg(test)]
#[test]
fn relinking_reuses_one_exit_wait_and_drops_the_old_subscription() {
    let (exited, wait) = std::sync::mpsc::channel();
    let (called, heard) = std::sync::mpsc::channel();
    let old = called.clone();
    let first: Arc<Callback> = Arc::new(move || old.send(1).unwrap());
    let next: Arc<Callback> = Arc::new(move || called.send(2).unwrap());
    assert!(Wait::new("shared-exit-test".into(), move || wait.recv().is_ok()).subscribe(&first));
    drop(first);
    let (second, unexpected) = std::sync::mpsc::channel();
    assert!(
        Wait::new("shared-exit-test".into(), move || {
            let _ = second.send(());
            false
        })
        .subscribe(&next)
    );
    assert!(
        unexpected
            .recv_timeout(std::time::Duration::from_secs(2))
            .is_err(),
        "a second operating-system wait started"
    );
    exited.send(()).unwrap();
    assert_eq!(
        heard
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap(),
        2
    );
    assert!(heard.try_recv().is_err());
}
