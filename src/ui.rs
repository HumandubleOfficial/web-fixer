//! The app window.

use crate::{
    firefox::{self, SitePermission},
    install,
    known::{Fix, KNOWN},
    state::{self, Finding, Request, Site, State},
    tweaks::{Group, PROBLEMS, Preset, TWEAKS},
};
use eframe::egui::{self, Align, Color32, FontFamily, FontId, Layout, Margin, RichText, Role, Sense, Ui, WidgetInfo};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::PathBuf,
    process::Command,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Green always means "working or on", amber always means "needs attention". Neither is used for decoration.
struct Palette {
    side: Color32,
    page: Color32,
    line: Color32,
    text: Color32,
    soft: Color32,
    good: Color32,
    on_good: Color32,
    alert: Color32,
}

const DARK: Palette = Palette {
    side: Color32::from_rgb(0x1A, 0x25, 0x33),
    page: Color32::from_rgb(0x22, 0x2F, 0x3F),
    line: Color32::from_rgb(0x3B, 0x4B, 0x5E),
    text: Color32::from_rgb(0xEA, 0xF0, 0xF6),
    soft: Color32::from_rgb(0xAF, 0xBD, 0xCC),
    good: Color32::from_rgb(0x5C, 0xCF, 0xA6),
    on_good: Color32::from_rgb(0x0C, 0x2A, 0x20),
    alert: Color32::from_rgb(0xF4, 0xBC, 0x55),
};

const LIGHT: Palette = Palette {
    side: Color32::from_rgb(0xDF, 0xE7, 0xEF),
    page: Color32::from_rgb(0xF6, 0xF9, 0xFC),
    line: Color32::from_rgb(0xC3, 0xCF, 0xDB),
    text: Color32::from_rgb(0x16, 0x21, 0x2D),
    soft: Color32::from_rgb(0x4A, 0x5A, 0x6B),
    good: Color32::from_rgb(0x0E, 0x75, 0x58),
    on_good: Color32::WHITE,
    alert: Color32::from_rgb(0x94, 0x5A, 0x00),
};

fn colors(ui: &Ui) -> &'static Palette {
    if ui.visuals().dark_mode { &DARK } else { &LIGHT }
}

fn heading(text: &str, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Name("heading".into())))
}

fn bold(text: &str) -> RichText {
    RichText::new(text).family(FontFamily::Name("bold".into()))
}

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
    /// Changes waiting for Firefox to close.
    tweaks_wait: bool,
    sites_wait: BTreeMap<(String, SitePermission), bool>,
    now: Snapshot,
    read_at: Option<Instant>,
    message: Option<(bool, String)>,
    show_setup: bool,
    _claim: Option<fs::File>,
}

/// What a finding means, what to do about it, and the switch that does it.
fn explain(f: &Finding) -> (String, &'static str, Option<Fix>) {
    let detail = &f.detail;
    match f.kind.as_str() {
        "webhid" => ("It needs keyboard or device access".into(),
            "Firefox doesn't include WebHID. Turn this on, reload, then press the site's own connect button.", Some(Fix::Hid)),
        "chrome" => (format!("It asks for Chrome: \u{201c}{detail}\u{201d}"),
            "If it refuses to work, act as Chrome here and reload.", Some(Fix::Chrome)),
        "files" => ("It uses Chrome's file and folder windows".into(),
            "If its open or save buttons fail, turn this on. Folders open read-only, and saving downloads a copy.", Some(Fix::Files)),
        "scroll" => ("Scrolling is locked".into(), "If no popup is showing, unlock it.", Some(Fix::Scroll)),
        "tracking" => (format!("Tracking protection blocked {detail}"),
            "If something is missing, turn protection off for this site.", Some(Fix::TrackingOff)),
        "google" => ("It uses Google sign-in".into(),
            "If the sign-in window doesn't open or stays blank, allow popups. If that isn't enough, also turn off tracking protection.", Some(Fix::Popups)),
        "google-coop" => ("Google sign-in may never finish here".into(),
            "The site cuts itself off from the sign-in window. Only the site can fix that, so use another way to sign in.", None),
        "addon" => (format!("Another add-on blocked {detail}"),
            "This is usually an ad blocker. Turn it off for this site and reload to find out.", None),
        "webusb" => ("It can use WebUSB".into(), "Firefox doesn't include it. If a device feature fails, open the site in Edge.", None),
        "bluetooth" => ("It can use Web Bluetooth".into(), "Firefox doesn't include it. If a device feature fails, open the site in Edge.", None),
        "failed" => ("The page didn't open".into(), "Check the address and your connection, then check again.", None),
        "unread" => (format!("{detail} script files couldn't be read"), "The check may have missed something.", None),
        other => (other.to_owned(), "", None),
    }
}

fn next_id() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

/// An on/off switch. `label` is what a screen reader says.
fn switch(ui: &mut Ui, on: &mut bool, label: &str) -> egui::Response {
    let c = colors(ui);
    let (rect, mut r) = ui.allocate_exact_size(egui::vec2(42.0, 24.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), *on, label));
    let t = ui.ctx().animate_bool_responsive(r.id, *on);
    let (track, edge, knob) = if *on { (c.good, c.good, c.on_good) } else { (c.page, c.soft, c.soft) };
    ui.painter().rect(rect, 12.0, track, egui::Stroke::new(1.5, edge), egui::StrokeKind::Inside);
    let x = egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, t);
    ui.painter().circle_filled(egui::pos2(x, rect.center().y), 7.5, knob);
    if r.has_focus() || r.hovered() {
        ui.painter().rect_stroke(rect.expand(3.0), 15.0, egui::Stroke::new(1.5, c.text), egui::StrokeKind::Outside);
    }
    r
}

/// One line of a list: words on the left, one control on the right, a rule below.
fn row(ui: &mut Ui, title: impl Into<egui::WidgetText>, sub: &str, control: impl FnOnce(&mut Ui)) {
    ui.add_space(5.0);
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 110.0).max(120.0);
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(title);
            if !sub.is_empty() {
                ui.weak(sub);
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
    ui.add_space(5.0);
    let (_, line) = ui.allocate_space(egui::vec2(ui.available_width(), 1.0));
    ui.painter().rect_filled(line, 0.0, colors(ui).line);
}

fn primary(ui: &Ui, text: &str) -> egui::Button<'static> {
    let c = colors(ui);
    egui::Button::new(RichText::new(text).color(c.on_good)).fill(c.good)
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, claim: Option<fs::File>) -> Self {
        let mut fonts = egui::FontDefinitions::default();
        let fallback = fonts.families[&FontFamily::Proportional].clone();
        // Fonts that come with Windows. Bahnschrift is its road-sign face: plain, sturdy, easy to scan.
        for (family, file) in [
            (FontFamily::Proportional, "segoeui.ttf"),
            (FontFamily::Name("bold".into()), "seguisb.ttf"),
            (FontFamily::Name("heading".into()), "bahnschrift.ttf"),
        ] {
            let mut list = fallback.clone();
            if let Ok(font) = fs::read(PathBuf::from(r"C:\Windows\Fonts").join(file)) {
                fonts.font_data.insert(file.into(), egui::FontData::from_owned(font).into());
                list.insert(0, file.into());
            }
            fonts.families.insert(family, list);
        }
        cc.egui_ctx.set_fonts(fonts);
        #[cfg(debug_assertions)] // lets the screenshot check see both themes
        if std::env::var_os("WEBFIXER_LIGHT").is_some() {
            cc.egui_ctx.set_theme(egui::Theme::Light);
        }
        cc.egui_ctx.all_styles_mut(|s| {
            for (style, font) in &mut s.text_styles {
                font.size = if *style == egui::TextStyle::Small { 12.5 } else { 15.0 };
            }
            s.spacing.item_spacing = egui::vec2(9.0, 7.0);
            s.spacing.button_padding = egui::vec2(12.0, 6.0);
            let v = &mut s.visuals;
            let c = if v.dark_mode { &DARK } else { &LIGHT };
            v.panel_fill = c.page;
            v.window_fill = c.page;
            v.extreme_bg_color = if v.dark_mode { c.side } else { Color32::WHITE };
            v.weak_text_color = Some(c.soft);
            v.error_fg_color = c.alert;
            v.hyperlink_color = c.good;
            v.selection.bg_fill = c.good;
            v.selection.stroke.color = c.on_good;
            let w = &mut v.widgets;
            w.noninteractive.fg_stroke.color = c.text;
            w.noninteractive.bg_stroke.color = c.line;
            for state in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
                state.fg_stroke.color = c.text;
                state.weak_bg_fill = c.line;
                state.bg_stroke = egui::Stroke::new(1.0, c.line);
            }
            w.hovered.bg_stroke.color = c.text;
            w.active.bg_stroke = egui::Stroke::new(2.0, c.text);
        });
        let mut app = Self {
            tab: Tab::Sites,
            address: String::new(),
            site: None,
            chosen: BTreeSet::new(),
            tweaks_wait: false,
            sites_wait: BTreeMap::new(),
            now: Snapshot::default(),
            read_at: None,
            message: None,
            show_setup: false,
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

    /// Writes changes that had to wait until Firefox closed.
    fn apply_waiting(&mut self) {
        let Some(profile) = self.now.profile.clone() else { return };
        if self.now.firefox_open || (!self.tweaks_wait && self.sites_wait.is_empty()) {
            return;
        }
        let mut result = Ok(());
        for ((host, perm), on) in std::mem::take(&mut self.sites_wait) {
            result = result.and(firefox::set_site_permission(&profile, &host, perm, on));
        }
        if std::mem::take(&mut self.tweaks_wait) {
            let wanted = TWEAKS.iter().filter(|t| self.chosen.contains(t.pref));
            let wanted = wanted.map(|t| (t.pref.to_owned(), t.value.to_owned())).collect();
            result = result.and(firefox::apply(&profile, &wanted));
        }
        self.done(result, "Applied. It takes effect when you open Firefox.");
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

    fn ask_helper(&mut self, kind: &str, url: String, ok: &str) {
        let request = Request { id: next_id(), kind: kind.into(), url };
        self.save(ok, |s| s.request = Some(request));
    }

    fn open_site(&mut self, host: String) {
        self.address = host.clone();
        self.site = Some(host);
        self.message = None;
        self.refresh();
    }

    fn fix_on(&self, host: &str, fix: Fix) -> bool {
        let site = self.now.state.sites.get(host);
        let wait = |perm, now| self.sites_wait.get(&(host.to_owned(), perm)).copied().unwrap_or(now);
        match fix {
            Fix::Hid => site.is_some_and(|s| s.hid),
            Fix::Chrome => site.is_some_and(|s| s.chrome),
            Fix::Files => site.is_some_and(|s| s.files),
            Fix::Scroll => site.is_some_and(|s| s.scroll),
            Fix::Popups => wait(SitePermission::PopupsAllowed, self.now.popups),
            Fix::TrackingOff => wait(SitePermission::TrackingProtectionOff, self.now.tracking_off),
        }
    }

    fn set_fix(&mut self, host: &str, fix: Fix, on: bool) {
        let perm = match fix {
            Fix::Popups => SitePermission::PopupsAllowed,
            Fix::TrackingOff => SitePermission::TrackingProtectionOff,
            _ => {
                return self.save("Saved. Reload the page in Firefox.", |s| {
                    let site = s.sites.entry(host.to_owned()).or_default();
                    match fix {
                        Fix::Hid => site.hid = on,
                        Fix::Chrome => site.chrome = on,
                        Fix::Files => site.files = on,
                        _ => site.scroll = on,
                    }
                    if *site == Site::default() {
                        s.sites.remove(host);
                    }
                });
            }
        };
        self.sites_wait.insert((host.to_owned(), perm), on);
        if self.now.firefox_open {
            self.message = Some((true, "Saved for later. It's applied as soon as you close Firefox. Keep this window open.".into()));
        } else {
            self.apply_waiting();
        }
    }

    fn fix_switch(&mut self, ui: &mut Ui, host: &str, fix: Fix, label: &str) {
        let mut on = self.fix_on(host, fix);
        if switch(ui, &mut on, label).changed() {
            self.set_fix(host, fix, on);
        }
    }

    fn site_list(&mut self, ui: &mut Ui) {
        ui.label(heading("Which site isn't working?", 25.0));
        ui.horizontal(|ui| {
            let edit = egui::TextEdit::singleline(&mut self.address).hint_text("Name or address").margin(Margin::symmetric(12, 9));
            let r = ui.add(edit.desired_width((ui.available_width() - 100.0).min(430.0)));
            r.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, "Site name or address"));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.add(primary(ui, "Look up")).clicked() || enter {
                match state::host_of(&self.address) {
                    Some(h) => self.open_site(h),
                    None => self.message = Some((false, "That isn't a full address. Pick a site below, or copy the address from Firefox.".into())),
                }
            }
        });
        ui.add_space(8.0);

        let search = self.address.trim().to_lowercase();
        let mine: Vec<String> = self.now.state.sites.keys().filter(|h| h.contains(&search)).cloned().collect();
        if !mine.is_empty() {
            ui.add_space(8.0);
            ui.label(heading("Your fixed sites", 18.0));
            for host in mine {
                let on: Vec<_> = Fix::ALL.into_iter().filter(|f| self.fix_on(&host, *f)).map(Fix::title).collect();
                row(ui, bold(&host), &on.join(", "), |ui| {
                    let r = ui.button("Change");
                    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Change {host}")));
                    if r.clicked() {
                        self.open_site(host.clone());
                    }
                });
            }
        }

        let rest = KNOWN.iter().filter(|k| !self.now.state.sites.contains_key(k.host));
        let rest: Vec<_> = rest.filter(|k| k.host.contains(&search) || k.name.to_lowercase().contains(&search)).collect();
        if !rest.is_empty() {
            ui.add_space(12.0);
            ui.label(heading("Known to fail in Firefox", 18.0));
            ui.weak("We opened each of these with the fix off and on. Switch on the ones you use.");
            for k in rest {
                let sub = if k.name == k.host { k.fix.title().to_owned() } else { format!("{}: {}", k.host, k.fix.title()) };
                row(ui, bold(k.name), &sub, |ui| self.fix_switch(ui, k.host, k.fix, &format!("{}, {}", k.fix.title(), k.name)));
            }
        } else if !search.is_empty() {
            ui.add_space(12.0);
            ui.label("No known fix by that name. Enter the full address to check the site.");
        }
    }

    fn site_page(&mut self, ui: &mut Ui, host: &str) {
        if ui.button("Back to all sites").clicked() {
            self.site = None;
            self.address.clear();
            self.message = None;
            return;
        }
        ui.add_space(4.0);
        ui.label(heading(host, 25.0));

        let report = self.now.state.reports.get(host).cloned();
        let url = report.as_ref().map(|r| r.url.clone()).filter(|u| !u.is_empty()).unwrap_or_else(|| format!("https://{host}/"));
        ui.horizontal(|ui| {
            let check = primary(ui, if report.is_some() { "Check again" } else { "Check this site" });
            let r = ui.add_enabled(self.now.helper_connected, check);
            if r.on_disabled_hover_text("Open Firefox with the helper first.").clicked() {
                self.ask_helper("check", url.clone(), "Checking in Firefox. The result appears here in a few seconds.");
            }
            if ui.button("Open in Edge").on_hover_text("For sites Firefox can't run at all.").clicked() {
                // `url` came from a checked host name; as one argument it can't become a command.
                let r = Command::new("explorer.exe").arg(format!("microsoft-edge:{url}")).spawn().map(drop);
                self.done(r, "Opened in Edge.");
            }
        });

        let mut offered = Vec::new();
        ui.add_space(12.0);
        match &report {
            None => {
                ui.label("Check the site to see what's wrong, or try a fix below.");
            }
            Some(r) if r.findings.is_empty() => {
                ui.label(heading("Nothing found", 18.0));
                ui.label("This page doesn't use anything Firefox is known to lack. If it still fails, try the fixes below one at a time.");
            }
            Some(r) => {
                ui.label(heading("What we found", 18.0));
                for f in &r.findings {
                    let (what, todo, fix) = explain(f);
                    let mark = match fix {
                        Some(fix) if self.fix_on(host, fix) => bold(&what).color(colors(ui).good),
                        Some(_) => bold(&what).color(colors(ui).alert),
                        None => bold(&what),
                    };
                    row(ui, mark, todo, |ui| {
                        if let Some(fix) = fix {
                            self.fix_switch(ui, host, fix, fix.title());
                        }
                    });
                    offered.extend(fix);
                }
            }
        }

        ui.add_space(12.0);
        ui.label(heading(if offered.is_empty() { "Fixes" } else { "Other fixes" }, 18.0));
        for fix in Fix::ALL.into_iter().filter(|f| !offered.contains(f)) {
            row(ui, bold(fix.title()), fix.about(), |ui| self.fix_switch(ui, host, fix, fix.title()));
        }
    }

    fn tweaks(&mut self, ui: &mut Ui) {
        ui.label(heading("Speed and safety", 25.0));
        let Some(profile) = self.now.profile.clone() else {
            ui.label(&self.now.profile_error);
            return;
        };
        ui.horizontal(|ui| {
            for (name, preset, tip) in [
                ("Balanced", Some(Preset::Balanced), "Faster and safer, without breaking sites."),
                ("Maximum", Some(Preset::Maximum), "Everything. Some sites will need exceptions."),
                ("Off", None, "Puts back exactly what you had before."),
            ] {
                let included = |t: &&crate::tweaks::Tweak| preset.is_some_and(|p| p == Preset::Maximum || t.preset == Preset::Balanced);
                let set: BTreeSet<_> = TWEAKS.iter().filter(included).map(|t| t.pref).collect();
                let here = self.chosen == set;
                let text = if here { bold(name).color(colors(ui).on_good) } else { name.into() };
                if ui.selectable_label(here, text).on_hover_text(tip).clicked() {
                    self.chosen = set;
                }
            }
            ui.weak("or choose one by one");
        });

        let found: Vec<_> = PROBLEMS.iter().filter(|(k, v, _)| self.now.prefs.get(*k).is_some_and(|have| have == v)).collect();
        if !found.is_empty() {
            ui.add_space(12.0);
            ui.label(heading("Holding Firefox back", 18.0));
            for (pref, _, why) in found {
                row(ui, bold(why).color(colors(ui).alert), pref, |ui| {
                    let r = ui.add_enabled(!self.now.firefox_open, egui::Button::new("Reset"));
                    if r.on_disabled_hover_text("Close Firefox first.").clicked() {
                        let r = firefox::reset(&profile, pref);
                        self.done(r, "Reset to Firefox's default.");
                    }
                });
            }
        }

        for group in [Group::Speed, Group::Safety, Group::Privacy] {
            ui.add_space(12.0);
            ui.label(heading(group.title(), 18.0));
            for t in TWEAKS.iter().filter(|t| t.group == group) {
                let sub = if t.risk.is_empty() { t.what.to_owned() } else { format!("{}\n{}", t.what, t.risk) };
                row(ui, bold(t.title), &sub, |ui| {
                    let mut on = self.chosen.contains(t.pref);
                    if switch(ui, &mut on, t.title).on_hover_text(t.pref).changed() {
                        if on { self.chosen.insert(t.pref) } else { self.chosen.remove(t.pref) };
                    }
                });
            }
        }

        ui.add_space(16.0);
        ui.label(heading("Is it faster for you?", 18.0));
        ui.label("Measure loads Wikipedia, MDN and mozilla.org three times each in background tabs. Do it before and after a change.");
        let run = ui.add_enabled(self.now.helper_connected, egui::Button::new("Measure"));
        if run.on_disabled_hover_text("Open Firefox with the helper first.").clicked() {
            self.ask_helper("measure", String::new(), "Measuring. Leave Firefox alone for about 20 seconds.");
        }
        if let Some(last) = self.now.state.measures.last() {
            let before = self.now.state.measures.iter().rev().nth(1);
            egui::Grid::new("measures").num_columns(4).spacing([22.0, 7.0]).show(ui, |ui| {
                for (site, ms) in last {
                    let old = before.and_then(|b| b.get(site));
                    ui.label(site);
                    ui.weak(old.map_or(String::new(), |b| format!("{b} ms before")));
                    ui.label(bold(&format!("{ms} ms")));
                    ui.label(old.map_or("", |b| verdict(*b, *ms)));
                    ui.end_row();
                }
            });
        }
    }

    /// Stays visible while the long list of tweaks scrolls.
    fn tweak_bar(&mut self, ui: &mut Ui) {
        let changes = self.chosen.symmetric_difference(&self.active_tweaks()).count();
        let words = |n: usize| if n == 1 { "1 change".to_owned() } else { format!("{n} changes") };
        ui.horizontal(|ui| {
            if self.tweaks_wait {
                ui.label(format!("{} will be applied when you close Firefox. Keep this window open.", words(changes)));
                if ui.button("Cancel").clicked() {
                    self.tweaks_wait = false;
                }
            } else {
                let text = if self.now.firefox_open { "Apply when Firefox closes" } else { "Apply" };
                if ui.add(primary(ui, text)).clicked() {
                    self.tweaks_wait = true;
                    self.apply_waiting();
                }
                ui.label(words(changes));
                if ui.button("Undo").clicked() {
                    self.chosen = self.active_tweaks();
                }
            }
        });
    }

    fn devices(&mut self, ui: &mut Ui) {
        ui.label(heading("Devices", 25.0));
        let mut shown = Vec::new();
        for g in &self.now.state.grants {
            let one = (g.origin.clone(), g.vid, g.pid, g.name.clone());
            if !shown.contains(&one) {
                shown.push(one); // one device can have several interfaces
            }
        }
        if shown.is_empty() {
            ui.label("No site can use your devices. A site asks when you press its connect button.");
        } else {
            ui.label("These sites can read and change the settings of these devices.");
            for (origin, vid, pid, name) in shown {
                let name = if name.trim().is_empty() { format!("Device {vid:04x}:{pid:04x}") } else { name };
                let site = origin.strip_prefix("https://").unwrap_or(&origin).to_owned();
                row(ui, bold(&name), &format!("Used by {site}"), |ui| {
                    let r = ui.button("Remove");
                    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Remove {name} from {site}")));
                    if r.clicked() {
                        self.save("Access removed.", |s| s.grants.retain(|g| (&g.origin, g.vid, g.pid) != (&origin, vid, pid)));
                    }
                });
            }
        }
        ui.add_space(12.0);
        ui.label(bold("Don't update keyboard firmware through Firefox.").color(colors(ui).alert));
        ui.label("An interrupted update can leave the keyboard unusable. Use Edge or Chrome for that.");
    }

    fn setup(&mut self, ui: &mut Ui) {
        ui.label(heading("Connect Firefox", 25.0));
        ui.label("Site fixes run through a small helper add-on. Speed and safety settings work without it.");
        ui.add_space(6.0);
        for (n, step) in [
            "In Firefox, open about:debugging#/runtime/this-firefox",
            "Choose \u{201c}Load Temporary Add-on\u{201d}.",
            "Pick manifest.json in the helper folder.",
        ].iter().enumerate() {
            ui.label(format!("{}.  {step}", n + 1));
        }
        ui.horizontal(|ui| {
            if ui.add(primary(ui, "Open helper folder")).clicked() {
                let r = install::helper_dir().and_then(|d| Command::new("explorer.exe").arg(d).spawn().map(drop));
                self.done(r, "Opened.");
            }
            if ui.button("Copy the address for step 1").clicked() {
                ui.ctx().copy_text("about:debugging#/runtime/this-firefox".into());
                self.message = Some((true, "Copied. Paste it into Firefox's address bar.".into()));
            }
        });
        ui.add_space(6.0);
        ui.weak("Firefox forgets the helper when it closes, until Mozilla has signed it.");
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let c = colors(ui);
        ui.add_space(6.0);
        ui.label(heading("Web Fixer", 21.0));
        ui.add_space(12.0);
        for (tab, name) in [(Tab::Sites, "Sites"), (Tab::Tweaks, "Speed and safety"), (Tab::Devices, "Devices")] {
            let here = self.tab == tab && !self.show_setup;
            let button = egui::Button::selectable(here, if here { bold(name).color(c.text) } else { name.into() });
            // The chosen tab has the page's own color, so the two read as one surface.
            let button = if here { button.fill(c.page) } else { button };
            if ui.add(button.min_size(egui::vec2(ui.available_width(), 34.0))).clicked() {
                self.tab = tab;
                self.show_setup = false;
                self.message = None;
            }
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.add_space(8.0);
            let connected = self.now.helper_connected;
            if !connected && ui.button("Connect Firefox").clicked() {
                self.show_setup = true;
                self.message = None;
            }
            for (ok, yes, no) in [(connected, "Helper connected", "Helper not connected"), (self.now.firefox_open, "Firefox is open", "Firefox is closed")] {
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(egui::vec2(9.0, 9.0), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 4.5, if ok { c.good } else { c.soft });
                    ui.weak(if ok { yes } else { no });
                });
            }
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
            self.apply_waiting();
            self.show_setup &= !self.now.helper_connected;
            if let Some(host) = self.now.state.show.clone() {
                self.tab = Tab::Sites;
                self.show_setup = false;
                self.open_site(host);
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
        let c = colors(ui);
        let side = egui::Frame::new().fill(c.side).inner_margin(Margin::symmetric(14, 12));
        egui::Panel::left("side").exact_size(190.0).resizable(false).show_separator_line(false).frame(side).show(ui, |ui| self.sidebar(ui));

        if self.tab == Tab::Tweaks && !self.show_setup && (self.tweaks_wait || self.chosen != self.active_tweaks()) {
            let bar = egui::Frame::new().fill(c.side).inner_margin(Margin::symmetric(26, 12));
            egui::Panel::bottom("bar").show_separator_line(false).frame(bar).show(ui, |ui| self.tweak_bar(ui));
        }

        let page = egui::Frame::new().fill(c.page).inner_margin(Margin { left: 26, right: 14, top: 18, bottom: 0 });
        egui::CentralPanel::default().frame(page).show(ui, |ui| {
            if let Some((ok, text)) = &self.message {
                ui.label(bold(text).color(if *ok { c.good } else { c.alert }));
                ui.add_space(4.0);
            }
            egui::ScrollArea::vertical().auto_shrink(false).id_salt((self.tab as u8, &self.site, self.show_setup)).show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(680.0) - 12.0);
                match (self.show_setup, self.tab, self.site.clone()) {
                    (true, ..) => self.setup(ui),
                    (_, Tab::Sites, Some(host)) => self.site_page(ui, &host),
                    (_, Tab::Sites, None) => self.site_list(ui),
                    (_, Tab::Tweaks, _) => self.tweaks(ui),
                    (_, Tab::Devices, _) => self.devices(ui),
                }
                ui.add_space(24.0);
            });
        });
    }
}

pub fn run(problem: Option<String>) -> io::Result<()> {
    // Already open: that window comes forward when it sees `show`.
    let Some(claim) = state::claim("window.lock")? else { return Ok(()) };
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../helper/icon.png")).map_err(io::Error::other)?;
    #[cfg(debug_assertions)] // lets a test draw as a PC without a graphics driver does
    let wgpu_options = {
        let mut o = eframe::egui_wgpu::WgpuConfiguration::default();
        if let (true, eframe::egui_wgpu::WgpuSetup::CreateNew(new)) = (std::env::var_os("WEBFIXER_SOFTWARE").is_some(), &mut o.wgpu_setup) {
            new.native_adapter_selector = Some(std::sync::Arc::new(|all: &[wgpu::Adapter], _: Option<&wgpu::Surface<'_>>| {
                all.iter().find(|a| a.get_info().device_type == wgpu::DeviceType::Cpu).cloned().ok_or_else(|| "no software adapter".into())
            }));
        }
        o
    };
    let options = eframe::NativeOptions {
        #[cfg(debug_assertions)]
        wgpu_options,
        viewport: egui::ViewportBuilder::default().with_inner_size([860.0, 700.0]).with_min_inner_size([600.0, 420.0]).with_icon(icon),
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
