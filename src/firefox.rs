//! Finds the user's Firefox profile and edits its settings files. Only while Firefox is closed.

use crate::state::{self, write_atomic};
use rusqlite::{Connection, OpenFlags, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const START: &str = "// >>> Web Fixer. Use the app to change these; edits here are replaced.";
const END: &str = "// <<< Web Fixer";
const CATEGORY: &str = "browser.contentblocking.category";

/// The profile Firefox opens by default.
pub fn profile() -> io::Result<PathBuf> {
    let base = std::env::var_os("APPDATA").ok_or_else(|| io::Error::other("APPDATA is not set"))?;
    let root = PathBuf::from(base).join(r"Mozilla\Firefox");
    let ini = fs::read_to_string(root.join("profiles.ini")).map_err(|_| {
        io::Error::other("No Firefox profile found. Install Firefox from mozilla.org and open it once. The Microsoft Store version isn't supported yet.")
    })?;
    let path = default_profile(&ini).ok_or_else(|| io::Error::other("Firefox has no default profile."))?;
    let path = root.join(path.replace('/', "\\")); // an absolute path replaces `root`
    if path.is_dir() { Ok(path) } else { Err(io::Error::other("Firefox's default profile folder is missing.")) }
}

fn default_profile(ini: &str) -> Option<String> {
    let mut section = "";
    let (mut path, mut fallback) = (None, None);
    for line in ini.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line;
            path = None;
        } else if let Some((key, value)) = line.split_once('=') {
            match key {
                // Set by the installed Firefox itself, so it wins.
                "Default" if section.starts_with("[Install") => return Some(value.to_owned()),
                "Path" => path = Some(value.to_owned()),
                "Default" if value == "1" => fallback = path.clone(),
                _ => {}
            }
        }
    }
    fallback
}

/// Firefox keeps this file open for as long as it uses the profile.
pub fn running(profile: &Path) -> bool {
    let lock = profile.join("parent.lock");
    lock.exists() && fs::OpenOptions::new().write(true).open(lock).is_err()
}

fn need_closed(profile: &Path) -> io::Result<()> {
    if running(profile) { Err(io::Error::other("Close Firefox first, then try again.")) } else { Ok(()) }
}

/// Reads one `user_pref("name", value);` line.
fn pref_line(line: &str) -> Option<(&str, &str)> {
    let rest = line.trim().strip_prefix("user_pref(\"")?;
    let (name, rest) = rest.split_once('"')?;
    let value = rest.trim_start().strip_prefix(',')?.trim();
    Some((name, value.strip_suffix(';')?.trim_end().strip_suffix(')')?.trim()))
}

fn read_or_empty(path: &Path) -> io::Result<String> {
    match fs::read_to_string(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        other => other,
    }
}

/// Splits user.js into the user's own text and the prefs in our block.
fn split_user_js(text: &str) -> (String, BTreeMap<String, String>) {
    let (mut own, mut ours, mut inside) = (String::new(), BTreeMap::new(), false);
    for line in text.split_inclusive('\n') {
        match line.trim() {
            START => inside = true,
            END => inside = false,
            _ if inside => {
                if let Some((k, v)) = pref_line(line) {
                    ours.insert(k.to_owned(), v.to_owned());
                }
            }
            _ => own.push_str(line),
        }
    }
    (own, ours)
}

/// Replaces (or with `None` removes) one pref, leaving every other byte alone.
fn set_pref(text: &str, pref: &str, value: Option<&str>) -> String {
    let mut out: String =
        text.split_inclusive('\n').filter(|l| pref_line(l).is_none_or(|(k, _)| k != pref)).collect();
    if let Some(v) = value {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
        out.push_str(&format!("user_pref(\"{pref}\", {v});{eol}"));
    }
    out
}

/// What each changed pref was before Web Fixer touched it. `None` means it had Firefox's default.
#[derive(Serialize, Deserialize, Default)]
struct Originals(BTreeMap<String, Option<String>>);

fn originals_path(profile: &Path) -> io::Result<PathBuf> {
    let name = profile.file_name().unwrap_or_default().to_string_lossy().into_owned();
    Ok(state::dir()?.join(format!("originals-{name}.json")))
}

/// All prefs that differ from Firefox's defaults, as Firefox will see them at its next start.
pub fn prefs(profile: &Path) -> io::Result<BTreeMap<String, String>> {
    let mut all = BTreeMap::new();
    for file in ["prefs.js", "user.js"] {
        for (k, v) in read_or_empty(&profile.join(file))?.lines().filter_map(pref_line) {
            all.insert(k.to_owned(), v.to_owned());
        }
    }
    Ok(all)
}

/// The tweaks that are on.
pub fn active(profile: &Path) -> io::Result<BTreeMap<String, String>> {
    Ok(split_user_js(&read_or_empty(&profile.join("user.js"))?).1)
}

/// Makes exactly `wanted` active. Prefs no longer wanted get their original value back.
pub fn apply(profile: &Path, wanted: &BTreeMap<String, String>) -> io::Result<()> {
    apply_with(profile, wanted, &originals_path(profile)?)
}

fn apply_with(profile: &Path, wanted: &BTreeMap<String, String>, originals: &Path) -> io::Result<()> {
    need_closed(profile)?;
    let (user_js, prefs_js) = (profile.join("user.js"), profile.join("prefs.js"));
    let user_text = read_or_empty(&user_js)?;
    let prefs_text = read_or_empty(&prefs_js)?;
    let (own, before) = split_user_js(&user_text);

    // A full copy from before the first change, in case anything ever goes wrong.
    for (file, text) in [(&user_js, &user_text), (&prefs_js, &prefs_text)] {
        let copy = file.with_extension("js.before-webfixer");
        if !text.is_empty() && !copy.exists() {
            write_atomic(&copy, text.as_bytes())?;
        }
    }

    let mut saved: Originals = match fs::read(originals) {
        Ok(b) => serde_json::from_slice(&b)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Originals::default(),
        Err(e) => return Err(e),
    };
    let current: BTreeMap<&str, &str> = prefs_text.lines().filter_map(pref_line).collect();
    for pref in wanted.keys().filter(|p| !before.contains_key(*p)) {
        saved.0.insert(pref.clone(), current.get(pref.as_str()).map(|v| v.to_string()));
    }
    // Saved before the settings change, so a crash can't lose the way back.
    write_atomic(originals, &serde_json::to_vec_pretty(&saved)?)?;

    let mut prefs_new = prefs_text.clone();
    let dropped: Vec<&String> = before.keys().filter(|p| !wanted.contains_key(*p)).collect();
    for pref in &dropped {
        let mut value = saved.0.get(*pref).cloned().flatten();
        // This pref controls several others, and only a value makes Firefox reset them.
        if value.is_none() && *pref == CATEGORY {
            value = Some("\"standard\"".into());
        }
        prefs_new = set_pref(&prefs_new, pref, value.as_deref());
    }

    let mut user_new = own;
    if !wanted.is_empty() {
        if !user_new.is_empty() && !user_new.ends_with('\n') {
            user_new.push('\n');
        }
        user_new.push_str(&format!("{START}\n"));
        for (k, v) in wanted {
            user_new.push_str(&format!("user_pref(\"{k}\", {v});\n"));
        }
        user_new.push_str(&format!("{END}\n"));
    }

    need_closed(profile)?; // it may have been opened meanwhile
    if user_new.is_empty() {
        if user_js.exists() {
            fs::remove_file(&user_js)?;
        }
    } else if user_new != user_text {
        write_atomic(&user_js, user_new.as_bytes())?;
    }
    if prefs_new != prefs_text {
        write_atomic(&prefs_js, prefs_new.as_bytes())?;
    }
    for pref in dropped {
        saved.0.remove(pref);
    }
    write_atomic(originals, &serde_json::to_vec_pretty(&saved)?)
}

/// Puts one pref back to Firefox's default. Fails if the user's own user.js would set it again.
pub fn reset(profile: &Path, pref: &str) -> io::Result<()> {
    need_closed(profile)?;
    if read_or_empty(&profile.join("user.js"))?.lines().filter_map(pref_line).any(|(k, _)| k == pref) {
        return Err(io::Error::other(format!("Your own user.js sets {pref}. Remove that line there.")));
    }
    let path = profile.join("prefs.js");
    let text = read_or_empty(&path)?;
    write_atomic(&path, set_pref(&text, pref, None).as_bytes())
}

/// Per-site switches, stored exactly as Firefox's own shield button and popup prompt store them.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum SitePermission {
    TrackingProtectionOff,
    PopupsAllowed,
}

impl SitePermission {
    fn name(self) -> &'static str {
        match self {
            Self::TrackingProtectionOff => "trackingprotection",
            Self::PopupsAllowed => "popup",
        }
    }
}

fn sql(e: rusqlite::Error) -> io::Error {
    io::Error::other(format!("Firefox's site permissions could not be read: {e}"))
}

pub fn site_permission(profile: &Path, host: &str, p: SitePermission) -> io::Result<bool> {
    let file = profile.join("permissions.sqlite");
    if !file.exists() {
        return Ok(false);
    }
    let db = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(sql)?;
    db.busy_timeout(Duration::from_millis(500)).map_err(sql)?;
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM moz_perms WHERE origin = ?1 AND type = ?2 AND permission = 1)",
        params![format!("https://{host}"), p.name()],
        |r| r.get(0),
    )
    .map_err(sql)
}

pub fn set_site_permission(profile: &Path, host: &str, p: SitePermission, on: bool) -> io::Result<()> {
    need_closed(profile)?;
    let file = profile.join("permissions.sqlite");
    if !file.exists() {
        return Err(io::Error::other("Open Firefox once first, so it creates its permissions file."));
    }
    let mut db = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(sql)?;
    let origin = format!("https://{host}");
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as i64;
    let tx = db.transaction().map_err(sql)?;
    tx.execute("DELETE FROM moz_perms WHERE origin = ?1 AND type = ?2", params![origin, p.name()]).map_err(sql)?;
    if on {
        tx.execute(
            "INSERT INTO moz_perms (origin, type, permission, expireType, expireTime, modificationTime)
             VALUES (?1, ?2, 1, 0, 0, ?3)",
            params![origin, p.name(), now],
        )
        .map_err(sql)?;
    }
    tx.commit().map_err(sql)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("webfixer-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
    fn map(list: &[(&str, &str)]) -> BTreeMap<String, String> {
        list.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    /// Not a test by itself: tests/tweaks.e2e.mjs uses it to change a throwaway profile.
    #[test]
    #[ignore]
    fn e2e_apply() {
        use crate::tweaks::{Preset, TWEAKS};
        let p = profile().unwrap();
        let on = std::env::var("WEBFIXER_E2E").unwrap() == "maximum";
        assert!(TWEAKS.iter().any(|t| t.preset == Preset::Maximum));
        let wanted = TWEAKS.iter().filter(|_| on).map(|t| (t.pref.into(), t.value.into())).collect();
        apply(&p, &wanted).unwrap();
        for perm in [SitePermission::PopupsAllowed, SitePermission::TrackingProtectionOff] {
            set_site_permission(&p, "example.com", perm, on).unwrap();
        }
    }

    #[test]
    fn finds_the_installed_profile() {
        let ini = "[Profile1]\nName=default\nPath=Profiles/a.default\nDefault=1\n\n[Install308]\nDefault=Profiles/b.default-release\nLocked=1\n";
        assert_eq!(default_profile(ini).unwrap(), "Profiles/b.default-release");
        assert_eq!(default_profile("[Profile0]\nPath=P/a\nDefault=1\n").unwrap(), "P/a");
        assert_eq!(default_profile("[General]\nVersion=2\n"), None);
    }

    #[test]
    fn pref_lines() {
        assert_eq!(pref_line(r#"user_pref("a.b", true);"#), Some(("a.b", "true")));
        assert_eq!(pref_line("user_pref(\"a\", \"x, y); z\");\r\n"), Some(("a", "\"x, y); z\"")));
        assert_eq!(pref_line(r#"// user_pref("a", 1);"#), None);
        assert_eq!(pref_line("user_pref("), None);
    }

    #[test]
    fn apply_then_undo_restores_every_byte() {
        let p = temp("undo");
        let orig = p.join("originals.json");
        let prefs = "// Mozilla\r\n\r\nuser_pref(\"a\", 1);\r\nuser_pref(\"keep\", \"é, );\");\r\n";
        let user = "// mine\nuser_pref(\"a\", 5);\n// no newline at end";
        fs::write(p.join("prefs.js"), prefs).unwrap();
        fs::write(p.join("user.js"), user).unwrap();

        apply_with(&p, &map(&[("new", "true"), ("a", "9")]), &orig).unwrap();
        assert_eq!(active(&p).unwrap(), map(&[("new", "true"), ("a", "9")]));
        assert_eq!(super::prefs(&p).unwrap()["a"], "9");
        // Firefox copies user.js values into prefs.js when it runs.
        let ran = set_pref(&set_pref(prefs, "a", Some("9")), "new", Some("true"));
        fs::write(p.join("prefs.js"), ran).unwrap();

        // Dropping one tweak restores only that one.
        apply_with(&p, &map(&[("a", "9")]), &orig).unwrap();
        assert!(!super::prefs(&p).unwrap().contains_key("new"));
        assert_eq!(super::prefs(&p).unwrap()["a"], "9");

        apply_with(&p, &BTreeMap::new(), &orig).unwrap();
        let mut lines: Vec<_> = fs::read_to_string(p.join("prefs.js")).unwrap().lines().map(str::to_owned).collect();
        let mut want: Vec<_> = prefs.lines().map(str::to_owned).collect();
        lines.sort();
        want.sort();
        assert_eq!(lines, want);
        assert_eq!(fs::read_to_string(p.join("user.js")).unwrap().trim_end(), user);
        assert_eq!(fs::read_to_string(p.join("prefs.js.before-webfixer")).unwrap(), prefs);
        fs::remove_dir_all(p).unwrap();
    }

    #[test]
    fn empty_profile_leaves_no_files_behind() {
        let p = temp("empty");
        let orig = p.join("originals.json");
        apply_with(&p, &map(&[("x", "1")]), &orig).unwrap();
        apply_with(&p, &BTreeMap::new(), &orig).unwrap();
        assert!(!p.join("user.js").exists());
        fs::remove_dir_all(p).unwrap();
    }

    #[test]
    fn refuses_while_firefox_is_open() {
        use std::os::windows::fs::OpenOptionsExt;
        let p = temp("open");
        assert!(!running(&p));
        let lock = fs::OpenOptions::new().write(true).create(true).truncate(true).share_mode(0).open(p.join("parent.lock")).unwrap();
        assert!(running(&p));
        assert!(apply_with(&p, &map(&[("x", "1")]), &p.join("o.json")).is_err());
        assert!(!p.join("user.js").exists());
        drop(lock);
        assert!(!running(&p));
        fs::remove_dir_all(p).unwrap();
    }

    #[test]
    fn site_permissions_touch_one_site() {
        let p = temp("perms");
        let db = Connection::open(p.join("permissions.sqlite")).unwrap();
        db.execute_batch("CREATE TABLE moz_perms (id INTEGER PRIMARY KEY, origin TEXT, type TEXT, permission INTEGER, expireType INTEGER, expireTime INTEGER, modificationTime INTEGER);
            INSERT INTO moz_perms VALUES (1, 'https://b.com', 'popup', 1, 0, 0, 0)").unwrap();
        drop(db);
        use SitePermission::*;
        set_site_permission(&p, "a.com", PopupsAllowed, true).unwrap();
        assert!(site_permission(&p, "a.com", PopupsAllowed).unwrap());
        assert!(!site_permission(&p, "a.com", TrackingProtectionOff).unwrap());
        set_site_permission(&p, "a.com", PopupsAllowed, false).unwrap();
        assert!(!site_permission(&p, "a.com", PopupsAllowed).unwrap());
        assert!(site_permission(&p, "b.com", PopupsAllowed).unwrap());
        fs::remove_dir_all(p).unwrap();
    }
}
