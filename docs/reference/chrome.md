# Chrome for Testing

What Chrome for Testing, the builds of Chrome that Google publishes for automation, does under the hub, as found by experiment. Each fact names the Chrome it was seen on: 158.0.8127.107 on macOS 27.2.1 on Apple silicon, or the same build for Linux on arm64 in an `ubuntu:26.04` container. [The hub downloads and runs it](../decisions/hub-runs-its-own-browser.md), and `crates/browser` depends on these.

## The download

- **Google's listing is `https://googlechromelabs.github.io/chrome-for-testing/last-known-good-versions-with-downloads.json`.** Its Stable build is at `channels.Stable`, with a `version` and a `downloads.chrome` list of `platform` and `url`. The platforms are `mac-arm64`, `mac-x64`, `linux64`, `linux-arm64`, `win64` and `win32`. It gives no size, digest or signature, and is served with `cache-control: max-age=600`.
- **A build's zip holds one folder, `chrome-<platform>/`.** The program is `Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing` in it on a Mac, `chrome` on Linux and `chrome.exe` on Windows.
- **The Mac's zip has 674 entries, and 5 are symbolic links,** such as `Versions/Current` to `158.0.8127.107` in the app's framework. It's about 200 MB, and 394 MB unpacked.
- **The Mac's app is signed ad hoc, by the linker.** So `codesign --verify --deep --strict` fails it, with "code has no resources but signature indicates they must be present". It fails the same whether `unzip` or the hub unpacked it, and the app starts either way.
- **The Linux zip holds `deb.deps` and `rpm.deps`,** which list the packages Chrome needs, and `chrome_sandbox`, Chrome's setuid sandbox. The hub unpacks no setuid bit, so that sandbox isn't one Chrome can use.

## Starting it on Linux

- **On Ubuntu 26.04 on arm64, Chrome starts once these are installed:** `libasound2t64`, `libatk1.0-0t64`, `libatk-bridge2.0-0t64`, `libatspi2.0-0t64`, `libcairo2`, `libcups2t64`, `libdbus-1-3`, `libgbm1`, `libglib2.0-0t64`, `libnspr4`, `libnss3`, `libpango-1.0-0`, `libxcomposite1`, `libxdamage1`, `libxfixes3`, `libxkbcommon0` and `libxrandr2`. They're the libraries `ldd` said were missing, by their names on 26.04.
- **Chrome's sandbox makes a user namespace,** and Chrome exits at once when it can't. Under Docker's default seccomp profile, which refuses it, Chrome printed "No usable sandbox!" and named AppArmor's limit on Ubuntu 23.10 and later. With seccomp unconfined, it started. The hub never passes `--no-sandbox`.
- **CI turns off AppArmor's limit with `sysctl kernel.apparmor_restrict_unprivileged_userns=0`.** *Unconfirmed*, since only the container was tried.

## The pipe

- **With `--remote-debugging-pipe`, Chrome reads commands on file descriptor 3 and writes on 4,** on macOS and Linux. Each message is JSON ended by a NUL byte.
- **Closing the descriptor Chrome reads ends Chrome,** with exit code 0, in about 120 ms on the Mac.
- **On Windows, `--remote-debugging-io-pipes=<reads>,<writes>` names the pipe's two handles,** beside `--remote-debugging-pipe`. Each is the decimal value of a handle Chrome inherits, and the one it reads comes first. This is from Chromium's source, `content/browser/devtools/devtools_agent_host_impl.cc`, and wasn't tried on Windows.
- **`Browser.getVersion` returns the product, `Chrome/158.0.8127.107`, and the headless user agent,** which names `HeadlessChrome/158.0.0.0`, with only the major version.
- **`Runtime.evaluate` works without `Runtime.enable`,** in a session that `Target.attachToTarget` with `flatten` gives.
- **`--no-startup-window` starts the browser with no window, and it keeps running.** A page in a context from `Target.createBrowserContext` then needs `newWindow: true` in `Target.createTarget`. Without it, Chrome refuses with "Failed to open new tab - no browser is open".

## What a page sees

On the Mac, a page on `127.0.0.1` and a frame from `localhost` read these. A frame from another port of `127.0.0.1` is the same site as the page, so a test of a frame from another site serves it from `localhost`.

| What the page reads | Headless, with no switches | With the hub's switches |
|---|---|---|
| `navigator.userAgent`, in the page and the frame | `HeadlessChrome/158.0.0.0` | `Chrome/158.0.0.0` |
| `navigator.webdriver`, in the page and the frame | `true` | `false` |
| `outerWidth` × `outerHeight` | 756 × 556 | 1440 × 900 |
| `innerWidth` × `innerHeight` | 756 × 413 | 1440 × 757 |
| `screen.width` × `screen.height` | 800 × 600 | 800 × 600 |
| `fullVersionList`, `platformVersion` and `architecture` from `getHighEntropyValues` | Filled, as `27.2.1` and `arm` | Empty |
| `navigator.userAgentData.brands` | `Not.A/Brand` and `Chromium` | `Not.A/Brand` and `Chromium` |

With the hub's switches, the request for each page and frame sends the same `User-Agent` as `navigator.userAgent`. On Linux in the container, the page and the frame read `Chrome/158.0.0.0` with `Linux` in it, `navigator.webdriver` false and a window of 1440 × 900.

**A user agent set for each page, with `Network.setUserAgentOverride`, doesn't reach a frame from another site.** That frame still read `HeadlessChrome`, and the page's brands came back empty.

## In CI

`cargo run -p browser --example chrome_for_tests` brings the build in `target/tmp/chrome-for-testing/<platform>` up to Stable's, and starts it once. CI runs it before the tests, so the test that starts the real browser only starts it. The Linux job caches the folder by Stable's version, and starts the build it has when Google's listing can't be read. The Mac's sticky disk keeps the folder.
