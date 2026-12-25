//! Settings shared by the app window and the copy of this program Firefox runs.

use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, path::PathBuf};

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct Site {
    pub hid: bool,
    pub chrome: bool,
    pub scroll: bool,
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

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct State {
    pub sites: BTreeMap<String, Site>,
    pub grants: Vec<Grant>,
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
