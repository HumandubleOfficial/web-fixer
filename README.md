# Xenon Web Fixer

A Windows app that repairs websites that don't work in Firefox, and makes Firefox safer and a little faster.

## What it does

**Sites**
- **23 known sites** that fail in Firefox, each with a switch. We opened every one with the fix off and on. The list is in `src/known.rs`.
- **Keyboard and device access.** Adds WebHID, which Firefox lacks, so keyboard and mouse configuration sites can find your device. Tested end to end with a GravaStar Mercury V75 only. For other brands we confirmed that the page finds WebHID, not that the hardware works.
- **Act as Chrome** on one site, for pages that refuse Firefox.
- **Open files and folders.** Adds Chrome's file windows for web editors. Folders open read-only, and saving downloads a copy, because Firefox gives pages no way to write to your files.
- **Unlock scrolling** when a page is stuck.
- **Allow popups** or **turn off tracking protection** for one site. Both can help when Google sign-in fails.
- **Check this site** looks at a page and says what is probably wrong. **Open in Edge** is the way out when nothing helps.

**Speed and safety**
- Two presets, Balanced and Maximum, or pick settings one by one. *Off* puts back what you had.
- If Firefox is open, changes wait and are applied when you close it. Keep the app open until then.
- Only tweaks that did something in testing are included. Popular "speed" settings with no measurable effect were left out.

**Devices** lists which site may use which device, and lets you take that back.

## Set up

You need 64-bit Windows 10 or 11 and Firefox 142 or newer from [mozilla.org](https://www.mozilla.org/firefox/). Nothing else has to be installed, and no admin rights are needed.

1. Download `XenonWebFixer.exe` from the [latest release](https://github.com/HumandubleOfficial/xenon-web-fixer/releases/latest) and run it. It copies itself to `%LOCALAPPDATA%\WebFixer` and tells Firefox where it is.
2. Add the [Xenon Web Fixer for Firefox add-on](https://addons.mozilla.org/firefox/addon/web-fixer-helper/) to Firefox. **Connect Firefox** in the app opens that page. Speed and safety settings work without this step.

Windows may say it protected your PC, because the app isn't signed with a paid certificate. If you downloaded it from the release page above, choose **More info**, then **Run anyway**. You can also build it yourself.

To update, run the new `XenonWebFixer.exe`, then restart Firefox. The helper updates by itself.

To remove: set Speed and safety to Off and apply, run `%LOCALAPPDATA%\WebFixer\webfixer.exe --uninstall`, remove the add-on, then delete `%LOCALAPPDATA%\WebFixer` and `%APPDATA%\WebFixer`.

## Safety

- Sites never see normal keyboard or mouse input, security keys, or a device you didn't choose. The app enforces this, not the add-on.
- A site can only ask for a device after you click something on it.
- Firefox settings change only while Firefox is closed. Before the first change, the app saves `prefs.js.before-webfixer` and, if you have one, `user.js.before-webfixer` in your profile.
- **Don't update keyboard firmware through Firefox.** An interrupted update can leave the keyboard unusable. Use Edge or Chrome.

## Privacy

Xenon Web Fixer sends nothing to anyone. The helper passes page addresses and findings to the app on your own PC. It has no accounts and no analytics. Site fixes, device permissions, the last check of each site (address without its query, and the findings) and speed results stay in `%APPDATA%\WebFixer`. *Measure* opens three public pages in Firefox: Wikipedia, MDN and mozilla.org.

## Limits

- Windows only. Firefox from the Microsoft Store isn't supported. There is no separate build for ARM PCs, and running this one there is untested.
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
node tests/files.e2e.mjs      # file and folder windows
node tests/tweaks.e2e.mjs     # tweaks and undo
powershell -ExecutionPolicy Bypass -File tests/window.ps1 -exe target\debug\webfixer.exe  # opens the app
node tests/gravastar.e2e.mjs  # live Gravastar site, needs the keyboard
node tests/speed.mjs          # tweak benchmark, run it alone
npx web-ext lint --source-dir helper
```

`src/` is the app and the program Firefox starts, `helper/` is the add-on, and `docs/design.md` explains the choices.

GitHub builds and tests every change. To publish a version, update it in `Cargo.toml`, then push a matching tag such as `v0.3.0`.

The helper has its own version in `helper/manifest.json`. Raise it only when the helper changes, then send it to Mozilla: [docs/mozilla.md](docs/mozilla.md). To try a change before that, load `helper/manifest.json` through `about:debugging#/runtime/this-firefox`.

## License

[MIT](LICENSE). Xenon Web Fixer is not made or endorsed by Mozilla. Firefox is a trademark of the Mozilla Foundation.
