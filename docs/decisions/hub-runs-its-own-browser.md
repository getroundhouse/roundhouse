# The hub downloads and runs Chrome, and serves it to agents as the `browser` server

**Status:** Decided, and built: the hub downloads and starts Chrome, with a private session for each workspace and a tab for each chat, while a switch in Settings has it on. An agent launched then is given the `browser` server, whose tools open, read, click and type in `http` and `https` pages.
**First recorded:** 2026-12-07, in #3464.

An agent opens a page with a tool of the `browser` server, and the page loads in a headless Chrome on the hub's machine. The page sees an ordinary Chrome: no `HeadlessChrome` in its user agent, `navigator.webdriver` false, and a window of 1440×900.

The browser is Chrome for Testing, the builds of Chrome that Google publishes for automation. The hub downloads it into its data directory, and follows Google's Stable channel itself. Roundhouse pins no version and publishes no digests, so a security release reaches a hub with nobody at Roundhouse doing anything.

Each workspace has one session in the browser, with nothing saved at first. Agents act through small tools on numbered elements, which click and type as well as read. An action returns what changed, with the text of a new page.

## Chosen over

- **The Chrome installed on the person's machine.** The hub that downloads its browser needs no Chrome installed, on any machine it runs on.
- **Chrome on the worker's machine.** In a sandbox, it never cleared Cloudflare's challenge.
- **Firefox.** Mozilla signs its digests, but Firefox read fewer sites, can't turn off `navigator.webdriver` at launch, and writes a session's cookies to disk.
- **A version Roundhouse pins, with digests it publishes,** by hand or from a scheduled job. Each security release would wait for that.
- **Playwright's MCP server.** It always offers `browser_run_code_unsafe`, which runs code on the machine it's on. It has no authentication, and its upload tools read file paths on that machine. It gives a session to each connection, not to each workspace.
- **Agents sending the browser's protocol themselves,** as WebDriver BiDi commands or scripts. Every guarantee would become a filter over every command and ID. Models write raw BiDi poorly, and the transcript would show scripts rather than what happened.
- **The browser's tools in Roundhouse's server.** A CLI couldn't tell the browser from Roundhouse's other tools. So a permission rule, or turning a server off, would cover both.
- **The browser as one of the hub's tool servers, through the worker's proxy.** A worker in a sandbox can't reach the hub at a web address, and the proxy doesn't say which workspace is calling.

## What it costs

- **The download is trusted on HTTPS to Google alone.** Google's listing gives each build's address, and no size, digest or signature. The Mac build is signed ad hoc, not by Google. It's the one download the hub doesn't check against a digest.
- **A new Stable build reaches the hub untried.** The build before stays on disk, and the hub starts it when the new one won't start.
- **A Mac's build is about 200 MB to download and 400 MB on disk,** and the hub keeps two builds.
- **Its brands name only Chromium,** where Google Chrome's also name Google Chrome.
- **A page can still tell it from a Chrome with a window,** by the client hints that `--user-agent` leaves empty, as `docs/reference/chrome.md` says.
- **The browser reaches what the hub's machine does,** private addresses included.
- **A Linux hub needs Chrome's libraries installed,** and user namespaces for Chrome's sandbox, as `docs/reference/chrome.md` says.
