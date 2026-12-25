//! Finds HID devices and moves reports. Blocked collections never leave this module.

use crate::{
    blocklist::{Kind, collection_blocked, report_blocked},
    descriptor::{self, Collection},
};
use hidapi::{HidApi, HidDevice, HidResult};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    ffi::CString,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub struct Part {
    path: CString,
    info: Collection,
}

/// One HID interface: what WebHID calls a HIDDevice.
pub struct Interface {
    pub id: u32,
    /// Shared by all interfaces of one physical device.
    pub physical: String,
    pub vid: u16,
    pub pid: u16,
    pub name: String,
    pub serial: String,
    uses_ids: bool,
    parts: Vec<Part>,
}

/// Windows lists every top-level collection as its own device. Strip the collection number
/// (`&col02` and the trailing `&0001`) so all parts of one interface share a key.
fn interface_key(path: &str) -> String {
    let path = path.to_ascii_lowercase();
    let mut parts: Vec<&str> = path.split('#').collect();
    if parts.len() >= 3 {
        if let Some(at) = parts[1].rfind("&col") {
            parts[1] = &parts[1][..at];
        }
        if let Some(at) = parts[2].rfind('&') {
            parts[2] = &parts[2][..at];
        }
    }
    parts.join("#")
}

impl Interface {
    pub fn to_json(&self) -> Value {
        json!({
            "device": self.id, "vendorId": self.vid, "productId": self.pid, "productName": self.name,
            "usesReportIds": self.uses_ids,
            "collections": self.parts.iter().map(|p| p.info.to_json()).collect::<Vec<_>>(),
        })
    }

    /// `filter` is a WebHID HIDDeviceFilter.
    pub fn matches(&self, filter: &Value) -> bool {
        let want = |k: &str, have: u16| filter.get(k).is_none_or(|v| v.as_u64() == Some(have as u64));
        want("vendorId", self.vid)
            && want("productId", self.pid)
            && (filter.get("usagePage").is_none()
                || self.parts.iter().any(|p| {
                    want("usagePage", p.info.usage_page) && want("usage", p.info.usage)
                }))
    }

    /// Finds the collection that owns a report, and that report type's largest size in bytes.
    fn route(&self, kind: Kind, report_id: u8) -> Result<(usize, usize), &'static str> {
        if self.uses_ids != (report_id != 0) {
            return Err("TypeError");
        }
        let at = self
            .parts
            .iter()
            .position(|p| p.info.reports[kind as usize].iter().any(|r| r.id == report_id))
            .ok_or("NetworkError")?;
        let info = &self.parts[at].info;
        if report_blocked(self.vid, info.usage_page, kind, report_id) {
            return Err("NotAllowedError");
        }
        let max = info.reports[kind as usize].iter().map(|r| r.bits.div_ceil(8)).max().unwrap_or(0);
        Ok((at, max))
    }
}

pub struct Hid {
    api: HidApi,
    ids: HashMap<String, u32>,
    pub interfaces: Vec<Interface>,
}

impl Hid {
    pub fn new() -> HidResult<Self> {
        let mut hid = Self { api: HidApi::new()?, ids: HashMap::new(), interfaces: Vec::new() };
        hid.refresh()?;
        Ok(hid)
    }

    /// Rescans. Returns interfaces that appeared and those that went away.
    pub fn refresh(&mut self) -> HidResult<(Vec<u32>, Vec<Interface>)> {
        self.api.refresh_devices()?;
        let mut groups: HashMap<String, Vec<&hidapi::DeviceInfo>> = HashMap::new();
        for d in self.api.device_list() {
            if !collection_blocked(d.vendor_id(), d.product_id(), d.usage_page(), d.usage()) {
                groups.entry(interface_key(&d.path().to_string_lossy())).or_default().push(d);
            }
        }

        let next_id = self.ids.len() as u32 + 1;
        let live: Vec<u32> = groups.keys().filter_map(|k| self.ids.get(k).copied()).collect();
        let (kept, gone): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.interfaces).into_iter().partition(|i| live.contains(&i.id));
        self.interfaces = kept;

        let mut added = Vec::new();
        let mut fresh = 0;
        for (key, mut infos) in groups {
            if self.ids.get(&key).is_some_and(|id| self.interfaces.iter().any(|i| i.id == *id)) {
                continue;
            }
            infos.sort_by_key(|d| d.path().to_owned());
            let mut parts = Vec::new();
            let mut container = String::new();
            for d in &infos {
                // In use exclusively by another program, or just unplugged: leave it out.
                let Ok(dev) = self.api.open_path(d.path()) else { continue };
                let mut buf = vec![0u8; 16384];
                let Ok(n) = dev.get_report_descriptor(&mut buf) else { continue };
                if container.is_empty() && let Ok(g) = dev.get_container_id() {
                    container = format!("{:x}-{:x}-{:x}-{:x?}", g.data1, g.data2, g.data3, g.data4);
                }
                for info in descriptor::parse(&buf[..n]) {
                    // Check again on the parsed values, not only on what Windows listed.
                    if !collection_blocked(d.vendor_id(), d.product_id(), info.usage_page, info.usage) {
                        parts.push(Part { path: d.path().to_owned(), info });
                    }
                }
            }
            let Some(d) = infos.first() else { continue };
            if parts.is_empty() {
                continue;
            }
            let id = *self.ids.entry(key).or_insert_with(|| {
                fresh += 1;
                next_id + fresh - 1
            });
            added.push(id);
            self.interfaces.push(Interface {
                id,
                physical: format!("{container}/{:04x}:{:04x}", d.vendor_id(), d.product_id()),
                vid: d.vendor_id(),
                pid: d.product_id(),
                name: d.product_string().unwrap_or("").to_owned(),
                serial: d.serial_number().unwrap_or("").to_owned(),
                uses_ids: parts.iter().any(|p| p.info.reports.iter().flatten().any(|r| r.id != 0)),
                parts,
            });
        }
        self.interfaces.sort_by_key(|i| i.id);
        Ok((added, gone))
    }

    pub fn get(&self, id: u32) -> Option<&Interface> {
        self.interfaces.iter().find(|i| i.id == id)
    }

    /// Opens every allowed collection. `on_input` runs on reader threads.
    pub fn open(
        &self,
        id: u32,
        on_input: impl Fn(u8, &[u8]) + Send + Sync + 'static,
    ) -> Result<OpenDevice, &'static str> {
        let i = self.get(id).ok_or("NetworkError")?;
        let on_input = Arc::new(on_input);
        let stop = Arc::new(AtomicBool::new(false));
        let mut handles = Vec::new();
        for part in &i.parts {
            // Separate handles, so a waiting read never delays a write.
            let writer = self.api.open_path(&part.path).ok();
            if !part.info.reports[Kind::Input as usize].is_empty()
                && let Ok(reader) = self.api.open_path(&part.path)
            {
                let (stop, on_input) = (stop.clone(), on_input.clone());
                let (uses_ids, vid, page) = (i.uses_ids, i.vid, part.info.usage_page);
                std::thread::spawn(move || {
                    let mut buf = vec![0u8; 65536];
                    while !stop.load(Ordering::Relaxed) {
                        match reader.read_timeout(&mut buf, 100) {
                            Ok(0) => {}
                            Ok(n) => {
                                let (rid, data) = if uses_ids { (buf[0], &buf[1..n]) } else { (0, &buf[..n]) };
                                if !report_blocked(vid, page, Kind::Input, rid) {
                                    on_input(rid, data);
                                }
                            }
                            Err(_) => break, // unplugged; the rescan reports it
                        }
                    }
                });
            }
            handles.push(writer);
        }
        if handles.iter().all(Option::is_none) {
            return Err("NetworkError");
        }
        Ok(OpenDevice { handles, stop })
    }

    pub fn send(&self, dev: &OpenDevice, id: u32, kind: Kind, rid: u8, data: &[u8]) -> Result<(), &'static str> {
        let (at, max) = self.get(id).ok_or("NetworkError")?.route(kind, rid)?;
        if data.len() > max {
            return Err("NetworkError"); // hidapi would silently cut it short
        }
        let handle = dev.handles[at].as_ref().ok_or("NetworkError")?;
        let report = [&[rid], data].concat();
        match kind {
            Kind::Output => handle.write(&report).map(drop),
            _ => handle.send_feature_report(&report),
        }
        .map_err(|_| "NetworkError")
    }

    pub fn get_feature(&self, dev: &OpenDevice, id: u32, rid: u8) -> Result<Vec<u8>, &'static str> {
        let i = self.get(id).ok_or("NetworkError")?;
        let (at, max) = i.route(Kind::Feature, rid)?;
        let handle = dev.handles[at].as_ref().ok_or("NetworkError")?;
        let mut buf = vec![0u8; max + 1];
        buf[0] = rid;
        let n = handle.get_feature_report(&mut buf).map_err(|_| "NetworkError")?.min(buf.len());
        // WebHID keeps the report ID byte only when the device uses report IDs.
        Ok(buf[if i.uses_ids { 0 } else { 1.min(n) }..n].to_vec())
    }
}

pub struct OpenDevice {
    /// Same order as `Interface::parts`.
    handles: Vec<Option<HidDevice>>,
    stop: Arc<AtomicBool>,
}

impl Drop for OpenDevice {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(page: u16, usage: u16, output_id: u8) -> Part {
        let id = [0x85, output_id];
        let body = [
            &[0x06, page as u8, (page >> 8) as u8, 0x09, usage as u8, 0xA1, 0x01][..],
            if output_id == 0 { &[] } else { &id },
            &[0x75, 0x08, 0x95, 0x20, 0x09, 0x01, 0x91, 0x02, 0xC0],
        ]
        .concat();
        Part { path: CString::default(), info: descriptor::parse(&body).remove(0) }
    }

    fn device(vid: u16, parts: Vec<Part>, uses_ids: bool) -> Interface {
        let (name, serial, physical) = Default::default();
        Interface { id: 1, physical, vid, pid: 0x2201, name, serial, uses_ids, parts }
    }

    #[test]
    fn collections_of_one_interface_share_a_key() {
        let a = interface_key(r"\\?\HID#VID_1CA5&PID_2201&MI_01&Col01#8&1a2b&0&0000#{4d1e55b2}");
        let b = interface_key(r"\\?\hid#vid_1ca5&pid_2201&mi_01&col02#8&1a2b&0&0001#{4d1e55b2}");
        assert_eq!(a, b);
        // another interface, and a second identical keyboard
        assert_ne!(a, interface_key(r"\\?\hid#vid_1ca5&pid_2201&mi_02#8&1a2b&0&0000#{4d1e55b2}"));
        assert_ne!(a, interface_key(r"\\?\hid#vid_1ca5&pid_2201&mi_01&col01#8&9f9f&0&0000#{4d1e55b2}"));
        interface_key("not a path");
    }

    #[test]
    fn filters() {
        let d = device(0x1CA5, vec![part(0xFFA0, 1, 0), part(0xFFB0, 2, 0)], false);
        assert!(d.matches(&json!({})));
        assert!(d.matches(&json!({"vendorId": 0x1CA5, "usagePage": 0xFFB0})));
        assert!(!d.matches(&json!({"vendorId": 0x1CA6})));
        // page and usage must match in the same collection
        assert!(!d.matches(&json!({"usagePage": 0xFFA0, "usage": 2})));
        assert!(!d.matches(&json!({"vendorId": "x"})));
    }

    #[test]
    fn reports_go_to_the_owning_collection() {
        let d = device(0x1CA5, vec![part(0xFFA0, 1, 4), part(0xFFB0, 1, 5)], true);
        assert_eq!(d.route(Kind::Output, 5), Ok((1, 32)));
        assert_eq!(d.route(Kind::Output, 9), Err("NetworkError"));
        assert_eq!(d.route(Kind::Output, 0), Err("TypeError"));
        let jabra = device(0x0B0E, vec![part(0xFF00, 1, 5)], true);
        assert_eq!(jabra.route(Kind::Output, 5), Err("NotAllowedError"));
    }
}
