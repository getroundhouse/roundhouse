# A device is the key it dials as

**Status:** Decided, and built.
**First recorded:** 2026-12-16.

Every client dials its hub by a key the hub lists, as [`clients-dial-the-hub.md`](clients-dial-the-hub.md) says, and that key is the device the client is on, on every hub. It's the device that has a chat's conversation, and the caller that a retried request's receipt belongs to. A client's hello names its device only by what it's called, such as the computer's name, which the hub shows. The desktop app has a key for each data directory, kept as [`device-key-in-the-system-store.md`](device-key-in-the-system-store.md) says. The phone has one for the phone, and the command line uses the one in its file.

## Chosen over

- **An ID the desktop app made and kept in a `device-id` file, said in its hello.** It came with conversation mode, when the app reached the hub on its machine over a socket with no key, so the hub had nothing else to tell devices apart by. Once every client dialed by a key, it was a second identity that a client could state as it liked. Retried requests' receipts went by it too, and every command-line call shared an empty one.
- **Moving conversations from that ID to the key.** It needs the old ID said once more, and a path in the hub kept until someone removes it, for a chat in conversation mode at the moment of an update.

## What it costs

- A chat in conversation mode when the desktop app updates shows the conversation on another device until it's turned on again on the desktop.
- The `device-id` file stays in the app's data directory, unread.
- A desktop app from before this, on a hub that takes the device from the key, shows its own conversation as on another device until it updates.
- A request that the command line, or a desktop app from before this, retries across the hub's update, or across a rollback of the hub to before it, finds no receipt under its caller, so the hub does it again.
