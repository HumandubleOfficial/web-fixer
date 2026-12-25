# Web Fixer

A Windows app that repairs websites that don't work in Firefox, and makes Firefox safer and a little faster.

## What it does

**Sites**
- **Keyboard and device access.** Adds WebHID, which Firefox lacks, so keyboard configuration sites can find your device. Tested end to end with a GravaStar Mercury V75. Keychron, Wooting, VIA, Vial, DrunkDeer and qmk.top pages were confirmed to load with the fix on, without testing their hardware.
- **Act as Chrome** on one site, for pages that refuse Firefox.
- **Restore scrolling** when a page is stuck.
- **Allow popups** or **turn off tracking protection** for one site. Both can help when Google sign-in fails.
- **Check in Firefox** looks at a page and says what is probably wrong. **Open in Edge** is the way out when nothing helps.

**Tweaks**
- Two presets, Balanced and Maximum, or pick settings one by one. *None* puts back what you had.
- Only tweaks that did something in testing are included. Popular "speed" settings with no measurable effect were left out.

**Devices** lists which site may use which device, and lets you take that back.

## Set up

1. Run `webfixer.exe`. It copies itself to `%LOCALAPPDATA%\WebFixer` and tells Firefox where it is. No admin rights needed.
2. Add the helper to Firefox: open `about:debugging#/runtime/this-firefox`, choose **Load Temporary Add-on**, and pick `manifest.json` in `%LOCALAPPDATA%\WebFixer\helper`.

Firefox forgets a temporary add-on when it closes. Installing it for good needs a copy signed by Mozilla.

To remove: turn all tweaks off, run `webfixer.exe --uninstall`, remove the add-on, then delete `%LOCALAPPDATA%\WebFixer` and `%APPDATA%\WebFixer`.

## Safety

- Sites never see normal keyboard or mouse input, security keys, or a device you didn't choose. The app enforces this, not the add-on.
- A site can only ask for a device after you click something on it.
- Firefox settings change only while Firefox is closed. Before the first change, the app saves `prefs.js.before-webfixer` and, if you have one, `user.js.before-webfixer` in your profile.
- **Don't update keyboard firmware through Firefox.** An interrupted update can leave the keyboard unusable. Use Edge or Chrome.

## Privacy

Web Fixer sends nothing to anyone. It has no accounts and no analytics. Site fixes, device permissions, the last check of each site (address without its query, and the findings) and speed results stay in `%APPDATA%\WebFixer`. *Measure* opens three public pages in Firefox: Wikipedia, MDN and mozilla.org.

## Limits

- Windows only. Firefox from the Microsoft Store isn't supported.
- WebUSB and Web Bluetooth aren't provided.
- WebHID works in the page itself, not in frames from other sites or in workers.

## Build and test

Needs Rust with the Visual Studio C++ tools, and Node.js for the tests.

```
cargo build --release
cargo test
node tests/host.mjs           # real devices, sends them nothing
node tests/hid.e2e.mjs        # WebHID in a throwaway Firefox
node tests/sites.e2e.mjs      # site fixes and page check
node tests/tweaks.e2e.mjs     # tweaks and undo
node tests/gravastar.e2e.mjs  # live Gravastar site, needs the keyboard
node tests/speed.mjs          # tweak benchmark, run it alone
npx web-ext lint --source-dir helper
```

`src/` is the app and the program Firefox starts, `helper/` is the add-on, and `docs/design.md` explains the choices.
