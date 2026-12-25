# Web Fixer: a Rust app that fixes broken sites in Firefox and tunes it

## What changed while building

- **Per-site tracking protection and popups** no longer use `policies.json`. Testing showed that an exception for one site switched tracking protection off everywhere and locked it. The app now writes the permission Firefox's own shield button uses, so there is no admin prompt and no "managed" notice.
- **Speed tweaks:** only the per-server connection limit helped (971 ms to 592 ms for 90 files over HTTP/1.1). It made no measurable difference on Wikipedia or MDN. Buffer and graphics settings did nothing and were dropped.
- **Grants, filters and the blocklist** all live in the Rust host, so the helper has no `lib.js`.
- **Google sign-in stays unspoofed:** "Act as Chrome" never changes requests to `accounts.google.com`.

## Second round: reports, speed, window

- **Reports.** Mozilla's Bugzilla had 2,112 open site reports on 2026-12-25, 1,547 of them affecting Windows. We opened the reported sites that refuse Firefox with "Act as Chrome" off and on, plus those missing WebHID or file windows. Only sites that changed went into `src/known.rs`. Most other reports (slow menus, broken layout, failed logins) have a cause in one site and no general fix. Left out because they still refuse with the fix on: VGN, Moondrop, WLMouse.
- **Speed.** No new setting was worth adding. Request pacing, `content.notify.interval` and turning off start-page stories made no difference. `nglayout.initialpaint.delay=0` saved 5 ms. Blocking autoplay had no consistent effect.
- **Strict tracking protection** is not a speed setting. Median load in ms, five rounds, with a second default Firefox as control:

  | Site | Default | Control | Strict |
  |---|---|---|---|
  | edition.cnn.com | 2457 | 2796 | 1252 |
  | independent.co.uk | 829 | 938 | 535 |
  | ign.com | 1623 | 945 | 2072 |
  | dailymail.co.uk | 2177 | 1645 | 2735 |
  | theguardian.com | 384 | 300 | 451 |

- **Window.** Side navigation, a searchable list of known sites, and each finding next to the switch that fixes it. Green only means "on or working" and amber only means "needs attention". Changes that need Firefox closed now wait for it, also when the window is minimized.

## Context

Some sites fail in Firefox. You want one Windows app that fixes them and also makes Firefox as secure and fast as possible. It is meant for public release.

What the research found:

- **Gravastar:** its V-series and K-series pages call `navigator.hid` (WebHID), which Firefox lacks. Confirmed in their code.
- **Google sign-in:** Google lists Firefox as supported, so the cause varies: blocked popup, ad blocker, tracking protection, or a site bug.
- **Other known issues:** Mozilla ships 473 site patches inside Firefox. The largest groups are sites that block Firefox (174) and "unsupported browser" warnings (58), then dead buttons (45) and broken layout (45). Most are fixed by appearing as Chrome or by adjusting page styling.
- **Speed tweaks:** Betterfox and arkenfox publish no benchmarks, so gains must be measured, not assumed.

**Decided by you:** Rust `.exe` as the product, a tiny helper add-on for page-level fixes, our own keyboard bridge, public release.

**My calls (change any of them):**
- Windows first. Interface in `egui`, so it stays a single `.exe`.
- The helper asks once for access to HTTPS sites, but only runs code on sites you turn on.
- Two presets: **Balanced** (default, avoids breaking sites) and **Maximum** (stronger, may break some).
- Working name "Web Fixer". Check Mozilla's trademark rules before using "Firefox" in it.

## What you see

```
+- Web Fixer -----------------------------------------+
| [Sites]  [Tweaks]  [Devices]                        |
|                                                     |
| hub.gravastar1.com                       [Check]    |
|   Needs keyboard access (WebHID)         [ On  ]    |
|   Act as Chrome                          [ Off ]    |
|   Restore scrolling                      [ Off ]    |
|   Allow popups                           [ Off ]    |
|   Tracking protection                    [ On  ]    |
|                          [Open in Edge]  [Reset]    |
+-----------------------------------------------------+
```

- **In Firefox:** the helper has one toolbar button, "Check this page". It opens the app on that site with the likely cause.
- **Devices:** lists which site may use which device, with **Remove**.
- **Tweaks:** each one shows what it does, what it may break, and its own switch. **Undo all** restores your original values.
- **Open in Edge** is the fallback for what we can't fix, such as WebUSB or Bluetooth.

## How it works

```
webfixer.exe (window) --writes--> sites.json <--watches-- webfixer.exe (started by Firefox)
                                                            |            |
page <-> helper add-on <-------- native messaging ----------+            +--> keyboard
```

One `.exe` does both jobs. There are no network ports and no background service.

| Need | Method |
|---|---|
| Tweaks | A marked block in the profile's `user.js`. Your own lines stay untouched |
| Allow popups / turn off tracking protection for one site | `PopupBlocking.Allow` and `EnableTrackingProtection.Exceptions` in Firefox's `policies.json`. Needs one Windows admin prompt and a Firefox restart. Existing policies are merged, never replaced |
| WebHID, act as Chrome, restore scrolling | Helper add-on |

### Files

| Path | Job |
|---|---|
| `src/main.rs` | Picks mode: window, native host, `--apply-policy` (admin step), `--uninstall` |
| `src/ui.rs` | The three tabs |
| `src/host.rs` | Native messaging loop; watches `sites.json` |
| `src/hid.rs`, `src/descriptor.rs`, `src/blocklist.rs` | Devices, WebHID descriptions, blocked devices |
| `src/firefox.rs` | Finds the profile and install; checks Firefox is closed; edits `user.js`, `prefs.js`, `policies.json` with backups |
| `src/tweaks.rs` | Tweak table: pref, value, preset, explanation, warning |
| `helper/` | `manifest.json`, `background.js`, `hid-page.js`, `chrome-page.js`, `bridge.js`, `picker.html/js`, `lib.js` |

Crates: `eframe`, `hidapi`, `serde_json`, `base64`, `winreg`. The helper is plain JavaScript: Manifest V2, no dependencies, Firefox 140 or newer.

## Tweaks

Starting list. Check each pref still exists in Firefox 162 before including it.

| Preset | Settings |
|---|---|
| **Balanced** | `dom.security.https_only_mode`, `privacy.globalprivacycontrol.enabled`, `browser.uitour.enabled=false`, `security.tls.enable_0rtt_data=false`, `security.ssl.treat_unsafe_negotiation_as_broken` |
| **Maximum adds** | `browser.contentblocking.category="strict"`, `signon.autofillForms=false`, `pdfjs.enableScripting=false`, `network.IDN_show_punycode`, `security.ssl.require_safe_negotiation`, `security.cert_pinning.enforcement_level=2` (can clash with antivirus that inspects HTTPS) |
| **Speed candidates** | `network.http.max-connections`, `network.http.max-persistent-connections-per-server`, `network.buffer.cache.size/count`, `gfx.content.skia-font-cache-size`, `gfx.canvas.accelerated.cache-size`, `network.dnsCacheExpiration` |

- A speed tweak ships only if it beats normal variation in testing. The rest are dropped.
- **Measure** loads a few pages several times and compares medians. It says "no measurable difference" when that is the result.
- **Health check** flags existing settings that slow Firefox or break sites: hardware acceleration off, `resistFingerprinting` on, or Mozilla's own site patches disabled. This PC is on Standard protection with no `user.js` or policies, so it starts clean.
- **Never offered:** turning off Safe Browsing, certificate checks, updates or process isolation.

## Safety rules (required)

- The host refuses security keys, normal keyboard, mouse, keypad and system-control collections, plus the rest of WICG's `blocklist.txt`. A site must never be able to read typing.
- Site identity comes from Firefox's message sender, never from page data. HTTPS top-level pages only.
- The device picker is an extension window, opens only after a real click, one at a time per tab. A site gets only the chosen device.
- The host validates message sizes, report IDs and handles. The admin step accepts only valid site addresses and writes only to Firefox's policy file.
- Settings files change only while Firefox is closed. The app asks you to close it and never force-quits it. Back up first, then write atomically.
- "Act as Chrome" never applies to `accounts.google.com`, and warns that it can trigger bot checks.
- Never weaken a site's security headers. Never read passwords, tokens or cookies. Send nothing anywhere.

## Build order

### Phase 1: Gravastar works
1. `git init`; save this design as `docs/design.md`. **Install Rust with `rustup`** (the Visual Studio C++ tools it needs are already here).
2. Host: message framing, device listing, blocklist, descriptors, reports, plug/unplug events. Tests first for framing, blocklist and descriptors. Windows splits one keyboard interface into several paths, so group them and route each report ID correctly.
3. Helper: `navigator.hid`, bridge, picker, grants. Check method names against the WebHID spec, which I could not load while planning.
4. First run copies the `.exe` to `%LOCALAPPDATA%\WebFixer` and registers it under `HKCU\Software\Mozilla\NativeMessagingHosts`. No admin rights.

### Phase 2: App window and tweaks
1. Profile and install detection. Say clearly that Microsoft Store Firefox isn't supported in version 1.
2. Tweaks tab with presets, individual switches, backup and undo. Undo must also restore `prefs.js`, because deleting a `user.js` line doesn't reset the setting.
3. Health check and Measure. Test the speed candidates and cut those that do nothing.

### Phase 3: Site fixes
1. Act as Chrome (request header plus the page's `navigator` values), restore scrolling, Open in Edge.
2. **Short experiments first:** (a) `Exceptions` alone must not change tracking protection on other sites; (b) which kinds of blocking Firefox reports to add-ons clearly enough to tell apart.
3. Site check: WebHID/WebUSB use in page scripts, "use Chrome" messages, blocked scripts, blocked popups, and the header that breaks Google's popup (`COOP: same-origin`, a site bug we only report). If nothing is found, it says so.
4. Search public reports for sites Mozilla hasn't patched. Confirm each one before adding it to a built-in `sites-default.json`.

### Phase 4: Public release
1. `npx web-ext lint`, icon, README, privacy statement, keyboard and screen-reader pass.
2. **You do these:** create the Mozilla add-on account and submit the helper for signing, which normal Firefox requires. Decide on a Windows code-signing certificate; without one, users may see a SmartScreen warning.

**Not in version 1:** Mac/Linux, WebUSB or Bluetooth bridges, other browsers, automatic scanning of every site.

## Verification

- `cargo test` and `node --test helper/` pass.
- **Gravastar:** USB ID `1CA5:2201` is plugged into this PC and matches Gravastar's code. With the helper loaded temporarily in Firefox 162: turn the site on, connect, see settings load, change the lighting and change it back, unplug and replug. A site without a grant sees no devices.
- **Blocklist:** the host refuses the normal keyboard and mouse.
- **Tweaks:** run on a throwaway profile first. Apply, start Firefox, confirm values in `about:config`, undo, and confirm `prefs.js` matches the original. Repeat with an existing custom `user.js`.
- **Policies:** an existing `policies.json` keeps its other entries. The exception affects only the chosen site.
- **Site fixes:** local test pages reproduce a Chrome-only check, a blocked popup, a blocked script and locked scrolling. Then you try a site where Google sign-in failed.
- Your real Firefox profile is touched only after those pass and you say yes.

## Risks

- **Don't update keyboard firmware through the bridge.** An interrupted update could leave the keyboard unusable. Use Edge or Chrome; the app will say so.
- Per-site policies may make Firefox show a "managed by your organization" notice. The app will explain it.
- Maximum security and trouble-free sites pull against each other, which is why Balanced is the default.
- Google sign-in has several causes, so not every failure will be fixable.
- Mozilla may review a helper that needs a separate program more slowly.
