// The format-1 manifest reader from markdown-shared-rs 49de4ec, used by mdedit 1.0.6.
// Copyright (c) 2026 Kaan. MIT licensed, see the repository LICENSE.
// Kept as a test fixture so moving the runtime pin cannot update the reader under test.

use std::fmt;

pub const MAX_MANIFEST_BYTES: usize = 8 * 1024;
pub const MAX_LINES: usize = 64;
pub const MAX_NOTES_BYTES: usize = 1024;
const MAX_URL_BYTES: usize = 512;
const MAX_ASSET_BYTES: usize = 128;

/// Why a version or manifest was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    BadVersion,
    TooLarge,
    NotUtf8,
    TooManyLines,
    BadLine(usize),
    BadHeader,
    UnknownKey(String),
    DuplicateKey(String),
    BadValue(&'static str),
    MissingField(&'static str),
    NoAssets,
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadVersion => write!(f, "malformed version"),
            Self::TooLarge => write!(f, "manifest too large"),
            Self::NotUtf8 => write!(f, "manifest is not UTF-8"),
            Self::TooManyLines => write!(f, "manifest has too many lines"),
            Self::BadLine(n) => write!(f, "malformed line {n}"),
            Self::BadHeader => write!(f, "missing or unsupported `manifest: 1` header"),
            Self::UnknownKey(k) => write!(f, "unknown key `{k}`"),
            Self::DuplicateKey(k) => write!(f, "duplicate key `{k}`"),
            Self::BadValue(k) => write!(f, "invalid value for `{k}`"),
            Self::MissingField(k) => write!(f, "missing field `{k}`"),
            Self::NoAssets => write!(f, "manifest lists no platform assets"),
        }
    }
}

impl std::error::Error for UpdateError {}

/// `MAJOR.MINOR.PATCH[-pre]`. Ordering follows SemVer precedence (build metadata is not accepted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// Dot-separated pre-release identifiers; empty for a release.
    pre: Vec<String>,
}

fn parse_num(s: &str) -> Option<u64> {
    if s.is_empty() || s.len() > 9 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if s.len() > 1 && s.starts_with('0') {
        return None;
    }
    s.parse().ok()
}

impl Version {
    pub fn parse(s: &str) -> Result<Version, UpdateError> {
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (s, None),
        };
        let mut it = core.split('.');
        let (Some(a), Some(b), Some(c), None) = (it.next(), it.next(), it.next(), it.next()) else {
            return Err(UpdateError::BadVersion);
        };
        let mut ids = Vec::new();
        if let Some(p) = pre {
            if p.len() > 32 {
                return Err(UpdateError::BadVersion);
            }
            for id in p.split('.') {
                let ok = !id.is_empty()
                    && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    && (!id.bytes().all(|b| b.is_ascii_digit()) || parse_num(id).is_some());
                if !ok {
                    return Err(UpdateError::BadVersion);
                }
                ids.push(id.to_string());
            }
        }
        match (parse_num(a), parse_num(b), parse_num(c)) {
            (Some(major), Some(minor), Some(patch)) => Ok(Version {
                major,
                minor,
                patch,
                pre: ids,
            }),
            _ => Err(UpdateError::BadVersion),
        }
    }

    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl std::str::FromStr for Version {
    type Err = UpdateError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Version::parse(s)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            write!(f, "-{}", self.pre.join("."))?;
        }
        Ok(())
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
        let core =
            (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch));
        if core != Equal {
            return core;
        }
        match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, true) => return Equal,
            (true, false) => return Greater,
            (false, true) => return Less,
            _ => {}
        }
        for (a, b) in self.pre.iter().zip(&other.pre) {
            let an = a
                .parse::<u64>()
                .ok()
                .filter(|_| a.bytes().all(|c| c.is_ascii_digit()));
            let bn = b
                .parse::<u64>()
                .ok()
                .filter(|_| b.bytes().all(|c| c.is_ascii_digit()));
            let o = match (an, bn) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => Less,
                (None, Some(_)) => Greater,
                (None, None) => a.cmp(b),
            };
            if o != Equal {
                return o;
            }
        }
        self.pre.len().cmp(&other.pre.len())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    WindowsX64,
    LinuxX64,
    MacArm64,
    MacX64,
}

impl Platform {
    /// The platform this binary was built for, if it is one we ship.
    pub fn current() -> Option<Platform> {
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            Some(Platform::WindowsX64)
        } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            Some(Platform::LinuxX64)
        } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            Some(Platform::MacArm64)
        } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
            Some(Platform::MacX64)
        } else {
            None
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            Platform::WindowsX64 => "windows-x86_64",
            Platform::LinuxX64 => "linux-x86_64",
            Platform::MacArm64 => "macos-aarch64",
            Platform::MacX64 => "macos-x86_64",
        }
    }

    /// The manifest's key prefix of this platform (`macos-aarch64`).
    pub fn key_prefix(self) -> &'static str {
        self.prefix()
    }

    /// Whether this is one of the macOS builds, which do not update themselves.
    pub fn is_macos(self) -> bool {
        matches!(self, Platform::MacArm64 | Platform::MacX64)
    }
}

const PLATFORMS: [Platform; 4] = [
    Platform::WindowsX64,
    Platform::LinuxX64,
    Platform::MacArm64,
    Platform::MacX64,
];

/// `key` has the shape of a platform's key, `os-arch.field` (lower-case letters and digits, `_`
/// in the architecture), for a platform not in [`PLATFORMS`].
fn other_platform_key(key: &str) -> bool {
    let Some((prefix, field)) = key.split_once('.') else {
        return false;
    };
    let Some((os, arch)) = prefix.split_once('-') else {
        return false;
    };
    let word = |w: &str, extra: &[u8]| {
        !w.is_empty()
            && w.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || extra.contains(&b))
    };
    word(os, b"")
        && word(arch, b"_")
        && !field.is_empty()
        && PLATFORMS.iter().all(|p| p.prefix() != prefix)
}

/// A file to download and the hash it must have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Download {
    pub url: String,
    /// Lower-case 64-digit hex.
    pub sha256: String,
}

/// A platform's release: the application's executable, and the engine's when the manifest lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    /// Lower-case 64-digit hex.
    pub sha256: String,
    pub engine: Option<Download>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateManifest {
    pub version: Version,
    pub notes: Option<String>,
    /// One entry per platform, in the order of [`PLATFORMS`].
    assets: [Option<Asset>; 4],
}

impl UpdateManifest {
    pub fn asset(&self, platform: Platform) -> Option<&Asset> {
        let i = PLATFORMS.iter().position(|p| *p == platform)?;
        self.assets[i].as_ref()
    }

    pub fn parse(bytes: &[u8]) -> Result<UpdateManifest, UpdateError> {
        if bytes.len() > MAX_MANIFEST_BYTES {
            return Err(UpdateError::TooLarge);
        }
        let text = std::str::from_utf8(bytes).map_err(|_| UpdateError::NotUtf8)?;
        if text.lines().count() > MAX_LINES {
            return Err(UpdateError::TooManyLines);
        }
        let mut seen: Vec<&str> = Vec::new();
        let mut header = false;
        let mut version = None;
        let mut notes = None;
        let mut fields: [[Option<String>; 5]; 4] = Default::default();
        for (i, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once(':') else {
                return Err(UpdateError::BadLine(i + 1));
            };
            let (k, v) = (k.trim(), v.trim());
            if !header {
                if k != "manifest" || v != "1" {
                    return Err(UpdateError::BadHeader);
                }
                header = true;
                continue;
            }
            if seen.contains(&k) {
                return Err(UpdateError::DuplicateKey(k.chars().take(40).collect()));
            }
            match k {
                "version" => version = Some(Version::parse(v)?),
                "notes" => {
                    if v.len() > MAX_NOTES_BYTES || v.chars().any(char::is_control) {
                        return Err(UpdateError::BadValue("notes"));
                    }
                    notes = Some(v.to_string());
                }
                _ => {
                    let Some((pi, field)) = PLATFORMS.iter().enumerate().find_map(|(pi, p)| {
                        let rest = k.strip_prefix(p.prefix())?.strip_prefix('.')?;
                        Some((pi, rest))
                    }) else {
                        if other_platform_key(k) {
                            seen.push(k);
                            continue;
                        }
                        return Err(UpdateError::UnknownKey(k.chars().take(40).collect()));
                    };
                    let (slot, val) = match field {
                        "asset" if valid_asset(v) => (0, v.to_string()),
                        "asset" => return Err(UpdateError::BadValue("asset")),
                        "url" if valid_url(v) => (1, v.to_string()),
                        "url" => return Err(UpdateError::BadValue("url")),
                        "sha256" if valid_sha(v) => (2, v.to_ascii_lowercase()),
                        "sha256" => return Err(UpdateError::BadValue("sha256")),
                        "engine.url" if valid_url(v) => (3, v.to_string()),
                        "engine.url" => return Err(UpdateError::BadValue("engine.url")),
                        "engine.sha256" if valid_sha(v) => (4, v.to_ascii_lowercase()),
                        "engine.sha256" => return Err(UpdateError::BadValue("engine.sha256")),
                        _ => return Err(UpdateError::UnknownKey(k.chars().take(40).collect())),
                    };
                    fields[pi][slot] = Some(val);
                }
            }
            seen.push(k);
        }
        if !header {
            return Err(UpdateError::BadHeader);
        }
        let version = version.ok_or(UpdateError::MissingField("version"))?;
        let mut assets: [Option<Asset>; 4] = Default::default();
        for (pi, f) in fields.into_iter().enumerate() {
            let [name, url, sha256, engine_url, engine_sha256] = f;
            let engine = match (engine_url, engine_sha256) {
                (None, None) => None,
                (Some(url), Some(sha256)) => Some(Download { url, sha256 }),
                _ => {
                    return Err(UpdateError::MissingField(
                        "platform engine.url/engine.sha256",
                    ));
                }
            };
            match (name, url, sha256) {
                (None, None, None) if engine.is_none() => {}
                (Some(name), Some(url), Some(sha256)) => {
                    assets[pi] = Some(Asset {
                        name,
                        url,
                        sha256,
                        engine,
                    })
                }
                _ => return Err(UpdateError::MissingField("platform asset/url/sha256")),
            }
        }
        if assets.iter().all(Option::is_none) {
            return Err(UpdateError::NoAssets);
        }
        Ok(UpdateManifest {
            version,
            notes,
            assets,
        })
    }
}

fn valid_asset(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= MAX_ASSET_BYTES
        && !v.starts_with('.')
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn valid_url(v: &str) -> bool {
    let Some(rest) = v.strip_prefix("https://") else {
        return false;
    };
    if v.len() > MAX_URL_BYTES || !v.bytes().all(|b| b.is_ascii_graphic()) {
        return false;
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty() && !host.contains('@') && !host.starts_with('.')
}

fn valid_sha(v: &str) -> bool {
    v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The asset to offer, if the manifest's version is strictly newer than `current` and has a build
/// for `platform`.
pub fn newer(current: &Version, manifest: &UpdateManifest, platform: Platform) -> Option<Asset> {
    if manifest.version > *current {
        manifest.asset(platform).cloned()
    } else {
        None
    }
}
