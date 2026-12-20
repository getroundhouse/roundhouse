# The browser

Some pages a plain fetch can't read: a site refuses it, draws the page with JavaScript, or shows what's wanted only once something is clicked or typed. For those, agents can use a browser, a Chrome that the hub downloads from Google and runs on its computer, with no window.

It's off until you turn on **Let agents use a browser** in [Settings](../reference/settings.md#the-browser), where the switch says what the browser can reach. Agents started after you turn it on have the browser's tools, and those already running don't. Choosing [Restart agent](../reference/chats/finding-tabs-and-closing.md#tabs) in a chat tab's menu gives its agent the browser's tools.

## What an agent can do with it

- **Open a page and read it.** The agent gets the page's text, each link with its address, as a person would read it.
- **Act on it as a person would.** It lists what can be clicked or typed in, then clicks, types, fills a form, presses a key, scrolls, or answers a dialog. Each says what it did, such as which page loaded.
- **Look at it.** It takes a screenshot, or runs JavaScript in the page to read what the text leaves out.
- **Follow a tab the page opens,** and switch between the workspace's tabs.

## Each workspace has its own session

Each workspace has one session in the browser, which its chats share, with a tab for each chat. A session starts with nothing saved, and no workspace sees another's cookies or pages.

What a session keeps, such as a sign-in, is kept in memory only. It's lost when the session closes, so an agent signs in again after that. A session closes:

- **After 30 minutes unused.**
- **When a ninth opens.** At most 8 sessions are open at once, and the one used longest ago closes.
- **When the browser is turned off,** or exits.
- **When the hub restarts,** as it does for an update.

A chat whose session closed is told so the next time it uses the browser, except after the hub restarts.

## What it doesn't do

- **It opens only `http` and `https` addresses,** so an agent never reads a file of the hub's computer this way, or Chrome's own pages.
- **It isn't hidden.** Pages see an ordinary Chrome, but a site can still tell it's automated, or refuse it. An agent is told when a site refuses it, or when a page that asks it to prove it's a person stays.
- **It's no faster than the site.** Each tool waits for what it did, and says if the page was still loading when it stopped waiting.
