//! Puts the program where Firefox can start it. Per-user, no admin rights.

use crate::state::write_atomic;
use serde_json::json;
use std::{env, fs, io, path::PathBuf, process::Command};
use winreg::{RegKey, enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE}};

const KEY: &str = r"Software\Mozilla\NativeMessagingHosts\webfixer";
pub const HELPER_ID: &str = "helper@webfixer.local";
pub const HELPER_PAGE: &str = "https://addons.mozilla.org/firefox/addon/web-fixer-helper/";

fn dir() -> io::Result<PathBuf> {
    let base = env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("LOCALAPPDATA is not set"))?;
    Ok(PathBuf::from(base).join("WebFixer"))
}

pub fn install() -> io::Result<PathBuf> {
    let dir = dir()?;
    fs::create_dir_all(&dir)?;
    let target = dir.join("webfixer.exe");
    let current = fs::read(env::current_exe()?)?;
    if fs::read(&target).ok().as_ref() != Some(&current) {
        // Windows won't overwrite a running program, but it allows renaming it.
        // Earlier copies may still be in use by Firefox, so each gets its own name and goes when it can.
        let mut n = 0;
        let old = loop {
            let old = dir.join(format!("webfixer.old{n}.exe"));
            let _ = fs::remove_file(&old);
            if !old.exists() {
                break old;
            }
            n += 1;
        };
        if target.exists() {
            fs::rename(&target, &old)?;
        }
        write_atomic(&target, &current)?;
        let _ = fs::remove_file(&old);
    }
    let manifest = dir.join("webfixer.json");
    let body = json!({
        "name": "webfixer",
        "description": "Xenon Web Fixer device access",
        "path": target,
        "type": "stdio",
        "allowed_extensions": [HELPER_ID],
    });
    write_atomic(&manifest, &serde_json::to_vec_pretty(&body)?)?;
    RegKey::predef(HKEY_CURRENT_USER).create_subkey(KEY)?.0.set_value("", &manifest.as_os_str())?;
    Ok(target)
}

/// Opens a page in Firefox, even when another browser is the default.
pub fn open_in_firefox(url: &str) -> io::Result<()> {
    let key = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\firefox.exe";
    let exe: String = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .find_map(|root| RegKey::predef(root).open_subkey(key).ok()?.get_value("").ok())
        .ok_or_else(|| io::Error::other("Firefox wasn't found. Install it from mozilla.org first."))?;
    Command::new(exe).arg(url).spawn().map(drop)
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
