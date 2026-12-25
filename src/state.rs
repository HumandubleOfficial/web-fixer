//! Settings shared by the app window and the copy of this program Firefox runs.

use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, path::PathBuf};

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Site {
    pub hid: bool,
    pub chrome: bool,
    pub scroll: bool,
    pub files: bool,
}

/// One device a site may use. Devices without a serial number match by name instead.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Grant {
    pub origin: String,
    pub vid: u16,
    pub pid: u16,
    pub name: String,
    pub serial: String,
}

/// What the helper found on a page. `kind` is explained in `ui.rs`.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Finding {
    pub kind: String,
    #[serde(default)]
    pub detail: String,
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Report {
    pub url: String,
    pub findings: Vec<Finding>,
}

/// Something the window asks the helper to do. A new `id` means a new request.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Request {
    pub id: u64,
    pub kind: String,
    pub url: String,
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct State {
    pub sites: BTreeMap<String, Site>,
    pub grants: Vec<Grant>,
    pub reports: BTreeMap<String, Report>,
    /// Site the window should bring up.
    pub show: Option<String>,
    pub request: Option<Request>,
    /// Page load times in ms per site, newest last.
    pub measures: Vec<BTreeMap<String, u32>>,
}

/// Accepts an address or a bare host name and returns the host.
pub fn host_of(input: &str) -> Option<String> {
    let s = input.trim();
    let s = s.split_once("://").map_or(s, |(_, rest)| rest);
    let s = s.split(['/', '?', '#']).next()?;
    let s = s.split_once(':').map_or(s, |(h, _)| h).to_ascii_lowercase();
    let label = |l: &str| {
        !l.is_empty() && l.len() <= 63 && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    let ok = s.len() <= 253 && (s.contains('.') || s == "localhost") && s.split('.').all(label);
    ok.then_some(s)
}

/// Marks a running copy: the host Firefox started, or the open window. Held until dropped.
pub fn claim(name: &str) -> io::Result<Option<fs::File>> {
    let f = fs::File::create(dir()?.join(name))?;
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(e)) => Err(e),
    }
}

pub fn dir() -> io::Result<PathBuf> {
    let base = std::env::var_os("APPDATA").ok_or_else(|| io::Error::other("APPDATA is not set"))?;
    let dir = PathBuf::from(base).join("WebFixer");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn load() -> io::Result<State> {
    match fs::read(dir()?.join("state.json")) {
        Ok(b) => serde_json::from_slice(&b).map_err(io::Error::other),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(State::default()),
        Err(e) => Err(e),
    }
}

/// Read, change and save under a lock, so the window and the host never overwrite each other.
pub fn update(change: impl FnOnce(&mut State)) -> io::Result<State> {
    let dir = dir()?;
    let lock = fs::File::create(dir.join("state.lock"))?;
    lock.lock()?;
    let mut state = load()?;
    change(&mut state);
    write_atomic(&dir.join("state.json"), &serde_json::to_vec_pretty(&state)?)?;
    Ok(state)
}

/// A crash mid-write leaves the old file intact.
pub fn write_atomic(path: &std::path::Path, data: &[u8]) -> io::Result<()> {
    use io::Write;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let mut f = fs::File::create(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts() {
        assert_eq!(host_of(" https://Hub.Gravastar1.com/gravastar/connect?x=1 ").unwrap(), "hub.gravastar1.com");
        assert_eq!(host_of("example.com:8443/a").unwrap(), "example.com");
        assert_eq!(host_of("localhost").unwrap(), "localhost");
        for bad in ["", "word", "a b.com", "a..com", "x.com\" --flag", "*.com", "user@x.com"] {
            assert_eq!(host_of(bad), None, "{bad}");
        }
    }
}
