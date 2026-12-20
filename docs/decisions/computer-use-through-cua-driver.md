# Agents use apps through Cua Driver's library, in a helper for each chat, from a copy in the repo

**Status:** Decided. Partly built: the copy, the helper and the `computer` server. Which computer the driver runs on is replaced by [computer-use-found-where-it-runs.md](computer-use-found-where-it-runs.md).
**First recorded:** 2026-12-11, in #3600.

An agent uses an app on the person's computer, such as a 3D printer's slicer, through Cua Driver. The driver reads what a window shows through the system's accessibility API, and clicks and types in a window without bringing it in front. It's taken as a library, not as Cua's program, and runs on a Mac and on Windows, on the computer the hub is on.

Each chat that uses an app gets its own driver, in a helper process its workspace's worker starts. On a Mac the helper also makes the chat's virtual display, a display with no screen behind it, so the chat's apps work off the person's screen. Windows has no such display in Cua Driver yet, so a chat's apps open on the person's desktop there. The helper is `roundhoused` in a separate mode. The worker serves the `computer` server's tools, built on the library's typed calls, and asks the hub when a chat first uses an app. The hub holds which apps the person allowed and which chat holds an app.

Cua's crates are a copy in `third_party/cua/`, on one of Cua Driver's releases, with our patches on top, as gpui-kit's are, and `tools/third-party-sync` keeps it, as `third_party/README.md` says.

## Chosen over

- **Cua Driver as the person's own server for their agent's CLI.** Nothing to build, but no switch, no allowed apps, no app held by one chat, and every app reachable.
- **Writing the driver ourselves.** The accessibility and input code for each platform, which Cua has written.
- **A desktop in each workspace's VM.** It can't reach the person's apps, sign-ins or printer.
- **A helper the hub starts, as the browser is served.** Installing an update restarts the hub at once, even with agents at work, so a step in progress would fail and every chat's display would go.
- **The driver linked into the worker.** An app whose accessibility hangs would hold up the workspace's agents, terminals and git. Two drivers side by side in one process weren't tried.
- **One driver shared by every chat.** It ran two agents' actions about one at a time, where a driver for each ran them side by side, each as fast as one alone.
- **A fork of Cua's repository, pinned by commit.** Every machine that builds would fetch the whole repository, 816 MB, and our patches would be reviewed in another repository.

## What it costs

- **Cua Driver changes fast.** It had 30 releases in 12 days, and each is merged with our patches.
- **On a Mac its input to a window in the background goes through SkyLight,** which Apple doesn't publish, so a macOS update can break it.
- **On a Mac, building it needs Xcode's command-line tools,** since its screen capture is partly Swift, and each program that links it needs the Swift runtime's path.
- **Each helper makes its own display only with our patch,** which takes each process's display serials from a separate block, since macOS refuses a serial another process's display has.
- **On Windows a chat's apps can come in front of the person's window,** until Cua adds a virtual display there ([trycua/cua#9184](https://github.com/trycua/cua/issues/9184)).
- **Allowing an app allows everything in it,** such as starting a print.
