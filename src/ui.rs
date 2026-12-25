//! The app window.

use crate::{
    firefox::{self, SitePermission},
    install,
    state::{self, Request, State},
    tweaks::{PROBLEMS, Preset, TWEAKS},
};
use eframe::egui::{self, Color32, RichText, Ui};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::PathBuf,
    process::Command,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const ACCENT: Color32 = Color32::from_rgb(0xB0, 0x43, 0x12);

/// Sites that need WebHID. Each was opened in Firefox 162 with the fix off and on.
const KNOWN_HID: &[(&str, &str)] = &[
    ("hub.gravastar1.com", "GravaStar V series"),
    ("support.gravastar.com", "GravaStar K series"),
    ("launcher.keychron.com", "Keychron"),
    ("wootility.io", "Wooting"),
    ("usevia.app", "VIA keyboards"),
    ("vial.rocks", "Vial keyboards"),
    ("drunkdeer-antler.com", "DrunkDeer"),
    ("www.qmk.top", "qmk.top web driver"),
];

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Sites,
    Tweaks,
    Devices,
}

/// Everything read from disk, refreshed once a second.
#[derive(Default)]
struct Snapshot {
    state: State,
    profile: Option<PathBuf>,
    profile_error: String,
    firefox_open: bool,
    helper_connected: bool,
    prefs: BTreeMap<String, String>,
    active: BTreeMap<String, String>,
    popups: bool,
    tracking_off: bool,
}

struct App {
    tab: Tab,
    address: String,
    site: Option<String>,
    chosen: BTreeSet<&'static str>,
    now: Snapshot,
    read_at: Option<Instant>,
    message: Option<(bool, String)>,
    _claim: Option<fs::File>,
}

/// What a finding means, and what to do about it.
fn explain(kind: &str, detail: &str) -> (String, &'static str) {
    match kind {
        "webhid" => ("This site needs keyboard or device access (WebHID), which Firefox doesn't include.".into(),
            "Turn on \u{201c}Keyboard and device access\u{201d} below, then reload the page."),
        "webusb" => ("This site can use WebUSB, which Firefox doesn't include.".into(),
            "If a device feature fails, use \u{201c}Open in Edge\u{201d}."),
        "bluetooth" => ("This site can use Web Bluetooth, which Firefox doesn't include.".into(),
            "If a device feature fails, use \u{201c}Open in Edge\u{201d}."),
        "chrome" => (format!("The page says: \u{201c}{detail}\u{201d}."),
            "If it refuses to work, turn on \u{201c}Act as Chrome\u{201d} and reload."),
        "scroll" => ("Scrolling is locked although the page is longer than the window.".into(),
            "If no popup is showing, turn on \u{201c}Restore scrolling\u{201d}."),
        "tracking" => (format!("Tracking protection blocked: {detail}."),
            "If something is missing, turn tracking protection off for this site."),
        "addon" => (format!("Something else blocked: {detail}."),
            "This is usually an ad blocker. Turn it off for this site and reload to find out."),
        "google" => ("This page uses Google sign-in.".into(),
            "If the sign-in window doesn't open or stays blank, allow popups. If that isn't enough, turn tracking protection off here."),
        "google-coop" => ("Google sign-in may never finish here, because the site cuts itself off from the sign-in window (COOP: same-origin).".into(),
            "This is a mistake on the site. Use another sign-in method, or report it to the site."),
        "failed" => ("The page didn't open, so it couldn't be checked.".into(),
            "Check the address and your connection, then try again."),
        "unread" => (format!("{detail} script file(s) could not be read, so this check may have missed something."), ""),
        _ => (kind.into(), ""),
    }
}

fn next_id() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, claim: Option<fs::File>) -> Self {
        // Windows' own font, so the app looks at home. egui's font still fills any gaps.
        if let Ok(font) = fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert("segoe".into(), egui::FontData::from_owned(font).into());
            fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "segoe".into());
            cc.egui_ctx.set_fonts(fonts);
        }
        cc.egui_ctx.all_styles_mut(|s| {
            for font in s.text_styles.values_mut() {
                font.size *= 1.12;
            }
            s.spacing.item_spacing = egui::vec2(8.0, 7.0);
            s.spacing.button_padding = egui::vec2(11.0, 5.0);
            // egui's default grey is too faint to read comfortably.
            let dark = s.visuals.dark_mode;
            s.visuals.widgets.noninteractive.fg_stroke.color = Color32::from_gray(if dark { 222 } else { 35 });
            s.visuals.weak_text_color = Some(Color32::from_gray(if dark { 172 } else { 88 }));
            s.visuals.selection.bg_fill = ACCENT;
            s.visuals.selection.stroke.color = Color32::WHITE;
        });
        let mut app = Self {
            tab: Tab::Sites,
            address: String::new(),
            site: None,
            chosen: BTreeSet::new(),
            now: Snapshot::default(),
            read_at: None,
            message: None,
            _claim: claim,
        };
        app.refresh();
        app.chosen = app.active_tweaks();
        app
    }

    fn active_tweaks(&self) -> BTreeSet<&'static str> {
        TWEAKS.iter().map(|t| t.pref).filter(|p| self.now.active.contains_key(*p)).collect()
    }

    fn refresh(&mut self) {
        self.read_at = Some(Instant::now());
        match state::load() {
            Ok(s) => self.now.state = s,
            Err(e) => self.message = Some((false, format!("Settings could not be read: {e}"))),
        }
        self.now.helper_connected = matches!(state::claim("host.lock"), Ok(None));
        match firefox::profile() {
            Ok(p) => {
                self.now.firefox_open = firefox::running(&p);
                self.now.prefs = firefox::prefs(&p).unwrap_or_default();
                self.now.active = firefox::active(&p).unwrap_or_default();
                let on = |perm| self.site.as_ref().is_some_and(|s| firefox::site_permission(&p, s, perm).unwrap_or(false));
                self.now.popups = on(SitePermission::PopupsAllowed);
                self.now.tracking_off = on(SitePermission::TrackingProtectionOff);
                self.now.profile = Some(p);
            }
            Err(e) => {
                self.now.profile = None;
                self.now.profile_error = e.to_string();
            }
        }
    }

    fn done(&mut self, result: io::Result<()>, ok: &str) {
        self.message = Some(match result {
            Ok(()) => (true, ok.into()),
            Err(e) => (false, e.to_string()),
        });
        self.refresh();
    }

    fn save(&mut self, ok: &str, change: impl FnOnce(&mut State)) {
        let r = state::update(change).map(drop);
        self.done(r, ok);
    }

    fn sites(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let label = ui.label("Site address");
            let edit = ui.add(egui::TextEdit::singleline(&mut self.address).hint_text("hub.gravastar1.com").desired_width(300.0));
            let enter = edit.labelled_by(label.id).lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("Show").clicked() || enter {
                match state::host_of(&self.address) {
                    Some(h) => {
                        self.site = Some(h);
                        self.message = None;
                        self.refresh();
                    }
                    None => self.message = Some((false, "That isn't a site address. Copy it from Firefox's address bar.".into())),
                }
            }
            if self.site.is_some() && ui.button("All sites").clicked() {
                self.site = None;
                self.address.clear();
                self.message = None;
            }
        });

        let Some(host) = self.site.clone() else {
            ui.add_space(8.0);
            ui.label("Enter a site that doesn't work in Firefox, or press the Web Fixer button in Firefox while you're on it.");
            let known: Vec<String> = self.now.state.sites.keys().cloned().collect();
            if !known.is_empty() {
                ui.add_space(8.0);
                ui.strong("Sites with fixes");
                for h in known {
                    if ui.link(&h).clicked() {
                        self.address = h.clone();
                        self.site = Some(h);
                        self.refresh();
                    }
                }
            }
            let off = |h: &str| !self.now.state.sites.get(h).is_some_and(|s| s.hid);
            let more: Vec<_> = KNOWN_HID.iter().filter(|(h, _)| off(h)).collect();
            if !more.is_empty() {
                ui.add_space(8.0);
                ui.strong("Device sites that need a fix in Firefox");
                egui::Grid::new("known").num_columns(3).min_row_height(28.0).show(ui, |ui| {
                    for (host, name) in more {
                        ui.label(*name);
                        ui.label(*host);
                        // Named per site, so a screen reader doesn't read the same button eight times.
                        let button = ui.button("Turn on");
                        button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Turn on {name}")));
                        if button.clicked() {
                            self.save("Turned on. Reload the page in Firefox.", |s| s.sites.entry((*host).into()).or_default().hid = true);
                        }
                        ui.end_row();
                    }
                });
            }
            return;
        };

        ui.add_space(6.0);
        ui.heading(&host);
        let report = self.now.state.reports.get(&host).cloned();
        match &report {
            Some(r) if r.findings.is_empty() => {
                ui.label("The check found nothing that Firefox is known to break here.");
            }
            Some(r) => {
                for f in &r.findings {
                    let (what, todo) = explain(&f.kind, &f.detail);
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(what);
                        if !todo.is_empty() {
                            ui.label(RichText::new(todo).strong());
                        }
                    });
                }
            }
            None => {
                ui.weak("Not checked yet.");
            }
        }
        let url = report.map(|r| r.url).filter(|u| !u.is_empty()).unwrap_or_else(|| format!("https://{host}/"));

        ui.horizontal(|ui| {
            let check = ui.add_enabled(self.now.helper_connected, egui::Button::new("Check in Firefox"));
            if check.on_disabled_hover_text("Open Firefox with the helper add-on first.").clicked() {
                let request = Request { id: next_id(), kind: "check".into(), url: url.clone() };
                self.save("Checking. The result appears here in a few seconds.", |s| s.request = Some(request));
            }
            if ui.button("Open in Edge").on_hover_text("For sites Firefox can't run at all.").clicked() {
                // `url` came from a checked host name; as one argument it can't become a command.
                let r = Command::new("explorer.exe").arg(format!("microsoft-edge:{url}")).spawn().map(drop);
                self.done(r, "Opened in Edge.");
            }
        });

        ui.add_space(6.0);
        ui.strong("Fixes for this site");
        let old = self.now.state.sites.get(&host).cloned().unwrap_or_default();
        let mut new = old.clone();
        ui.checkbox(&mut new.hid, "Keyboard and device access").on_hover_text("Adds WebHID. You still choose which device the site gets.");
        ui.checkbox(&mut new.chrome, "Act as Chrome").on_hover_text("The site is told you use Chrome. Some sites answer with an extra robot check.");
        ui.checkbox(&mut new.scroll, "Restore scrolling");
        if new != old {
            self.save("Saved. Reload the page in Firefox.", |s| {
                if new == Default::default() { s.sites.remove(&host) } else { s.sites.insert(host.clone(), new) };
            });
        }

        let closed = self.now.profile.is_some() && !self.now.firefox_open;
        for (perm, value, text) in [
            (SitePermission::PopupsAllowed, self.now.popups, "Allow popups"),
            (SitePermission::TrackingProtectionOff, self.now.tracking_off, "Turn off tracking protection"),
        ] {
            let mut on = value;
            let c = ui.add_enabled(closed, egui::Checkbox::new(&mut on, text));
            if c.on_disabled_hover_text("Close Firefox to change this.").changed()
                && let Some(p) = self.now.profile.clone()
            {
                let r = firefox::set_site_permission(&p, &host, perm, on);
                self.done(r, "Saved.");
            }
        }
        if !closed {
            ui.weak("The last two need Firefox closed. While it's open, use the shield next to the address bar for tracking protection.");
        }
    }

    fn tweaks(&mut self, ui: &mut Ui) {
        let Some(profile) = self.now.profile.clone() else {
            ui.label(&self.now.profile_error);
            return;
        };

        let found: Vec<_> = PROBLEMS.iter().filter(|(k, v, _)| self.now.prefs.get(*k).is_some_and(|have| have == v)).collect();
        if !found.is_empty() {
            ui.strong("Settings holding Firefox back");
            for (pref, _, why) in found {
                ui.horizontal_wrapped(|ui| {
                    ui.label(*why).on_hover_text(*pref);
                    if ui.add_enabled(!self.now.firefox_open, egui::Button::new("Reset")).on_disabled_hover_text("Close Firefox first.").clicked() {
                        let r = firefox::reset(&profile, pref);
                        self.done(r, "Reset to Firefox's default.");
                    }
                });
            }
            ui.separator();
        }

        let current = self.active_tweaks();
        ui.horizontal(|ui| {
            for (name, preset, tip) in [
                ("Balanced", Preset::Balanced, "Safer and a little faster, without breaking sites."),
                ("Maximum", Preset::Maximum, "Everything. Some sites will need exceptions."),
            ] {
                let set: BTreeSet<_> = TWEAKS.iter().filter(|t| t.preset == Preset::Balanced || preset == Preset::Maximum).map(|t| t.pref).collect();
                if ui.selectable_label(self.chosen == set, name).on_hover_text(tip).clicked() {
                    self.chosen = set;
                }
            }
            if ui.selectable_label(self.chosen.is_empty(), "None").on_hover_text("Puts back what you had before.").clicked() {
                self.chosen.clear();
            }
        });

        ui.horizontal(|ui| {
            let changed = self.chosen != current;
            let button = egui::Button::new(RichText::new("Apply").color(Color32::WHITE)).fill(ACCENT);
            if ui.add_enabled(changed && !self.now.firefox_open, button).clicked() {
                let wanted = TWEAKS.iter().filter(|t| self.chosen.contains(t.pref));
                let wanted = wanted.map(|t| (t.pref.to_owned(), t.value.to_owned())).collect();
                let r = firefox::apply(&profile, &wanted);
                self.done(r, "Applied. It takes effect when you open Firefox.");
            }
            ui.label(match (changed, self.now.firefox_open) {
                (true, true) => "Close Firefox to apply your changes.",
                (true, false) => "You have changes that aren't applied yet.",
                (false, _) => "Up to date.",
            });
        });

        ui.separator();
        for t in TWEAKS {
            let mut on = self.chosen.contains(t.pref);
            if ui.checkbox(&mut on, RichText::new(t.title).strong()).on_hover_text(t.pref).changed() {
                if on { self.chosen.insert(t.pref) } else { self.chosen.remove(t.pref) };
            }
            ui.indent(t.pref, |ui| {
                ui.label(t.what);
                if !t.risk.is_empty() {
                    ui.weak(t.risk);
                }
            });
        }

        ui.separator();
        ui.strong("Measure page speed");
        ui.label("Loads Wikipedia, MDN and mozilla.org three times each in background tabs. Run it before and after a change.");
        let run = ui.add_enabled(self.now.helper_connected, egui::Button::new("Measure"));
        if run.on_disabled_hover_text("Open Firefox with the helper add-on first.").clicked() {
            let request = Request { id: next_id(), kind: "measure".into(), url: String::new() };
            self.save("Measuring. Leave Firefox alone for about 20 seconds.", |s| s.request = Some(request));
        }
        if let Some(last) = self.now.state.measures.last() {
            let before = self.now.state.measures.iter().rev().nth(1);
            egui::Grid::new("measures").striped(true).num_columns(4).show(ui, |ui| {
                for (site, ms) in last {
                    ui.label(site);
                    let old = before.and_then(|b| b.get(site));
                    ui.label(old.map_or(String::new(), |b| format!("{b} ms before")));
                    ui.label(format!("{ms} ms"));
                    ui.label(old.map_or("", |b| verdict(*b, *ms)));
                    ui.end_row();
                }
            });
        }
    }

    fn devices(&mut self, ui: &mut Ui) {
        let mut shown = Vec::new();
        for g in &self.now.state.grants {
            let row = (g.origin.clone(), g.vid, g.pid, g.name.clone());
            if !shown.contains(&row) {
                shown.push(row); // one device can have several interfaces
            }
        }
        if shown.is_empty() {
            ui.label("No site can use a device. Sites ask when you press their connect button.");
            return;
        }
        ui.label("These sites can read and change the settings of these devices.");
        egui::Grid::new("devices").striped(true).num_columns(3).min_row_height(30.0).show(ui, |ui| {
            for (origin, vid, pid, name) in shown {
                ui.label(origin.strip_prefix("https://").unwrap_or(&origin));
                ui.label(if name.trim().is_empty() { format!("Device {vid:04x}:{pid:04x}") } else { name });
                if ui.button("Remove").clicked() {
                    self.save("Access removed.", |s| s.grants.retain(|g| (&g.origin, g.vid, g.pid) != (&origin, vid, pid)));
                }
                ui.end_row();
            }
        });
        ui.add_space(8.0);
        ui.label("Don't update keyboard firmware through Firefox. An interrupted update can leave the keyboard unusable. Use Edge or Chrome for that.");
    }

    fn setup(&mut self, ui: &mut Ui) {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.strong(if self.now.firefox_open { "The Firefox helper isn't connected" } else { "Firefox is closed" });
            ui.label("Site fixes need the helper add-on. Tweaks work without it.");
            egui::CollapsingHeader::new("How to add the helper").show(ui, |ui| {
                ui.label("1. In Firefox, open about:debugging#/runtime/this-firefox");
                ui.label("2. Choose \u{201c}Load Temporary Add-on\u{201d} and pick manifest.json in the helper folder.");
                ui.weak("Firefox forgets temporary add-ons when it closes. That ends once Mozilla has signed the helper.");
                if ui.button("Open helper folder").clicked() {
                    let r = install::helper_dir().and_then(|d| Command::new("explorer.exe").arg(d).spawn().map(drop));
                    self.done(r, "Opened.");
                }
            });
        });
    }
}

/// Page loads vary by themselves, so small differences mean nothing.
fn verdict(before: u32, after: u32) -> &'static str {
    let noise = (before / 7).max(40);
    if after + noise < before {
        "faster"
    } else if after > before + noise {
        "slower"
    } else {
        "no measurable difference"
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.read_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
            self.refresh();
            if let Some(host) = self.now.state.show.clone() {
                self.tab = Tab::Sites;
                self.address = host.clone();
                self.site = Some(host);
                self.message = None;
                if let Err(e) = state::update(|s| s.show = None) {
                    self.message = Some((false, e.to_string()));
                }
                self.refresh();
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                for (tab, name) in [(Tab::Sites, "Sites"), (Tab::Tweaks, "Tweaks"), (Tab::Devices, "Devices")] {
                    if ui.selectable_label(self.tab == tab, RichText::new(name).size(17.0)).clicked() {
                        self.tab = tab;
                        self.message = None;
                    }
                }
            });
            ui.separator();
            if let Some((ok, text)) = &self.message {
                let color = if *ok { ui.visuals().text_color() } else { ui.visuals().error_fg_color };
                ui.colored_label(color, text);
            }
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                if !self.now.helper_connected && self.tab != Tab::Tweaks {
                    self.setup(ui);
                    ui.add_space(6.0);
                }
                match self.tab {
                    Tab::Sites => self.sites(ui),
                    Tab::Tweaks => self.tweaks(ui),
                    Tab::Devices => self.devices(ui),
                }
            });
        });
    }
}

pub fn run(problem: Option<String>) -> io::Result<()> {
    // Already open: that window comes forward when it sees `show`.
    let Some(claim) = state::claim("window.lock")? else { return Ok(()) };
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../helper/icon.png")).map_err(io::Error::other)?;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([640.0, 720.0]).with_min_inner_size([460.0, 400.0]).with_icon(icon),
        ..Default::default()
    };
    let start = |cc: &eframe::CreationContext<'_>| {
        let mut app = App::new(cc, Some(claim));
        app.message = problem.map(|p| (false, p)).or(app.message);
        Ok(Box::new(app) as Box<dyn eframe::App>)
    };
    eframe::run_native("Web Fixer", options, Box::new(start)).map_err(|e| io::Error::other(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::verdict;

    #[test]
    fn small_changes_are_not_called_improvements() {
        assert_eq!(verdict(300, 280), "no measurable difference");
        assert_eq!(verdict(1000, 900), "no measurable difference");
        assert_eq!(verdict(971, 592), "faster");
        assert_eq!(verdict(300, 500), "slower");
    }
}
