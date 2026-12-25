//! Turns a HID report descriptor into WebHID's `HIDCollectionInfo` tree.
//! Follows https://wicg.github.io/webhid/ "parse the report descriptor".

use serde_json::{Value, json};

const MAX_DEPTH: usize = 32;

#[derive(Debug, Default)]
pub struct Report {
    pub id: u8,
    pub bits: usize,
    items: Vec<Value>,
}

#[derive(Debug, Default)]
pub struct Collection {
    pub usage_page: u16,
    pub usage: u16,
    kind: u8,
    children: Vec<Collection>,
    /// Indexed by `blocklist::Kind`.
    pub reports: [Vec<Report>; 3],
}

impl Collection {
    pub fn to_json(&self) -> Value {
        let reports = |list: &[Report]| -> Vec<Value> {
            list.iter().map(|r| json!({ "reportId": r.id, "items": r.items })).collect()
        };
        json!({
            "usagePage": self.usage_page,
            "usage": self.usage,
            "type": self.kind,
            "children": self.children.iter().map(Self::to_json).collect::<Vec<_>>(),
            "inputReports": reports(&self.reports[0]),
            "outputReports": reports(&self.reports[1]),
            "featureReports": reports(&self.reports[2]),
        })
    }
}

#[derive(Clone, Default)]
struct Global {
    usage_page: u16,
    logical_min: i32,
    logical_max: i32,
    physical_min: i32,
    physical_max: i32,
    unit_exponent: i8,
    unit: u32,
    report_size: u32,
    report_id: u8,
    report_count: u32,
}

#[derive(Default)]
struct Local {
    usages: Vec<u32>,
    min: Option<u32>,
    max: Option<u32>,
}

/// Unit exponents are stored as signed 4-bit numbers.
fn nibble(v: u32) -> i8 {
    let n = (v & 0xF) as i8;
    if n > 7 { n - 16 } else { n }
}

fn unit_system(unit: u32) -> &'static str {
    match unit & 0xF {
        0 => "none",
        1 => "si-linear",
        2 => "si-rotation",
        3 => "english-linear",
        4 => "english-rotation",
        0xF => "vendor-defined",
        _ => "reserved",
    }
}

fn report_item(flags: u32, g: &Global, l: &Local) -> Value {
    let bit = |n: u32| flags & (1 << n) != 0;
    let range = matches!((l.min, l.max), (Some(a), Some(b)) if a <= b);
    let mut item = json!({
        "isConstant": bit(0), "isArray": !bit(1), "isAbsolute": !bit(2), "wrap": bit(3),
        "isLinear": !bit(4), "hasPreferredState": !bit(5), "hasNull": bit(6),
        "isVolatile": bit(7), "isBufferedBytes": bit(8), "isRange": range,
        "reportSize": g.report_size, "reportCount": g.report_count,
        "unitExponent": g.unit_exponent, "unitSystem": unit_system(g.unit),
        "unitFactorLengthExponent": nibble(g.unit >> 4),
        "unitFactorMassExponent": nibble(g.unit >> 8),
        "unitFactorTimeExponent": nibble(g.unit >> 12),
        "unitFactorTemperatureExponent": nibble(g.unit >> 16),
        "unitFactorCurrentExponent": nibble(g.unit >> 20),
        "unitFactorLuminousIntensityExponent": nibble(g.unit >> 24),
        "logicalMinimum": g.logical_min, "logicalMaximum": g.logical_max,
        "physicalMinimum": g.physical_min, "physicalMaximum": g.physical_max,
        "strings": [],
    });
    if range {
        item["usageMinimum"] = json!(l.min);
        item["usageMaximum"] = json!(l.max);
    } else if !l.usages.is_empty() {
        item["usages"] = json!(l.usages);
    }
    item
}

/// Returns the top-level collections. Malformed input ends parsing early; it never panics.
pub fn parse(mut d: &[u8]) -> Vec<Collection> {
    let mut done = Vec::new();
    let mut open: Vec<Collection> = Vec::new();
    let mut g = Global::default();
    let mut stack: Vec<Global> = Vec::new();
    let mut l = Local::default();

    while let Some((&prefix, rest)) = d.split_first() {
        if prefix == 0xFE {
            // Long item: size byte, tag byte, data. None are defined; skip it.
            let Some(&len) = rest.first() else { break };
            let Some(next) = rest.get(2 + len as usize..) else { break };
            d = next;
            continue;
        }
        let size = [0, 1, 2, 4][(prefix & 3) as usize];
        let Some((data, next)) = rest.split_at_checked(size) else { break };
        d = next;
        let mut raw = [0u8; 4];
        raw[..size].copy_from_slice(data);
        let value = u32::from_le_bytes(raw);
        let signed = match size {
            1 => value as u8 as i8 as i32,
            2 => value as u16 as i16 as i32,
            _ => value as i32,
        };
        let usage = if size == 4 { value } else { (g.usage_page as u32) << 16 | value };

        match prefix & 0xFC {
            tag @ (0x80 | 0x90 | 0xB0) => {
                let kind = match tag { 0x80 => 0, 0x90 => 1, _ => 2 };
                let item = report_item(value, &g, &l);
                let bits = g.report_size as usize * g.report_count as usize;
                for c in &mut open {
                    let list = &mut c.reports[kind];
                    let at = list.iter().position(|r| r.id == g.report_id).unwrap_or_else(|| {
                        list.push(Report { id: g.report_id, ..Default::default() });
                        list.len() - 1
                    });
                    list[at].bits += bits;
                    list[at].items.push(item.clone());
                }
                l = Local::default();
            }
            0xA0 => {
                if open.len() == MAX_DEPTH {
                    break;
                }
                let usage = l.usages.first().copied().or(l.min).unwrap_or(0);
                open.push(Collection {
                    // A 4-byte usage carries its own page.
                    usage_page: if usage >> 16 != 0 { (usage >> 16) as u16 } else { g.usage_page },
                    usage: usage as u16,
                    kind: value as u8,
                    ..Default::default()
                });
                l = Local::default();
            }
            0xC0 => {
                if let Some(c) = open.pop() {
                    match open.last_mut() {
                        Some(parent) => parent.children.push(c),
                        None => done.push(c),
                    }
                }
                l = Local::default();
            }
            0x04 => g.usage_page = value as u16,
            0x14 => g.logical_min = signed,
            0x24 => g.logical_max = signed,
            0x34 => g.physical_min = signed,
            0x44 => g.physical_max = signed,
            0x54 => g.unit_exponent = nibble(value),
            0x64 => g.unit = value,
            0x74 => g.report_size = value.min(u16::MAX as u32),
            0x84 => g.report_id = value as u8,
            0x94 => g.report_count = value.min(u16::MAX as u32),
            0xA4 if stack.len() < MAX_DEPTH => stack.push(g.clone()),
            0xB4 => g = stack.pop().unwrap_or(g),
            0x08 => l.usages.push(usage),
            0x18 => l.min = Some(usage),
            0x28 => l.max = Some(usage),
            _ => {}
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Typical keyboard configuration interface: 64-byte reports, no report IDs.
    const VENDOR: &[u8] = &[
        0x06, 0x60, 0xFF, 0x09, 0x61, 0xA1, 0x01, // page FF60, usage 61, application
        0x09, 0x62, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x95, 0x40, 0x75, 0x08, 0x81, 0x02, // input
        0x09, 0x63, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x95, 0x40, 0x75, 0x08, 0x91, 0x02, // output
        0xC0,
    ];

    #[test]
    fn vendor_interface() {
        let c = parse(VENDOR);
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].usage_page, c[0].usage), (0xFF60, 0x61));
        assert_eq!((c[0].reports[0][0].id, c[0].reports[0][0].bits), (0, 512));
        let j = c[0].to_json();
        assert_eq!(j["type"], 1);
        let item = &j["outputReports"][0]["items"][0];
        assert_eq!(item["reportCount"], 64);
        assert_eq!(item["logicalMaximum"], 255);
        assert_eq!(item["usages"][0], 0xFF60_0063u32);
        assert_eq!(item["isArray"], false);
        assert!(item.get("usageMinimum").is_none());
    }

    #[test]
    fn report_ids_ranges_and_nesting() {
        let c = parse(&[
            0x05, 0x01, 0x09, 0x02, 0xA1, 0x01, 0x85, 0x03, 0x09, 0x01, 0xA1, 0x00, // mouse / pointer
            0x05, 0x09, 0x19, 0x01, 0x29, 0x05, 0x15, 0x00, 0x25, 0x01, 0x95, 0x05, 0x75, 0x01,
            0x81, 0x02, 0xC0, 0xC0, //
            0x06, 0x00, 0xFF, 0x09, 0x01, 0xA1, 0x01, 0x85, 0x04, 0x15, 0x81, 0x25, 0x7F, 0x75, 0x08,
            0x95, 0x02, 0x09, 0x02, 0xB1, 0x02, 0xC0,
        ]);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].reports[0][0].id, 3); // flattened into the top level
        let j = c[0].to_json();
        assert_eq!(j["children"][0]["usage"], 1);
        assert_eq!(j["inputReports"][0]["items"][0]["isRange"], true);
        assert_eq!(j["inputReports"][0]["items"][0]["usageMaximum"], 0x0009_0005);
        assert_eq!(c[1].reports[2][0].id, 4);
        assert_eq!(c[1].to_json()["featureReports"][0]["items"][0]["logicalMinimum"], -127);
    }

    #[test]
    fn garbage_never_panics() {
        for len in 0..VENDOR.len() {
            parse(&VENDOR[..len]);
        }
        parse(&[0xA1; 500]);
        parse(&[0xA4; 500]);
        parse(&[0xC0, 0xC0, 0xB4, 0xFE, 0xFF]);
        let mut x = 7u32;
        let noise: Vec<u8> = (0..20_000).map(|_| { x = x.wrapping_mul(1103515245).wrapping_add(12345); (x >> 16) as u8 }).collect();
        for chunk in noise.chunks(97) {
            parse(chunk);
        }
    }

    #[test]
    fn units() {
        assert_eq!(nibble(0xE), -2);
        assert_eq!(nibble(7), 7);
        assert_eq!(unit_system(0x11), "si-linear");
    }
}
