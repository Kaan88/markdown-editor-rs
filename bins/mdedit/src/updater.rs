//! Updating mdedit in place: `mdshared_app::updater` with this application's name and manifest,
//! and `mdshared_fetch` as the transport. The mechanism, the threads, the messages and the bar
//! are the shared crates'; the viewer's `docs/UPDATE.md` describes the whole flow.

use mdshared_app::updater as shared;
use std::sync::OnceLock;
use std::time::Duration;

pub use shared::{
    Event, Files, Guarded, InstallError, NOT_INSTALLED, Stage, Updates, at_launch_label, check_due,
    unix_now,
};

/// mdedit as the updater knows it: the executable and, on Windows, the two programs beside it:
/// the engine for the preview pane's formulas and diagrams (`mdview-engine.exe`, built from the
/// shared toolkit at the revision mdedit pins) and the AI engine (`mdedit-ai.exe`). The installer's entry
/// is the one the `AppId` of `packaging/windows/mdedit.iss` names.
///
/// Windows reads `mdedit-update-2.txt`, the format-2 manifest that can list `mdedit-ai`;
/// `mdedit-update.txt` stays format 1 for the builds up to 1.0.6, which refuse any key they do not
/// know (tools/write-manifest.sh writes both). Elsewhere the AI engine is inside the AppImage or
/// the bundle, and the manifests read there are unchanged.
pub const APP: shared::App = shared::App {
    name: "mdedit",
    version: env!("CARGO_PKG_VERSION"),
    manifest_url: MANIFEST_URL,
    manifest_env: "MDEDIT_UPDATE_MANIFEST",
    engine: Some("mdview-engine"),
    extras: &["mdedit-ai"],
    // The installer's entry in Windows' list of installed apps (`AppId` in `mdedit.iss`).
    uninstall_key: Some(
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{C58A9AB1-8337-4056-9953-04E92C05F414}_is1",
    ),
};

/// The manifest this build reads (see [`APP`]).
pub const MANIFEST_URL: &str = if cfg!(windows) {
    "https://github.com/Kaan88/markdown-editor-rs/releases/latest/download/mdedit-update-2.txt"
} else {
    "https://github.com/Kaan88/markdown-editor-rs/releases/latest/download/mdedit-update.txt"
};

const USER_AGENT: &str = "mdedit";

/// The transport the application uses.
pub fn fetch(url: &str, max_bytes: usize, timeout: Duration) -> Result<Vec<u8>, String> {
    mdshared_fetch::fetch_file(USER_AGENT, url, max_bytes, timeout)
}

/// This process's executable, when this copy can update itself (not a cargo build's output).
pub fn installed_files() -> Option<Files> {
    shared::installed_files(&APP)
}

/// True when a program this copy ships beside its executable is not there: the preview pane's
/// engine or the AI engine. A copy that updated itself from 1.0.6 or earlier has no `mdedit-ai`,
/// since those builds read the format-1 manifest, which cannot list it.
pub fn missing_parts(files: &Files) -> bool {
    files
        .engine
        .iter()
        .chain(&files.extras)
        .any(|p| !p.exists())
}

/// The manifest of this very version, for a repair: the one in the release of its own tag, which
/// a newer release does not replace (`MDEDIT_UPDATE_MANIFEST` overrides it, as it does the look).
/// The latest release's manifest is of another version once a newer one is out, and a repair
/// takes nothing from that (audit 1 round 5).
pub fn repair_manifest_url() -> String {
    if let Ok(url) = std::env::var(APP.manifest_env) {
        return url;
    }
    let latest = APP.manifest_url();
    let name = latest.rsplit('/').next().unwrap_or_default();
    format!(
        "https://github.com/Kaan88/markdown-editor-rs/releases/download/v{}/{name}",
        APP.version
    )
}

/// This process's view of its installation, made once at launch ([`start_session`]) and kept: the
/// toolkit's [`Guarded`] session, which holds one lock per install and checks that the main
/// executable is still the one this process started from, beside the files it covers. Cloning it
/// keeps the identity captured at launch.
#[derive(Clone, Debug)]
pub struct Session {
    guarded: Guarded,
    files: Files,
}

impl Session {
    /// The files this session updates.
    pub fn files(&self) -> &Files {
        &self.files
    }
}

/// `None`: this copy cannot update itself (a cargo build). `Some(Err)`: it can, but the session
/// could not be opened (the installation is not what the updater expects).
type Opened = Option<Result<Session, InstallError>>;

static SESSION: OnceLock<Opened> = OnceLock::new();

fn open_session() -> Opened {
    let files = installed_files()?;
    Some(
        Guarded::new(APP, files.clone())
            .map(|guarded| Session { guarded, files })
            .map_err(|e| {
                eprintln!("mdedit: the updater cannot open its session: {e}");
                e
            }),
    )
}

/// Opens the session on the first call; the launch makes it, so the identity it checks is that of
/// the executable this process started from, not of one that replaced it later.
pub fn start_session() {
    session();
}

/// The session of this process, or `None` for a copy that cannot update itself.
pub fn session() -> Option<&'static Result<Session, InstallError>> {
    SESSION.get_or_init(open_session).as_ref()
}

/// The bar's Update: [`Guarded::spawn_install`] on its own thread. The session holds the
/// installation's lock through the swap, and a busy or changed installation is refused before
/// anything is downloaded. It records the version itself; `post` gets the typed result.
pub fn spawn_install(
    session: &Session,
    offer: shared::Offer,
    fetch: shared::FetchFn,
    post: impl FnOnce(Result<(), InstallError>) + Send + 'static,
) {
    session.guarded.spawn_install(offer, fetch, post);
}

/// Puts in place what is missing beside the executable (see [`missing_parts`]), from this
/// version's own manifest ([`repair_manifest_url`]). `Ok(true)` when something was put in place,
/// `Ok(false)` when nothing was missing, an update holds the installation, the installation
/// changed since launch or the release lists none of it; `Err` when a download, its hash or the
/// write failed: nothing is in place then, and the next start or look tries again.
///
/// The manifest is fetched before the toolkit takes the installation's lock (`Guarded` has no way
/// to take it earlier), so a repair under another copy's lock still fetches the manifest and
/// nothing else: no download, no write.
pub fn repair_with(session: &Session, fetch: shared::FetchFn) -> Result<bool, String> {
    if !missing_parts(&session.files) {
        return Ok(false);
    }
    let Some(platform) = mdshared_app::update::Platform::current() else {
        return Ok(false);
    };
    fetch(
        &repair_manifest_url(),
        mdshared_app::update::MAX_MANIFEST_BYTES,
        Duration::from_secs(30),
    )
    .and_then(|bytes| session.guarded.restore_engine(&bytes, platform, &fetch))
}

/// What the user is told when the toolkit refuses an installation, in the app's words; `None` for
/// any other failure (the bar's own message covers it, the log has the detail).
pub fn refusal_text(error: &InstallError) -> Option<&'static str> {
    match error {
        InstallError::Busy => Some(
            "Another copy of mdedit is installing an update. Wait for it to finish, then try again.",
        ),
        InstallError::InstallerRequired => Some(
            "mdedit cannot write its update lock here. Run the mdedit installer to update this copy.",
        ),
        InstallError::InstallationChanged => Some(
            "The installed mdedit was replaced while this window was open. Close it and open mdedit again, then check for updates.",
        ),
        // macOS, with the toolkit's `exchange-required` (D-317): the volume cannot swap the app
        // in one step, so the update stopped and the installed app is untouched.
        InstallError::Failed(why) if why.contains(EXCHANGE_REFUSED) => Some(
            "This disk cannot swap the new mdedit in as one step, so it was not updated and your mdedit is unchanged. Move mdedit to a Mac-formatted disk (such as the one macOS starts from) to update it.",
        ),
        _ => None,
    }
}

/// The words of the toolkit's error when `exchange-required` finds a volume that cannot exchange
/// bundles (`mdshared-app`'s `bundle/macos.rs`); the test below pins them to the same text.
const EXCHANGE_REFUSED: &str = "cannot exchange application bundles";

/// What [`spawn_look`] posts.
#[derive(Debug)]
pub enum Answer {
    /// The look for a newer version.
    Update(Event),
    /// The installation ended ([`spawn_install`]).
    Installed(Result<(), InstallError>),
    /// A repair ran ([`repair_with`]).
    Repaired(Result<bool, String>),
}

/// On its own thread: at launch (`launch`), clears what an earlier update left behind. When
/// `allow_repair` is set, restores missing companion programs and posts how that went.
/// then, when `look` says so, looks for a newer version (`Some(manual)`) and posts the answer.
/// `session` is `None` for a copy that cannot update itself: then only the look runs.
pub fn spawn_look(
    session: Option<Session>,
    launch: bool,
    allow_repair: bool,
    look: Option<bool>,
    post: impl Fn(Answer) + Send + 'static,
) {
    let _ = std::thread::Builder::new()
        .name("mdedit-update".into())
        .spawn(move || look_now(session, launch, allow_repair, look, fetch, post));
}

fn look_now(
    session: Option<Session>,
    launch: bool,
    allow_repair: bool,
    look: Option<bool>,
    fetch: shared::FetchFn,
    post: impl Fn(Answer),
) {
    if let Some(session) = &session {
        if launch {
            session.guarded.clean_up();
        }
        if allow_repair && missing_parts(&session.files) {
            post(Answer::Repaired(repair_with(session, fetch)));
        }
    }
    if let Some(manual) = look {
        let result = shared::check(&APP, &fetch);
        post(Answer::Update(Event::Checked { manual, result }));
    }
}

/// `--check-update`: looks for a newer version as the application would and prints the answer.
pub fn check_and_print() -> i32 {
    eprintln!(
        "mdedit {}; manifest {}",
        APP.current_version(),
        APP.manifest_url()
    );
    match shared::check(&APP, &fetch) {
        Ok(Some(offer)) => {
            eprintln!("mdedit {} is available", offer.version);
            eprintln!("  {}", offer.app.url);
            0
        }
        Ok(None) => {
            eprintln!("nothing newer");
            0
        }
        Err(e) => {
            eprintln!("the look failed: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_known_missing_companions_are_repaired_only_when_allowed() {
        let dir = std::env::temp_dir().join(format!("mdedit-repair-policy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let app = dir.join("mdedit.exe");
        std::fs::write(&app, "app").unwrap();
        let session = session_of(Files {
            app,
            engine: Some(dir.join("mdview-engine.exe")),
            extras: vec![dir.join("mdedit-ai.exe")],
        });
        let answers = std::cell::RefCell::new(Vec::new());
        let post = |answer| answers.borrow_mut().push(answer);
        look_now(Some(session.clone()), true, false, None, no_network, post);
        assert!(answers.borrow().is_empty(), "launch checks are disabled");
        if mdshared_app::update::Platform::current().is_some() {
            let refused = |_: &str, _: usize, _: Duration| Err("test transport".into());
            look_now(Some(session), true, true, None, refused, post);
            assert!(
                matches!(&answers.borrow()[..], [Answer::Repaired(Err(e))] if e == "test transport")
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_application_is_described_to_the_updater() {
        // The package version must read as a version, or every look would panic.
        assert_eq!(APP.current_version().to_string(), env!("CARGO_PKG_VERSION"));
        assert!(APP.manifest_url.starts_with("https://"));
        // A cargo build never updates itself.
        assert!(installed_files().is_none());
        // Windows reads the format-2 manifest, which lists the AI engine; the others keep theirs.
        assert_eq!(APP.extras, ["mdedit-ai"]);
        assert_eq!(
            MANIFEST_URL.ends_with("/mdedit-update-2.txt"),
            cfg!(windows),
            "{MANIFEST_URL}"
        );
    }

    /// The updater records the new version under the installer's own entry, hive included
    /// (`reg query` and `reg add` take the key as written), and Hub finds the app by the same
    /// entry: it must be the `AppId` of the installer script, in the per-user hive it installs to.
    #[test]
    fn the_uninstall_key_is_the_installers_own_entry() {
        let iss = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../packaging/windows/mdedit.iss"
        ))
        .unwrap();
        let id = iss
            .lines()
            .find_map(|l| l.strip_prefix("AppId={"))
            .expect("AppId in mdedit.iss");
        assert!(iss.contains("PrivilegesRequired=lowest"), "per user: HKCU");
        assert_eq!(
            APP.uninstall_key,
            Some(
                format!(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{id}_is1")
                    .as_str()
            )
        );
    }

    /// Audit 1 round 5: a repair reads the manifest of this very version, in the release of its
    /// own tag, which stays when a newer release is out; the look reads the latest.
    #[test]
    fn a_repair_reads_the_manifest_of_its_own_version() {
        if std::env::var(APP.manifest_env).is_ok() {
            return;
        }
        let url = repair_manifest_url();
        let latest = APP.manifest_url();
        let name = latest.rsplit('/').next().unwrap();
        assert_eq!(
            url,
            format!(
                "https://github.com/Kaan88/markdown-editor-rs/releases/download/v{}/{name}",
                env!("CARGO_PKG_VERSION")
            )
        );
        assert!(latest.contains("/releases/latest/download/"));
        // Nothing missing: nothing is fetched.
        let dir = std::env::temp_dir().join(format!("mdedit-repair-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let app = dir.join("mdedit.exe");
        std::fs::write(&app, "x").unwrap();
        let files = Files {
            app,
            engine: None,
            extras: vec![],
        };
        assert_eq!(repair_with(&session_of(files), no_network), Ok(false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_engine_or_ai_engine_is_noticed() {
        let dir = std::env::temp_dir().join(format!("mdedit-parts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str| {
            let p = dir.join(name);
            std::fs::write(&p, name).unwrap();
            p
        };
        let mut files = Files {
            app: file("mdedit.exe"),
            engine: Some(file("mdview-engine.exe")),
            extras: vec![file("mdedit-ai.exe")],
        };
        assert!(!missing_parts(&files));
        // A copy updated from 1.0.6: the AI engine was never installed.
        files.extras = vec![dir.join("not-there.exe")];
        assert!(missing_parts(&files));
        files.extras.clear();
        files.engine = Some(dir.join("not-there.exe"));
        assert!(missing_parts(&files));
        _ = std::fs::remove_dir_all(&dir);
    }

    fn session_of(files: Files) -> Session {
        Session {
            guarded: Guarded::new(APP, files.clone()).unwrap(),
            files,
        }
    }

    #[cfg(windows)]
    /// A newer release that no fetch can reach: every refusal below comes before a download.
    fn offer_nobody_can_fetch() -> shared::Offer {
        use mdshared_app::update::{Download, Version};
        shared::Offer {
            version: Version::parse("99.0.0").unwrap(),
            notes: None,
            app: Download::new("https://example.invalid/mdedit.exe", "0".repeat(64)),
            engine: None,
            extras: vec![],
        }
    }

    #[cfg(windows)]
    fn no_network(_: &str, _: usize, _: Duration) -> Result<Vec<u8>, String> {
        Err("no network in a test".into())
    }

    #[cfg(windows)]
    fn scratch_install(tag: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("mdedit-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let app = dir.join("mdedit.exe");
        std::fs::write(&app, "x").unwrap();
        (dir, app)
    }

    /// Every URL the test's own transport was asked for.
    #[cfg(windows)]
    static ASKED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    #[cfg(windows)]
    const ENGINE_BYTES: &[u8] = b"engine";

    #[cfg(windows)]
    /// A transport that serves, from memory, the manifest of this version listing the engine, and
    /// the engine itself, and records every URL it is asked for.
    fn serve_manifest_and_engine(url: &str, _: usize, _: Duration) -> Result<Vec<u8>, String> {
        ASKED.lock().unwrap().push(url.to_string());
        if url.ends_with("/engine") {
            return Ok(ENGINE_BYTES.to_vec());
        }
        let key = "windows-x86_64";
        let sha = mdshared_app::update::sha256_hex(ENGINE_BYTES);
        Ok(format!(
            "manifest: 1\nversion: {}\nnotes: x\n{key}.asset: mdedit.exe\n\
             {key}.url: https://example.invalid/mdedit.exe\n{key}.sha256: {}\n\
             {key}.engine.url: https://example.invalid/engine\n{key}.engine.sha256: {sha}\n",
            env!("CARGO_PKG_VERSION"),
            "0".repeat(64)
        )
        .into_bytes())
    }

    /// Audit 2, now the toolkit's lock: a repair and an update write the same files; while another
    /// holder has the installation, a repair leaves them alone, and so does an install (`Busy`).
    /// No real network: the repair's transport is the test's own, and it records what is asked.
    #[cfg(windows)]
    #[test]
    fn a_repair_and_an_install_leave_the_files_alone_while_another_copy_holds_them() {
        let (dir, app) = scratch_install("held");
        let files = Files {
            app: app.clone(),
            engine: Some(dir.join("mdview-engine.exe")),
            extras: vec![],
        };
        assert!(missing_parts(&files));
        let session = session_of(files);
        // Another updater's lock, taken as the toolkit takes it.
        let lock = std::fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("mdedit.exe.lck"))
            .unwrap();
        lock.try_lock().unwrap();
        ASKED.lock().unwrap().clear();
        assert_eq!(repair_with(&session, serve_manifest_and_engine), Ok(false));
        // The manifest is read first (the toolkit takes the lock after it); nothing else is.
        let asked = ASKED.lock().unwrap().clone();
        assert_eq!(
            asked,
            [repair_manifest_url()],
            "only the manifest is fetched"
        );
        assert!(!dir.join("mdview-engine.exe").exists());
        assert_eq!(
            session
                .guarded
                .install(&offer_nobody_can_fetch(), &no_network),
            Err(InstallError::Busy)
        );
        drop(lock);
        assert!(!dir.join("mdview-engine.exe").exists());
        // Control: with the lock free, the same repair fetches the engine and writes it, so the
        // assertions above are about the lock and not about a transport that serves nothing.
        ASKED.lock().unwrap().clear();
        assert_eq!(repair_with(&session, serve_manifest_and_engine), Ok(true));
        assert_eq!(ASKED.lock().unwrap().len(), 2);
        assert_eq!(
            std::fs::read(dir.join("mdview-engine.exe")).unwrap(),
            ENGINE_BYTES
        );
        _ = std::fs::remove_dir_all(&dir);
    }

    /// An installation replaced after the session began is refused, whatever the offer.
    #[cfg(windows)]
    #[test]
    fn an_installation_replaced_since_launch_is_refused() {
        let (dir, app) = scratch_install("changed");
        let session = session_of(Files {
            app: app.clone(),
            engine: None,
            extras: vec![],
        });
        // A newer copy put in place by the installer: another file under the same name.
        std::fs::rename(&app, dir.join("old.exe")).unwrap();
        std::fs::write(&app, "newer").unwrap();
        assert_eq!(
            session
                .guarded
                .install(&offer_nobody_can_fetch(), &no_network),
            Err(InstallError::InstallationChanged)
        );
        _ = std::fs::remove_dir_all(&dir);
    }

    /// Each typed refusal reads in the app's words, its own: not another's, not a generic line,
    /// and each says what to do next.
    #[test]
    fn each_refusal_has_the_apps_own_words() {
        let text = |e: InstallError| refusal_text(&e).expect("a refusal has words");
        let busy = text(InstallError::Busy);
        let installer = text(InstallError::InstallerRequired);
        let changed = text(InstallError::InstallationChanged);
        assert_eq!(
            busy,
            "Another copy of mdedit is installing an update. Wait for it to finish, then try again."
        );
        assert_eq!(
            installer,
            "mdedit cannot write its update lock here. Run the mdedit installer to update this copy."
        );
        assert!(
            changed.starts_with("The installed mdedit was replaced"),
            "{changed}"
        );
        assert!(changed.contains("open mdedit again"), "{changed}");
        assert!(changed.ends_with("then check for updates."), "{changed}");
        assert!(busy != installer && busy != changed && installer != changed);
        assert_eq!(refusal_text(&InstallError::Failed("x".into())), None);
        // macOS `exchange-required`: a volume that cannot swap the bundle in one step.
        let refused = InstallError::Failed(
            "this volume cannot exchange application bundles atomically: Operation not supported"
                .into(),
        );
        let exchange = refusal_text(&refused).unwrap();
        assert!(exchange.contains("was not updated and your mdedit is unchanged"));
        assert!(exchange.contains("Move mdedit to a Mac-formatted disk"));
        assert!(![busy, installer, changed].contains(&exchange));
    }
}
