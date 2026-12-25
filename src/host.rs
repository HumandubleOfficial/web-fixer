//! The side Firefox starts: JSON messages on stdin and stdout.
//! https://developer.mozilla.org/docs/Mozilla/Add-ons/WebExtensions/Native_messaging

use crate::{
    blocklist::Kind,
    hid::{Hid, Interface, OpenDevice},
    state::{self, Grant},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, Read, Write},
    sync::{Arc, Mutex},
    time::Duration,
};

const MAX_MESSAGE: usize = 1024 * 1024;

pub fn read_message(r: &mut impl Read) -> io::Result<Option<Value>> {
    let mut len = [0u8; 4];
    match r.read_exact(&mut len) {
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        other => other?,
    }
    let len = u32::from_ne_bytes(len) as usize;
    if len > MAX_MESSAGE {
        return Err(io::Error::other("message too large"));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    serde_json::from_slice(&body).map(Some).map_err(io::Error::other)
}

pub fn write_message(w: &mut impl Write, v: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(v)?;
    w.write_all(&(body.len() as u32).to_ne_bytes())?;
    w.write_all(&body)?;
    w.flush()
}

fn emit(v: Value) {
    // Firefox closed the pipe: the main loop is about to end too.
    let _ = write_message(&mut io::stdout().lock(), &v);
}

struct Session {
    origin: String,
    open: HashMap<u32, OpenDevice>,
}

struct Host {
    hid: Hid,
    sessions: HashMap<u64, Session>,
    state: state::State,
}

fn allowed(grants: &[Grant], origin: &str, i: &Interface) -> bool {
    grants.iter().any(|g| {
        g.origin == origin && (g.vid, g.pid) == (i.vid, i.pid) && g.serial == i.serial && g.name == i.name
    })
}

/// Only pages Firefox treats as secure, and only on sites the user turned on.
fn site_enabled(state: &state::State, origin: &str) -> bool {
    let host = match origin.split_once("://") {
        Some(("https", h)) => h,
        Some(("http", h)) if h == "localhost" || h.starts_with("localhost:") => h,
        _ => return false,
    };
    let host = host.rsplit_once(':').map_or(host, |(h, _)| h);
    state.sites.get(host).is_some_and(|s| s.hid)
}

type Reply = Result<Value, &'static str>;

impl Host {
    fn origin(&self, session: u64) -> Result<&str, &'static str> {
        let origin = &self.sessions.get(&session).ok_or("SecurityError")?.origin;
        if site_enabled(&self.state, origin) { Ok(origin) } else { Err("SecurityError") }
    }

    fn devices(&self, origin: &str) -> Vec<Value> {
        let granted = |i: &&Interface| allowed(&self.state.grants, origin, i);
        self.hid.interfaces.iter().filter(granted).map(Interface::to_json).collect()
    }

    fn save(&mut self, change: impl FnOnce(&mut state::State)) -> Result<(), &'static str> {
        self.state = state::update(change).map_err(|_| "NetworkError")?;
        Ok(())
    }

    fn handle(&mut self, m: &Value) -> Reply {
        let session = m["session"].as_u64().ok_or("TypeError")?;
        let cmd = m["cmd"].as_str().ok_or("TypeError")?;
        if cmd == "hello" {
            let origin = m["origin"].as_str().ok_or("TypeError")?.to_owned();
            self.sessions.insert(session, Session { origin, open: HashMap::new() });
            return Ok(Value::Null);
        }
        if cmd == "end" {
            self.sessions.remove(&session);
            return Ok(Value::Null);
        }
        let origin = self.origin(session)?.to_owned();

        match cmd {
            "list" => return Ok(json!(self.devices(&origin))),
            "candidates" => {
                let empty = Vec::new();
                let include = m["filters"].as_array().ok_or("TypeError")?;
                let exclude = m["exclusionFilters"].as_array().unwrap_or(&empty);
                let mut found: Vec<Value> = Vec::new();
                for i in &self.hid.interfaces {
                    let wanted = (include.is_empty() || include.iter().any(|f| i.matches(f)))
                        && !exclude.iter().any(|f| i.matches(f));
                    if wanted && !found.iter().any(|f| f["key"] == i.physical) {
                        found.push(json!({
                            "key": i.physical, "name": i.name, "vendorId": i.vid, "productId": i.pid,
                        }));
                    }
                }
                return Ok(json!(found));
            }
            "grant" => {
                let key = m["key"].as_str().ok_or("TypeError")?;
                let new: Vec<Grant> = self
                    .hid
                    .interfaces
                    .iter()
                    .filter(|i| i.physical == key)
                    .map(|i| Grant {
                        origin: origin.clone(),
                        vid: i.vid,
                        pid: i.pid,
                        name: i.name.clone(),
                        serial: i.serial.clone(),
                    })
                    .collect();
                self.save(|s| {
                    for g in new {
                        if !s.grants.contains(&g) {
                            s.grants.push(g);
                        }
                    }
                })?;
                let chosen = self.hid.interfaces.iter().filter(|i| i.physical == key);
                return Ok(json!(chosen.map(Interface::to_json).collect::<Vec<_>>()));
            }
            _ => {}
        }

        let id = m["device"].as_u64().and_then(|d| u32::try_from(d).ok()).ok_or("TypeError")?;
        let device = self.hid.get(id).ok_or("NetworkError")?;
        // Checked on every command, so removing access in the app takes effect at once.
        if !allowed(&self.state.grants, &origin, device) {
            return Err("NotAllowedError");
        }
        let (vid, pid) = (device.vid, device.pid);
        let open = &mut self.sessions.get_mut(&session).ok_or("SecurityError")?.open;
        let rid = || m["reportId"].as_u64().and_then(|r| u8::try_from(r).ok()).ok_or("TypeError");

        match cmd {
            "open" => {
                if open.contains_key(&id) {
                    return Err("InvalidStateError");
                }
                let dev = self.hid.open(id, move |rid, data| {
                    emit(json!({
                        "event": "input", "session": session, "device": id,
                        "reportId": rid, "data": STANDARD.encode(data),
                    }));
                })?;
                open.insert(id, dev);
                Ok(Value::Null)
            }
            "close" => {
                open.remove(&id);
                Ok(Value::Null)
            }
            "forget" => {
                for s in self.sessions.values_mut().filter(|s| s.origin == origin) {
                    s.open.retain(|d, _| {
                        self.hid.get(*d).is_some_and(|i| (i.vid, i.pid) != (vid, pid))
                    });
                }
                self.save(|s| s.grants.retain(|g| !(g.origin == origin && (g.vid, g.pid) == (vid, pid))))?;
                Ok(Value::Null)
            }
            "send" | "sendFeature" => {
                let dev = open.get(&id).ok_or("InvalidStateError")?;
                let data = STANDARD.decode(m["data"].as_str().ok_or("TypeError")?).map_err(|_| "TypeError")?;
                let kind = if cmd == "send" { Kind::Output } else { Kind::Feature };
                self.hid.send(dev, id, kind, rid()?, &data)?;
                Ok(Value::Null)
            }
            "getFeature" => {
                let dev = open.get(&id).ok_or("InvalidStateError")?;
                Ok(json!(STANDARD.encode(self.hid.get_feature(dev, id, rid()?)?)))
            }
            _ => Err("TypeError"),
        }
    }

    /// Picks up changes made in the app window, and devices plugged in or out.
    fn tick(&mut self) {
        if let Ok(new) = state::load()
            && new != self.state
        {
            self.state = new;
            emit(json!({ "event": "sites", "sites": self.state.sites }));
            for s in self.sessions.values_mut() {
                let on = site_enabled(&self.state, &s.origin);
                s.open.retain(|d, _| {
                    on && self.hid.get(*d).is_some_and(|i| allowed(&self.state.grants, &s.origin, i))
                });
            }
        }
        if self.sessions.is_empty() {
            return;
        }
        let Ok((added, gone)) = self.hid.refresh() else { return };
        for (sid, s) in &mut self.sessions {
            if !site_enabled(&self.state, &s.origin) {
                continue;
            }
            for i in &gone {
                s.open.remove(&i.id);
                if allowed(&self.state.grants, &s.origin, i) {
                    emit(json!({ "event": "disconnect", "session": sid, "device": i.id }));
                }
            }
            for i in added.iter().filter_map(|id| self.hid.get(*id)) {
                if allowed(&self.state.grants, &s.origin, i) {
                    emit(json!({ "event": "connect", "session": sid, "info": i.to_json() }));
                }
            }
        }
    }
}

pub fn run() -> io::Result<()> {
    let host = Host {
        hid: Hid::new().map_err(io::Error::other)?,
        sessions: HashMap::new(),
        state: state::load()?,
    };
    emit(json!({ "event": "sites", "sites": host.state.sites }));
    let host = Arc::new(Mutex::new(host));

    let ticker = host.clone();
    // shortcut: rescans once a second while a site is connected, switch to CM_Register_Notification if that shows up in CPU use
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(1));
            ticker.lock().unwrap().tick();
        }
    });

    let mut stdin = io::stdin().lock();
    while let Some(m) = read_message(&mut stdin)? {
        let reply = host.lock().unwrap().handle(&m);
        emit(match reply {
            Ok(v) => json!({ "id": m["id"], "ok": v }),
            Err(e) => json!({ "id": m["id"], "error": e }),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framing_round_trip_and_limits() {
        let mut buf = Vec::new();
        write_message(&mut buf, &json!({"a": "ü"})).unwrap();
        write_message(&mut buf, &json!(2)).unwrap();
        let mut r = &buf[..];
        assert_eq!(read_message(&mut r).unwrap(), Some(json!({"a": "ü"})));
        assert_eq!(read_message(&mut r).unwrap(), Some(json!(2)));
        assert_eq!(read_message(&mut r).unwrap(), None);
        assert!(read_message(&mut &u32::MAX.to_ne_bytes()[..]).is_err());
        assert!(read_message(&mut &[5, 0, 0, 0, b'{'][..]).is_err());
    }

    #[test]
    fn only_enabled_secure_sites() {
        let mut s = state::State::default();
        s.sites.insert("a.com".into(), state::Site { hid: true, ..Default::default() });
        s.sites.insert("localhost".into(), state::Site { hid: true, ..Default::default() });
        s.sites.insert("off.com".into(), state::Site { chrome: true, ..Default::default() });
        assert!(site_enabled(&s, "https://a.com"));
        assert!(site_enabled(&s, "https://a.com:8443"));
        assert!(site_enabled(&s, "http://localhost:8080"));
        for bad in ["http://a.com", "https://b.a.com", "https://off.com", "null", "https://a.com.evil.net", "http://localhost.evil.net"] {
            assert!(!site_enabled(&s, bad), "{bad}");
        }
    }
}
