//! Collections and reports no website may ever touch.
//! Source: https://github.com/WICG/webhid/blob/main/blocklist.txt

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Input = 0,
    Output = 1,
    Feature = 2,
}

/// True when the whole top-level collection is off limits.
pub fn collection_blocked(vid: u16, pid: u16, usage_page: u16, usage: u16) -> bool {
    matches!(
        (usage_page, usage),
        (0xF1D0, _) // FIDO security keys
            | (0x0001, 0x0002) // mouse
            | (0x0001, 0x0006) // keyboard
            | (0x0001, 0x0007) // keypad
            | (0x0001, 0x0080) // system control
    ) || (vid, pid) == (0x1D50, 0x60FC) // OnlyKey
}

/// True when one report inside an otherwise allowed collection is off limits.
pub fn report_blocked(vid: u16, usage_page: u16, kind: Kind, report_id: u8) -> bool {
    // Jabra proprietary functionality
    vid == 0x0B0E && usage_page == 0xFF00 && kind == Kind::Output && report_id == 0x05
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_mice_and_security_keys_are_blocked() {
        for (page, usage) in [(1, 2), (1, 6), (1, 7), (1, 0x80), (0xF1D0, 1), (0xF1D0, 99)] {
            assert!(collection_blocked(0x1CA5, 0x2201, page, usage), "{page:x}:{usage:x}");
        }
        assert!(collection_blocked(0x1D50, 0x60FC, 0xFF00, 1));
    }

    #[test]
    fn vendor_collections_are_allowed() {
        assert!(!collection_blocked(0x1CA5, 0x2201, 0xFFA0, 1));
        assert!(!collection_blocked(0x1D50, 0x60FD, 0xFF00, 1));
        // usage 6 only means "keyboard" on the Generic Desktop page
        assert!(!collection_blocked(0x1CA5, 0x2201, 0xFF00, 6));
    }

    #[test]
    fn jabra_rule_is_exact() {
        assert!(report_blocked(0x0B0E, 0xFF00, Kind::Output, 5));
        assert!(!report_blocked(0x0B0E, 0xFF00, Kind::Input, 5));
        assert!(!report_blocked(0x0B0E, 0xFF00, Kind::Output, 6));
    }
}
