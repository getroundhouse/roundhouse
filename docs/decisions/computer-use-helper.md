# A chat's helper takes actions we define, one at a time, ends with the chat's agent, and leaves the apps it opened

**Status:** Decided. Partly built: the helper, its actions, and the worker that starts one for each chat. No agent is given the `computer` server yet, which #3631 builds.
**First recorded:** 2026-12-11, in #3630.

A worker and the helper it runs for a chat, as [computer-use-through-cua-driver.md](computer-use-through-cua-driver.md) says, write a line of JSON each way on the helper's stdin and stdout. The helper's first line says it's ready, or why it can't use apps. Each line after is an action of ours, one for each of the `computer` server's tools, such as opening an app with files in it, reading a window's elements or typing. Each answer has the agent's text, a sentence for the chat's step, whether it failed, and for a screenshot, the picture. Each read of a window numbers its elements, and an action names an element by its number. The types are in `crates/computer`, not in `protocol`, since a worker starts its helpers from the copy of the daemon it runs from, so both ends are one build.

The worker sends one action at a time, with 30 seconds for each, inside the 60 seconds Claude gives a tool call. A helper that doesn't answer in time is ended with its process group, and the chat's next action starts another. A helper also ends with the chat's agent or its worker, and the apps it opened stay open. It acts only in the apps it opened, each a new instance, so it never acts in a window the person has open.

The helper's driver holds one session for as long as the helper runs, so on a Mac the chat's display lasts while the chat is idle. Cua's default session ends after five idle minutes, and takes its display with it.

## Chosen over

- **The tool's name and the agent's arguments, passed to Cua's `call_tool`.** The least code, but our tools would take Cua's arguments, which change with its releases, and a list of names would be the only guard.
- **Cua's typed inputs, such as `ClickInput`.** Typed, but the worker would build Cua's inputs, so two crates would know Cua.
- **A helper that lasts as long as its chat,** through a flag on `AgentStop` when a person closes a chat. It differs only when an open chat's agent stops, through Restart agent, a move to another account or a crash, which is rare. The flag can be added later without a break.
- **Quitting the apps a chat opened as its helper ends.** Nothing would reach the person's screen, but anything unsaved in them would be lost.

## What it costs

- **When a chat's display goes, macOS moves its apps' windows onto the person's main screen,** just behind the window of the app in front, without the keyboard. It goes when the chat closes, its agent stops, or its helper is ended at a limit.
- **A new helper can't reach the apps the one before it opened,** so the agent opens them again.
- **A window an app opens between actions is on the person's screen** until the next action moves it onto the chat's display.
- **A window that can't be moved onto the chat's display stays on the person's screen,** and the agent acts in it there, such as a window whose size an app won't let be set.
