//! Puts the program where Firefox can start it. Per-user, no admin rights.

use crate::state::write_atomic;
use serde_json::json;
use std::{env, fs, io, path::PathBuf};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

const KEY: &str = r"Software\Mozilla\NativeMessagingHosts\webfixer";
pub const HELPER_ID: &str = "helper@webfixer.local";

fn dir() -> io::Result<PathBuf> {
    let base = env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("LOCALAPPDATA is not set"))?;
    Ok(PathBuf::from(base).join("WebFixer"))
}

pub fn install() -> io::Result<PathBuf> {
    let dir = dir()?;
    fs::create_dir_all(&dir)?;
    let target = dir.join("webfixer.exe");
    let current = env::current_exe()?;
    if fs::canonicalize(&target).ok() != Some(fs::canonicalize(&current)?) {
        // Windows won't overwrite a running program, but it allows renaming it.
        let old = dir.join("webfixer.old.exe");
        let _ = fs::remove_file(&old);
        if target.exists() {
            fs::rename(&target, &old)?;
        }
        fs::copy(&current, &target)?;
        let _ = fs::remove_file(&old);
    }
    let manifest = dir.join("webfixer.json");
    let body = json!({
        "name": "webfixer",
        "description": "Web Fixer device access",
        "path": target,
        "type": "stdio",
        "allowed_extensions": [HELPER_ID],
    });
    write_atomic(&manifest, &serde_json::to_vec_pretty(&body)?)?;
    RegKey::predef(HKEY_CURRENT_USER).create_subkey(KEY)?.0.set_value("", &manifest.as_os_str())?;
    Ok(target)
}

/// Stops Firefox from starting the program. Settings stay, so installing again restores them.
pub fn uninstall() -> io::Result<()> {
    match RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(KEY) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    match fs::remove_file(dir()?.join("webfixer.json")) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}
