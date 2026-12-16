# Each app keeps its key only in the system's credential store

**Status:** Decided, and built.
**First recorded:** 2026-12-16.

An app's key is its identity to every hub. The desktop app has one for each data directory, which its own computer's hub knows it by too, and the iPhone app has one for the phone. Each keeps it only in the system's credential store: the Keychain on a Mac or a phone, Credential Manager on Windows, and the Secret Service on Linux. Both go through `crates/device-key`, which reaches each store through keyring-core and the store the keyring project maintains for it, and is asked from a dial's thread, never the UI's. On a phone and on Windows, the key stays on that device, out of backups and roaming.

While the store can't give the key, as when it's locked, refuses, isn't running or fails, the app connects to no hub and says why, and the next try asks the store again. No failure or wait gives the app another key. A key is made only once the store has said, without an error, that it holds none, and it's used only once the store gives it back.

The first time a desktop version with this runs, it moves the key from where builds before it kept it, through GPUI's calls, and deletes that entry only once the store gives back the same key. It never reads the file those builds used where the store refused. The phone keeps the entry it already had.

The command line keeps its key in a file only its user can read, as [`clients-dial-the-hub.md`](clients-dial-the-hub.md) says, and a hub installed as a service needs nothing from the credential store.

## Chosen over

- **A key in a file where the store refuses or takes over ten seconds.** A store that answered later gave the app a second identity, which a paired hub never listed.
- **GPUI's credential calls.** They need the app's context, and on Linux skipped an item whose label couldn't be read, so a failure could look like no key.
- **Each app's own code for its store.** The phone called the Keychain itself, with its own rules, and only the desktop read a new key back before using it.
- **Moving the key from the file builds before this used where the store refused.** That file served every data directory, and the key that pairs the app with other hubs isn't kept in a file. The app makes a new key, which this computer's hub admits when the app dials it.
- **A file for a new identity where the store is known not to exist.** `ServiceUnknown` says only what the bus could start then. In a disposable Linux session, a store opened after GNOME Keyring started worked in the same process.

## What it costs

- A Linux desktop without a Secret Service reaches no hub, its own included, until one runs.
- While the store can't give the key, the desktop app can't stop or restart its hub either, since each dials it.
- A desktop build from before this, run again, makes a new key where the moved one was deleted, which a paired hub doesn't list.
- A desktop app that used that file gets a new key, so its own hub no longer ties it to what the hub recorded against the old one.
