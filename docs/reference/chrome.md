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
- **CI turns off AppArmor's limit with `sysctl kernel.apparmor_restrict_unprivileged_userns=0`.** Only the container was tried, so whether the limit stops Chrome on an Ubuntu host wasn't seen.

## The pipe

- **With `--remote-debugging-pipe`, Chrome reads commands on file descriptor 3 and writes on 4,** on macOS and Linux. Each message is JSON ended by a NUL byte.
- **Closing the descriptor Chrome reads ends Chrome,** with exit code 0, in about 120 ms on the Mac.
- **Killing the browser's process alone ends its helpers.** On the Mac, with one tab open, none of the nine processes that had its profile in their arguments was left 40 ms after a `SIGKILL` to the browser only. `real_chrome/contexts.rs` checks that none of the browser's process group is left 3 seconds after the browser alone is killed, which held with 159.0.8154.59 on the Mac. CI runs it on Linux too, where it wasn't tried by hand. It doesn't run on Windows, where `process` can't ask whether a group still runs.
- **Chrome answers `Browser.close` at once, and sometimes hasn't exited 10 seconds later.** Seen on the Mac each time a field's `onfocus` had opened an alert, answered or not, and after a script closed two tabs a page had opened. It also happened now and then while the Mac was busy. The hub ends a Chrome that hasn't exited by then.
- **On Windows, `--remote-debugging-io-pipes=<reads>,<writes>` names the pipe's two handles,** beside `--remote-debugging-pipe`. Each is the decimal value of a handle Chrome inherits, and the one it reads comes first. This is from Chromium's source, `content/browser/devtools/devtools_agent_host_impl.cc`, and wasn't tried on Windows.
- **`Browser.getVersion` returns the product, `Chrome/158.0.8127.107`, and the headless user agent,** which names `HeadlessChrome/158.0.0.0`, with only the major version.
- **`Runtime.evaluate` works without `Runtime.enable`,** in a session that `Target.attachToTarget` with `flatten` gives.
- **Headless Chrome 159 can put an item in the Mac's menu bar, "Search with Chromium",** with a hidden window of that name, for its search box that opens from anywhere. A hub's Chrome showed it a few minutes into acting on pages. Started by hand with the hub's switches, on a new profile and on a copy of the hub's, it didn't in 100 seconds. `--disable-features=OmniboxEverywhere` turns the feature off: with it Chrome leaves the feature's setting, `omnibox_everywhere` in `Local State`, as it found it, and without it writes it at every start. *Unconfirmed:* that the switch keeps the item away, since nothing here made it appear.
- **`--no-startup-window` starts the browser with no window, and it keeps running.** A page in a context from `Target.createBrowserContext` then needs `newWindow: true` in `Target.createTarget`. Without it, Chrome refuses with "Failed to open new tab - no browser is open".

## What a page sees

On the Mac, a page on `127.0.0.1` and a frame from `localhost` read these. A frame from another port of `127.0.0.1` is the same site as the page, so a test of a frame from another site serves it from `localhost`.

| What the page reads | Headless, with no switches | With the hub's switches |
|---|---|---|
| `navigator.userAgent`, in the page and the frame | `HeadlessChrome/158.0.0.0` | `Chrome/158.0.0.0` |
| `navigator.webdriver`, in the page and the frame | `true` | `false` |
| `outerWidth` × `outerHeight` | 756 × 556 | 1440 × 900 |
| `innerWidth` × `innerHeight` | 756 × 413 | 1440 × 757 |
| `screen.width` × `screen.height`, in the page and the frame | 800 × 600 | 1920 × 1080 |
| `fullVersionList`, `platformVersion` and `architecture` from `getHighEntropyValues` | Filled, as `27.2.1` and `arm` | Empty |
| `navigator.userAgentData.brands` | `Not.A/Brand` and `Chromium` | `Not.A/Brand` and `Chromium` |

With the hub's switches, the request for each page and frame sends the same `User-Agent` as `navigator.userAgent`. On Linux in the container, the page and the frame read `Chrome/158.0.0.0` with `Linux` in it, `navigator.webdriver` false and a window of 1440 × 900.

**A user agent set for each page, with `Network.setUserAgentOverride`, doesn't reach a frame from another site.** That frame still read `HeadlessChrome`, and the page's brands came back empty.

**`--screen-info={1920x1080}` sets the screen in the page and in a frame from another site,** and with `--window-size=1440,900` the window is 1440 × 900 at (22, 22) on it. Without it, both read 800 × 600 whatever the window. A screen the size of the window, `--screen-info={1440x900}`, has the window at (22, 22) too, so it runs 22 pixels past the screen's right and bottom edges. With either, `availLeft` and `availTop` are 0 and `availWidth` × `availHeight` is the whole screen, which a desktop with a menu bar or task bar doesn't have. A screen set for each tab, with `Emulation.setDeviceMetricsOverride` and its `screenWidth` and `screenHeight`, with `width` and `height` 0 so the window is left alone, reached the page and not the frame, which still read 800 × 600.

## Audio output

**With `--disable-audio-output`, a page can play sound without Chrome using the Mac's audio output.** On macOS 27.3.1 with headless Chrome 159.0.8154.112, an `audio` element's playback time advanced with `muted` false. A Web Audio oscillator also ran and the page could measure its signal.

During both kinds of playback, Core Audio reported no active output for Chrome (`kAudioProcessPropertyIsRunningOutput`). With `--mute-audio` or with neither switch, it reported active output. That tells whether Chrome uses the device, regardless of the volume.

**A page saw the same output device list and latency with all three settings.** Without device permissions, `enumerateDevices()` listed one unnamed audio output. The page's `AudioContext` reported `running`, 48 kHz and an `outputLatency` of 16 ms.

One timing differed on this Mac. During playback, `currentTime` settled about 21 ms ahead of `getOutputTimestamp().contextTime` with `--disable-audio-output`, and 22 ms ahead otherwise. That difference alone doesn't identify the switch across machines.

## Contexts and tabs

Seen on the Mac, with the hub's switches.

- **`Target.setAutoAttach` on the browser, with `waitForDebuggerOnStart` and `flatten`, attaches every new target, and holds each until `Runtime.runIfWaitingForDebugger` is sent in its session.** That's a tab from `Target.createTarget`, attached before the answer that made it arrives, and a tab a page opens. It's also targets nobody asked for, each in a context: `service_worker` targets of the extensions Chrome comes with, at `chrome-extension://` addresses, an `other`, and `browser_ui` targets at `chrome://omnibox-popup.top-chrome/`. A target that isn't let run hangs.
- **A tab a page opens has an `openerId`, and a tab from `Target.createTarget` has none.** That held for `window.open`, `window.open` with `noopener`, and a link with `target="_blank"` and `rel="noopener"` or `rel="opener"`. Its `canAccessOpener` was false for the two with `noopener`. Each opened in its opener's context, with `Runtime.evaluate`'s `userGesture`.
- **Closing a held popup can leave the opening page waiting in `window.open`.** With Chrome 159 on Mac, `Target.closeTarget` closed the popup before it asked for its address. Once Chrome detached the popup, it refused `Runtime.runIfWaitingForDebugger` in that session and the opening page was still waiting after 10 seconds. Sending the command in the opening page’s session released it even after the detach. With `noopener`, closing the popup alone was enough. Letting the popup run before closing it let it ask for its address.
- **`Target.disposeBrowserContext` detaches every tab in the context,** with a `Target.detachedFromTarget` for each.
- **`Page.captureScreenshot` with `format: png` draws a tab behind another,** at the size of its window, `innerWidth` and `innerHeight` times `devicePixelRatio`, as `real_chrome/pages.rs` checks. It's sent in the tab's session. `Target.getTargetInfo` with the tab's `targetId`, sent to the browser, says its page's `title` and `url`.

## Pages

Seen on the Mac, with the hub's switches, as `real_chrome/loading.rs`, `elements.rs` and `addresses.rs` check.

- **The hub sends `Page.enable` and `Page.setLifecycleEventsEnabled` in a tab's session as it attaches, before it's let run.** Sent once a dialog was open, `Page.enable` never answered. In tabs a page opened, waiting for both answers before letting the tab run held some tabs from running, so the three are sent in order and answered together. With both, a tab says `Page.frameNavigated`, `frameStartedLoading`, `frameStoppedLoading`, `lifecycleEvent` with `init` and `networkAlmostIdle`, and `javascriptDialogOpening` and `javascriptDialogClosed`. Its main frame's ID is its target's.
- **Going back to a page Chrome kept in its back/forward cache says `frameNavigated` and `frameStoppedLoading`, and no `loadEventFired`.** So a page has loaded once its document has changed and it has stopped loading. Its `frameNavigated` has `type` `BackForwardCacheRestore`, and no `networkAlmostIdle` follows, so the hub takes its network as quiet. Waiting for that event made each going back to a page from the cache take 3 seconds.
- **`performance.getEntriesByType('navigation')[0].responseStatus` is the page's HTTP status,** without `Network.enable`.
- **While a dialog is open, `Runtime.evaluate`, `Page.captureScreenshot` and `Accessibility.getFullAXTree` don't answer.** `Target.getTargetInfo` does. So do `Page.bringToFront` and `Page.getNavigationHistory` in the tab's session, within 3 ms of being sent with an alert open, on 159.0.8154.59.
- **A command still waiting in a tab's session as the tab closes is never answered.** A `Runtime.evaluate` of a promise that never settles, in a tab a timer then closed, waited out its limit. So the hub fails what waits in a tab as the tab goes.
- **A link whose `href` doesn't parse, such as `http://[::1`, gives the attribute as it's written for `a.href`,** and `new URL` of that throws. `http://{{url}}` parses.
- **`Runtime.evaluate` with a `timeout` stops a script that never ends,** saying "Execution was terminated", and the page answers after.
- **`Page.navigate` to a port Chrome won't open, such as 1 on `127.0.0.1`, answers with `errorText` `net::ERR_UNSAFE_PORT`.** Just after, `Target.getTargetInfo` says the tab's `url` is empty, and the page's `location.href` is `chrome-error://chromewebdata/`.
- **The hub never sends `Runtime.enable`, which a page can tell.** A page that logs an `Error` whose `stack` getter counts its reads, with `console.debug`, read 0 both with only `Page` enabled and with `Runtime` enabled. So on 158 that way of telling shows neither. `crates/browser/src/client/connection.rs` lists what else is never sent.

## Elements

Seen on the Mac, as `real_chrome/elements.rs` checks.

- **`Accessibility.getFullAXTree`, `DOM.resolveNode`, `DOM.describeNode` and `DOM.getBoxModel` answer with no domain enabled.**
- **`getFullAXTree` lists its `nodes` a level at a time, not in the page's order.** Following each node's `childIds` from the root puts them in the page's order.
- **A frame from another site is a node with the role `Iframe` and no children.** Its elements come from attaching to the frame's target, with `Target.attachToTarget` given the frame's ID as `targetId`, and `getFullAXTree` in that session. A frame from the page's site is in the page's target, and `getFullAXTree` with its `frameId` lists it.
- **`getFullAXTree` gives a password field's value as one `•` for each character,** never what's typed in it, as `real_chrome/typing.rs` checks. An element that holds a password field has no value.
- **`DOM.getBoxModel` of an element in a frame from another site is where it is in its frame.** Adding the left and top of the box of the frame's element, from `DOM.getFrameOwner` and `getBoxModel` in the page's session, gives where it is in the tab.

## Addresses

Seen on the Mac, as `real_chrome/addresses.rs` checks.

- **A page can't send its tab, or open a tab, to a `file:` address or a `chrome:` page.** From a blank tab and from a page on `127.0.0.1`, setting `location`, and `window.open` with a user gesture, left the tab where it was and opened none. So did a click, as `Input.dispatchMouseEvent` sends it, on a link to either, in the tab or with `target="_blank"`.
- **`Page.navigate` opens a `file:` address,** and `history.back()` from a page on `127.0.0.1` returns to one in the tab's history. So the hub checks an address before it sends it, and every tool checks the address of what its tab shows.

## Acting

Seen on the Mac with Chrome 158, as `real_chrome/acting.rs` and `typing.rs` check.

- **A click's `mouseReleased` isn't answered while a dialog the click opened is open.** So a click ends when the dialog opens.
- **A tab a page opens goes in front, and the opener's page is then `hidden`.** Its `mouseMoved` events go unanswered, though presses and releases are answered. `Page.bringToFront` in the opener's session makes it visible again.
- **`DOM.getNodeForLocation` takes whole pixels in the page, not the window, and finds only what's in view.** It refuses a fractional point as "Invalid parameters", and a point out of view as "No node found at given location". Adding `pageX` and `pageY` from `Page.getLayoutMetrics` gives the page's point.
- **It finds what's in frames from the page's site,** returning the deepest node, such as the text's `span` inside a button.
- **`DOM.getContentQuads` gives a quad for each line of a link that wraps,** so the middle of the link's whole box can be on nothing. For frames from the page's site, the quads are already where they are in the tab.
- **A navigation begins within about 15 ms of a click.** A link said `frameRequestedNavigation`, then `frameStartedLoading`. A form's submit began within 4 to 14 ms. A script that set `location` after a 300 ms timer began at 312 ms.
- **A link to a part of the page, and `history.pushState`, say `frameStartedLoading` and `frameStoppedLoading` within 10 ms,** with `navigatedWithinDocument` and no `frameNavigated`. So does a link answered with 204, which loads nothing.
- **A page that changes its address with `history.pushState` and then fetches says no lifecycle event, `networkAlmostIdle` included.** Its load stopped at 10 ms, and only `Network.requestWillBeSent` and `loadingFinished` said when the fetch began and ended. `Network.enable` answered in 4 ms, so the hub enables it for each tool that moves a page, and disables it after.
- **Chrome can report `Page.frameStoppedLoading` before `Network.requestWillBeSent` for the page's next results.** On macOS with Chrome 159.0.8154.112, this happened both when a click called `fetch` immediately after `history.pushState` and when going back triggered a fetch in `popstate`.
- **Neither `Network.enable` nor `Network.disable` answers while a dialog is open.** One sent then answered once the dialog was answered, after a `fetch` the answer began, which it didn't see. So following stays on while a dialog an action opened is open.
- **A link with `target="_blank"` says `Page.windowOpen` within 10 ms,** then a new target. A download link says only `Page.downloadWillBegin` and its cancelled progress, and nothing of loading.
- **Going back to a page in the back/forward cache says `frameStartedNavigating` with `navigationType` `historyDifferentDocument`,** then `frameStartedLoading` and `frameStoppedLoading`, and only then `frameNavigated`.
- **A new page says `networkAlmostIdle` about a second after it loads,** which each action that loads one waits for.
- **A page with three requests left unanswered says no `networkAlmostIdle`.** With a fetch every 100 ms beside them, none came within 3 seconds of its load, on 159.0.8154.59. So waiting for it is bounded, as `real_chrome/loading.rs` checks.
- **A page can poll and show all its text before `Page.frameStoppedLoading`.** On macOS with Chrome 159.0.8154.112, holding back the final space of the HTML response let the page poll while Chrome still reported the frame loading.
- **Enter submits a form only with `text: "\r"` in its `keyDown`.** A form with two text fields and no submit button isn't submitted by Enter, as the HTML standard has it.
- **A click on a `<select>` shows no list.** The page hears `mousedown` and nothing changes, so an option is chosen by setting it and sending `input` and `change`.
- **A click on a file input chooses no file.** The page hears `click`, then `cancel`, with no files, and no tab, dialog or `Page.fileChooserOpened` follows.
- **`Input.insertText` replaces what's selected, and an empty text deletes it.** It types into the focused element, in a frame from another site too.

## Real pages

Measured by hand with five pages, each loaded once: two shops' search results, a news site's front page, a long encyclopedia article, and a list of links that people vote on. Each loaded in 0.8 to 3.8 seconds, with no challenge and no refusal. Other pages weren't tried, and five are too few to say how they'd measure.

- **A page's text, with each link's whole address, was 5,615 to 425,021 characters.** A shop's was 91,142 and 155,419, and links' addresses were 68% and 85% of it. The longest address was 1,496 characters.
- **Giving an address on the page's site as its path, and cutting any past 100 characters, brings a shop's text to 55,604 and 52,223 characters, of which addresses are 47% and 55%.** Most of each shop's links were to its own site, and none of their paths was over 100 characters, so what's cut is a query. The cut was worked out from the text saved with whole addresses, taking the site most links went to as the page's, rather than by loading the pages again. The limit cut 29% and 88% of a shop's addresses, and at most 2% of the other pages'. A limit of 150 left addresses at 51% and 64% of a shop's text.
- **So the hub's limit of 40,000 holds all of the front page and the list, and about 21,000 and 18,000 characters of a shop's words,** from 14,000 and 6,000 with whole addresses. The article's text was 338,828 characters, and its first 40,000 hold about 23,000 of words either way.
- **Each page had 125 to 4,025 elements a person can act on,** and 2 and 5 of them were in frames from other sites. `snapshot`'s list of them was 5,655 to 114,611 characters, and a shop's was 25,551 and 27,491. So the hub's limit of 30,000 holds all of four, and the start of the article's.

## Downloads

Seen on the Mac, for a link with `download`, a page sent to an address that answers with `Content-Disposition: attachment`, and a link to a `blob:` address with `download`.

- **In a context whose `Browser.setDownloadBehavior` is `deny`, each download begins and is cancelled at once, with nothing received.** With `eventsEnabled`, each says `Browser.downloadWillBegin`, then `Browser.downloadProgress` with 0 bytes received and `canceled`. The server is still asked for the file. Nothing in the profile, or in `~/Downloads`, held the file's name or its bytes.
- **A context with no download behavior set, or with `default`, cancels them too.** With `default`, the `blob:` download received its 10 bytes before it was cancelled. So `deny` keeps downloads off the disk whatever headless Chrome does by default.
- **With `allow` and a `downloadPath`, each was written there.**

## What's kept on disk

Seen on the Mac.

- **A cookie a page sets with `max-age`, in the default context, is written to `Default/Network/Cookies` in the profile within about 30 seconds,** and not within 12. It was still there after Chrome closed.
- **One set in a context from `Target.createBrowserContext` never is.** Neither was what the page kept in `localStorage` and IndexedDB. Nothing in the profile named either, 53 seconds after they were set, after the context was disposed, or after Chrome closed.
- **Chrome for Testing starts two `chrome_crashpad_handler`s, each in a separate process group, with launchd as their parent rather than the browser,** and neither carries `--user-data-dir`. Their `--database=` is `~/Library/Application Support/Google/Chrome for Testing/Crashpad`, outside the profile, and each start writes its `settings.dat` there. It held no report after these runs.
- **`--disable-breakpad`, `--disable-crash-reporter`, both together, and `--crash-dumps-dir` don't move it.** With each, both handlers still started with that `--database=`, and `settings.dat` there was written again.
- **`BREAKPAD_DUMP_LOCATION` in the browser's environment does,** so the hub sets it to `Crashpad` in the profile, which goes as the browser stops. Both handlers started with it as their `--database=`, Chrome made the folder, with `settings.dat` and the folders for reports, and nothing in `~/Library/Application Support/Google/Chrome for Testing` changed. The profile was still removed as the browser stopped, and no handler was left. On Linux and Windows, where the handlers keep their database and whether this moves it weren't tried.

## In CI

`cargo run -p browser --example chrome_for_tests` brings the build in `target/tmp/chrome-for-testing/<platform>` up to Stable's, and starts it once. CI runs it before the tests, so the test that starts the real browser only starts it. The Linux job caches the folder by Stable's version, and starts the build it has when Google's listing can't be read. The Mac's sticky disk keeps the folder.
