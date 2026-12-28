# Getting the helper signed by Mozilla

Firefox keeps an add-on after a restart only when Mozilla has signed it. The helper is at <https://addons.mozilla.org/firefox/addon/web-fixer-helper/>.

For a new version, do steps 1 and 2, then open the add-on at <https://addons.mozilla.org/developers/addons> and upload the zip as a new version. The full list is how the first version was sent.

## Steps

1. Publish the matching app version on GitHub first. Mozilla's reviewers need it to try the helper.
2. Build the upload file: `npx web-ext build --source-dir helper --artifacts-dir target/helper --overwrite-dest`
3. Sign in at <https://addons.mozilla.org/developers/> and choose **Submit a New Add-on**.
4. Choose **On this site**. People then install it with one click and get updates automatically.
5. Upload the zip from `target/helper`. Tick Firefox for desktop only, not Android.
6. Answer **No** when asked about source code. Nothing in the helper is minified or generated.
7. Fill in the form with the text below and submit.

The add-on ID `helper@webfixer.local` and the version numbers can't be reused or changed after this.

## Summary

Lets the Xenon Web Fixer app for Windows repair sites you turn on: device access, file windows, "use Chrome" blocks and locked scrolling. Needs the free app.

## Description

Some websites don't work in Firefox. This helper lets the free Xenon Web Fixer app for Windows fix the ones you choose:

- Device access (WebHID), so keyboard and mouse setup pages can find your device. You pick the device, and each site gets only that one.
- File and folder windows on sites that expect Chrome's.
- Sites that refuse Firefox, by showing them a Chrome name.
- Pages that won't scroll.

Choose the toolbar button to check a page and see what is probably wrong.

You need the Xenon Web Fixer app, 64-bit Windows 10 or 11, and Firefox 142 or newer. Get the app at https://github.com/HumandubleOfficial/xenon-web-fixer/releases/latest

Xenon Web Fixer is not made or endorsed by Mozilla.

License: MIT

## Privacy policy

The helper passes data only to the Xenon Web Fixer app on your own computer. Nothing is sent to the developer or anyone else.

- When you check a page, the app gets its address without the part after "?", and the findings. A finding can include a few words from the page, such as "please use Chrome", and the names of blocked sites.
- When a site uses a device you allowed, the app gets the site's address and the messages between the site and the device.

The app keeps your site settings, device permissions and the last check of each site in %APPDATA%\WebFixer. Delete that folder to remove them.

## Notes for reviewers

The helper needs its companion app, which is open source: https://github.com/HumandubleOfficial/xenon-web-fixer (Windows, Rust).

To test: run XenonWebFixer.exe from the latest release, restart Firefox with the helper installed, open any https page and choose the toolbar button. The result appears in the app.

- nativeMessaging: talks to the app, which holds the settings and opens HID devices. Data goes only to that local program. It is declared as browsingActivity and websiteContent.
- https://*/*: users can turn on a fix for any site. Page scripts are registered only for sites the user turned on, and all of them are bundled.
- webRequest, webRequestBlocking: change the browser name in requests for sites where the user turned that on, and note which requests were blocked for the page check.
- http://localhost/*: lets web developers use the fixes on their own computer. The automated tests use it too.
- WebHID: a site sees no device until the user picks one in the helper's own window. The app refuses security keys and normal keyboard and mouse input.
