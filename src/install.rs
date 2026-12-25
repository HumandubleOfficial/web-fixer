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

const HELPER: &[(&str, &[u8])] = &[
    ("icon.png", include_bytes!("../helper/icon.png")),
    ("manifest.json", include_bytes!("../helper/manifest.json")),
    ("background.js", include_bytes!("../helper/background.js")),
    ("bridge.js", include_bytes!("../helper/bridge.js")),
    ("hid-page.js", include_bytes!("../helper/hid-page.js")),
    ("chrome-page.js", include_bytes!("../helper/chrome-page.js")),
    ("files-page.js", include_bytes!("../helper/files-page.js")),
    ("scroll.css", include_bytes!("../helper/scroll.css")),
    ("picker.html", include_bytes!("../helper/picker.html")),
    ("picker.css", include_bytes!("../helper/picker.css")),
    ("picker.js", include_bytes!("../helper/picker.js")),
];

pub fn helper_dir() -> io::Result<PathBuf> {
    Ok(dir()?.join("helper"))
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
    fs::create_dir_all(helper_dir()?)?;
    for (name, data) in HELPER {
        write_atomic(&helper_dir()?.join(name), data)?;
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

#[cfg(test)]
mod tests {
    use super::HELPER;

    #[test]
    fn every_helper_file_is_packed() {
        let files = std::fs::read_dir("helper").unwrap();
        let mut on_disk: Vec<_> = files.map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        let mut packed: Vec<_> = HELPER.iter().map(|h| h.0.to_owned()).collect();
        on_disk.sort();
        packed.sort();
        assert_eq!(on_disk, packed);
    }
}
