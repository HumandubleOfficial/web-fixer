//! Fixes a site can get, and sites confirmed to need one.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fix {
    Hid,
    Chrome,
    Files,
    Scroll,
    Popups,
    TrackingOff,
}

impl Fix {
    pub const ALL: [Self; 6] = [Self::Hid, Self::Chrome, Self::Files, Self::Scroll, Self::Popups, Self::TrackingOff];

    pub fn title(self) -> &'static str {
        match self {
            Self::Hid => "Keyboard and device access",
            Self::Chrome => "Act as Chrome",
            Self::Files => "Open files and folders",
            Self::Scroll => "Unlock scrolling",
            Self::Popups => "Allow popups",
            Self::TrackingOff => "Turn off tracking protection",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::Hid => "Lets the site find a keyboard, mouse or controller. You still choose which one it gets.",
            Self::Chrome => "Tells the site you use Chrome. It can cause extra robot checks, and a few sites get worse.",
            Self::Files => "Gives the site Chrome's open and save windows. Folders open read-only, and saving downloads a copy.",
            Self::Scroll => "For a page that's stuck after a popup or cookie banner failed to appear.",
            Self::Popups => "For sign-in windows and video calls that never open.",
            Self::TrackingOff => "For missing videos, comments or sign-in buttons. Trackers on this site can then follow you.",
        }
    }
}

pub struct Known {
    pub host: &'static str,
    pub name: &'static str,
    pub fix: Fix,
}

const fn hid(host: &'static str, name: &'static str) -> Known {
    Known { host, name, fix: Fix::Hid }
}
const fn chrome(host: &'static str, name: &'static str) -> Known {
    Known { host, name, fix: Fix::Chrome }
}

/// Every entry was opened in Firefox 162 with the fix off and on. For `Hid` that proves the site
/// finds WebHID; only the GravaStar V75 was tested with real hardware.
pub const KNOWN: &[Known] = &[
    hid("hub.gravastar1.com", "GravaStar V series"),
    hid("support.gravastar.com", "GravaStar K series"),
    hid("launcher.keychron.com", "Keychron Launcher"),
    hid("wootility.io", "Wooting Wootility"),
    hid("usevia.app", "VIA keyboards"),
    hid("vial.rocks", "Vial keyboards"),
    hid("drunkdeer-antler.com", "DrunkDeer Antler"),
    hid("www.qmk.top", "qmk.top web driver"),
    hid("hub.fgg.com.cn", "MADLIONS and Fierce Gaming Gear"),
    hid("hid.irok.cc", "IROK Utility"),
    hid("hid.carotmas.com", "CAROTMAS Utility"),
    hid("nd104.chilkey.com", "Chilkey ND104"),
    hid("www.scyrox.net", "Scyrox mice"),
    Known { host: "demo.logseq.com", name: "Logseq web", fix: Fix::Files },
    chrome("school.apple.com", "Apple School Manager"),
    chrome("ti84evo.ti.com", "TI-84 Evo calculator"),
    chrome("84plusce.ti.com", "TI-84 Plus CE calculator"),
    chrome("guest.lifesize.com", "Lifesize meetings"),
    chrome("wales.nhs.attendanywhere.com", "NHS Wales video clinics"),
    chrome("www.eiger.io", "Markforged Eiger"),
    chrome("meragana.com", "MeraGana player"),
    chrome("userstyles.org", "Userstyles"),
    chrome("xn--crnicasguayana-mob.info", "Crónicas de Guayana"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_are_valid_and_unique() {
        for (n, k) in KNOWN.iter().enumerate() {
            assert_eq!(crate::state::host_of(k.host).as_deref(), Some(k.host));
            assert!(!KNOWN[..n].iter().any(|o| o.host == k.host), "{} twice", k.host);
        }
    }
}
