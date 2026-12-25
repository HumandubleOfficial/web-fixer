//! The Firefox settings Web Fixer offers. Values are written as they appear in prefs.js.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Preset {
    Balanced,
    Maximum,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Group {
    Speed,
    Safety,
    Privacy,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Self::Speed => "Speed",
            Self::Safety => "Safety",
            Self::Privacy => "Privacy",
        }
    }
}

pub struct Tweak {
    pub pref: &'static str,
    pub value: &'static str,
    /// The lowest preset that includes it.
    pub preset: Preset,
    pub group: Group,
    pub title: &'static str,
    pub what: &'static str,
    pub risk: &'static str,
}

use Group::{Privacy, Safety, Speed};
use Preset::{Balanced, Maximum};

/// Every pref was checked against Firefox 162.
pub const TWEAKS: &[Tweak] = &[
    Tweak {
        pref: "dom.security.https_only_mode", value: "true", preset: Balanced, group: Safety,
        title: "Always use secure connections",
        what: "Upgrades every site to HTTPS and asks before opening one that can't.",
        risk: "Old sites without HTTPS show a warning page you can click through.",
    },
    Tweak {
        pref: "privacy.globalprivacycontrol.enabled", value: "true", preset: Balanced, group: Privacy,
        title: "Tell sites not to sell your data",
        what: "Sends the Global Privacy Control signal, which some laws make sites respect.",
        risk: "",
    },
    Tweak {
        pref: "browser.uitour.enabled", value: "false", preset: Balanced, group: Safety,
        title: "Block Mozilla pages from controlling Firefox",
        what: "Turns off the tour feature that lets some web pages open menus in Firefox.",
        risk: "Mozilla's guided tours stop working.",
    },
    Tweak {
        pref: "security.tls.enable_0rtt_data", value: "false", preset: Balanced, group: Safety,
        title: "Refuse replayable early data",
        what: "Stops a connection shortcut whose first request an attacker could repeat.",
        risk: "Reconnecting to some sites takes one extra round trip.",
    },
    Tweak {
        pref: "security.ssl.treat_unsafe_negotiation_as_broken", value: "true", preset: Balanced, group: Safety,
        title: "Warn about outdated encryption",
        what: "Marks the padlock when a server lacks a fix for an old attack.",
        risk: "",
    },
    Tweak {
        pref: "network.http.max-persistent-connections-per-server", value: "10", preset: Balanced, group: Speed,
        title: "More downloads at once per site",
        what: "Raises the limit from 6 to 10. In our test, an older site with 90 files loaded in 592 ms instead of 971 ms.",
        risk: "Modern HTTP/2 and HTTP/3 sites see no change.",
    },
    Tweak {
        pref: "browser.contentblocking.category", value: "\"strict\"", preset: Maximum, group: Privacy,
        title: "Strict tracking protection",
        what: "Blocks known trackers in every window. In our test CNN loaded in half the time, but some other news sites got slower.",
        risk: "Can hide embedded videos, comments or sign-in buttons. Turn it off per site in the Sites tab.",
    },
    Tweak {
        pref: "signon.autofillForms", value: "false", preset: Maximum, group: Safety,
        title: "Don't fill passwords automatically",
        what: "Waits for you to click a login field, so hidden forms can't collect passwords.",
        risk: "One extra click when signing in.",
    },
    Tweak {
        pref: "pdfjs.enableScripting", value: "false", preset: Maximum, group: Safety,
        title: "No scripts inside PDFs",
        what: "Stops PDF files from running code in the built-in viewer.",
        risk: "Some fillable PDF forms stop calculating totals.",
    },
    Tweak {
        pref: "network.IDN_show_punycode", value: "true", preset: Maximum, group: Safety,
        title: "Expose lookalike addresses",
        what: "Shows foreign-letter addresses in raw form, so a fake \u{201c}apple.com\u{201d} stands out.",
        risk: "Real addresses in other alphabets become hard to read.",
    },
    Tweak {
        pref: "security.ssl.require_safe_negotiation", value: "true", preset: Maximum, group: Safety,
        title: "Refuse outdated encryption",
        what: "Blocks servers that lack the fix, instead of only warning.",
        risk: "A few older sites won't open at all.",
    },
    Tweak {
        pref: "security.cert_pinning.enforcement_level", value: "2", preset: Maximum, group: Safety,
        title: "Strict certificate pinning",
        what: "Rejects unexpected certificates on sites that declare which ones they use.",
        risk: "Breaks some sites if your antivirus inspects HTTPS traffic.",
    },
];

/// Existing settings that slow Firefox down, break sites or weaken it.
pub const PROBLEMS: &[(&str, &str, &str)] = &[
    ("layers.acceleration.disabled", "true", "Graphics acceleration is off, which makes Firefox slower."),
    ("gfx.webrender.software", "true", "Pages are drawn without your graphics card, which is slower."),
    ("browser.cache.disk.enable", "false", "The disk cache is off, so sites download again after a restart."),
    ("javascript.options.ion", "false", "The fast JavaScript engine is off, which makes heavy sites slow."),
    ("privacy.resistFingerprinting", "true", "Fingerprint resistance breaks many sites, time zones and Google sign-in checks."),
    ("extensions.webcompat.enable_shims", "false", "Mozilla's own fixes for blocked trackers are off, so more sites break."),
    ("browser.safebrowsing.malware.enabled", "false", "Warnings about dangerous sites are off."),
    ("browser.safebrowsing.phishing.enabled", "false", "Warnings about fake sites are off."),
    ("security.OCSP.enabled", "0", "Checks for cancelled certificates are off."),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_sane() {
        for (n, t) in TWEAKS.iter().enumerate() {
            assert!(!TWEAKS[..n].iter().any(|o| o.pref == t.pref), "{} twice", t.pref);
            // A tweak must never create something the health check complains about.
            assert!(!PROBLEMS.iter().any(|p| p.0 == t.pref && p.1 == t.value), "{}", t.pref);
        }
    }
}
