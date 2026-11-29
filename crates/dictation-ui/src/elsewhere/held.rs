//! The right Command key held alone, from the keys pressed anywhere: pressed, it listens, let go of, what was said goes
//! in, and any other key pressed meanwhile makes it a shortcut, which cancels what it heard.

use std::time::Duration;

/// Held this long with no other key, it's taken to dictate rather than to start a shortcut, so what's playing is
/// quieted and the recording kept only from then. A shortcut's other key comes sooner after Command than this.
pub const RIGHT_COMMAND_DICTATES_AFTER: Duration = Duration::from_millis(300);

/// A key pressed or let go of anywhere, as the watch tells of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(any(target_os = "macos", test, feature = "testing")),
    expect(dead_code, reason = "Only a Mac hears keys pressed in other apps")
)]
pub(crate) enum Key {
    /// The right Command key went down, `alone` if no other modifier was held as it did.
    RightCommandDown {
        alone: bool,
    },
    RightCommandUp,
    /// Any other key, a modifier among them, or a click, which with Command held is a shortcut.
    Other,
}

/// What holding the key asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asks {
    /// It was pressed alone: start hearing what's said.
    Listen,
    /// It was let go of: what was said goes in.
    Insert,
    /// Another key made it a shortcut: drop what was heard.
    Cancel,
}

/// Where the key is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Hold {
    #[default]
    Up,
    /// Held alone, so far.
    Held,
    /// Held as part of a shortcut, until it's let go of.
    Shortcut,
}

impl Hold {
    /// Follows `key`, and says what it asks for.
    pub(crate) fn pressed(&mut self, key: Key) -> Option<Asks> {
        let (next, asks) = match (*self, key) {
            (Hold::Up, Key::RightCommandDown { alone: true }) => (Hold::Held, Some(Asks::Listen)),
            (Hold::Up, Key::RightCommandDown { alone: false }) => (Hold::Shortcut, None),
            (Hold::Held, Key::RightCommandUp) => (Hold::Up, Some(Asks::Insert)),
            // Another key makes it a shortcut. So does the key pressed again, since a modifier doesn't repeat: a release
            // went unheard, as when the system stopped telling of keys a moment, and dropping what was heard keeps a
            // recording or a mute from staying on until the next release.
            (Hold::Held, Key::Other | Key::RightCommandDown { .. }) => (Hold::Shortcut, Some(Asks::Cancel)),
            (Hold::Shortcut, Key::RightCommandUp) => (Hold::Up, None),
            // A release of what was never heard pressed, or more of a shortcut.
            (Hold::Up, Key::RightCommandUp | Key::Other)
            | (Hold::Shortcut, Key::RightCommandDown { .. } | Key::Other) => (*self, None),
        };
        *self = next;
        asks
    }
}

/// What a Mac's event says of the keys, from its type, its key code and its flags, as the watch reads them. Only a Mac
/// watches, and this takes plain numbers, so it's built for tests everywhere.
#[cfg(any(target_os = "macos", test))]
pub(crate) mod mac_event {
    use super::Key;

    /// `kCGEventLeftMouseDown`, `kCGEventRightMouseDown`, `kCGEventKeyDown`, `kCGEventFlagsChanged` and
    /// `kCGEventOtherMouseDown`, the events the watch asks for.
    pub(crate) const LEFT_MOUSE_DOWN: u32 = 1;
    pub(crate) const RIGHT_MOUSE_DOWN: u32 = 3;
    pub(crate) const KEY_DOWN: u32 = 10;
    pub(crate) const FLAGS_CHANGED: u32 = 12;
    pub(crate) const OTHER_MOUSE_DOWN: u32 = 25;

    /// `kVK_RightCommand`, which is the right Command key whatever the keyboard's layout.
    const RIGHT_COMMAND: i64 = 0x36;
    /// `NX_DEVICERCMDKEYMASK`, set while the right Command key is down, apart from the left one.
    const RIGHT_COMMAND_DOWN: u64 = 0x10;
    /// `NX_DEVICELCMDKEYMASK`, set while the left one is.
    const LEFT_COMMAND_DOWN: u64 = 0x08;
    /// Shift, Control, Option and Fn, as `kCGEventFlagMaskShift`, `kCGEventFlagMaskControl`,
    /// `kCGEventFlagMaskAlternate` and `kCGEventFlagMaskSecondaryFn` have them.
    const OTHER_MODIFIERS: u64 = 0x2_0000 | 0x4_0000 | 0x8_0000 | 0x80_0000;

    /// The key an event of `kind` says was pressed or let go of, from its key code and flags, or `None` for an event
    /// that says neither.
    pub(crate) fn key(kind: u32, code: i64, flags: u64) -> Option<Key> {
        match kind {
            FLAGS_CHANGED if code == RIGHT_COMMAND => Some(if flags & RIGHT_COMMAND_DOWN == 0 {
                Key::RightCommandUp
            } else {
                Key::RightCommandDown { alone: flags & (OTHER_MODIFIERS | LEFT_COMMAND_DOWN) == 0 }
            }),
            FLAGS_CHANGED | KEY_DOWN | LEFT_MOUSE_DOWN | RIGHT_MOUSE_DOWN | OTHER_MOUSE_DOWN => Some(Key::Other),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::mac_event::{FLAGS_CHANGED, KEY_DOWN, LEFT_MOUSE_DOWN, key};
    use super::{Asks, Hold, Key};

    fn after(keys: &[Key]) -> (Hold, Vec<Option<Asks>>) {
        let mut hold = Hold::default();
        let asks = keys.iter().map(|key| hold.pressed(*key)).collect();
        (hold, asks)
    }

    const DOWN: Key = Key::RightCommandDown { alone: true };

    #[test]
    fn held_alone_it_listens_and_let_go_of_it_inserts() {
        assert_eq!(after(&[DOWN, Key::RightCommandUp]), (Hold::Up, vec![Some(Asks::Listen), Some(Asks::Insert)]));
    }

    #[test]
    fn another_key_while_its_held_cancels_and_letting_go_then_does_nothing() {
        let (hold, asks) = after(&[DOWN, Key::Other, Key::Other, Key::RightCommandUp]);

        assert_eq!(asks, [Some(Asks::Listen), Some(Asks::Cancel), None, None]);
        assert_eq!(hold, Hold::Up, "the next press can dictate");
    }

    #[test]
    fn pressed_with_another_modifier_held_it_is_a_shortcut_from_the_start() {
        let (hold, asks) = after(&[Key::RightCommandDown { alone: false }, Key::RightCommandUp, DOWN]);

        assert_eq!(asks, [None, None, Some(Asks::Listen)]);
        assert_eq!(hold, Hold::Held);
    }

    #[test]
    fn keys_while_its_up_ask_for_nothing() {
        assert_eq!(after(&[Key::Other, Key::RightCommandUp, DOWN]).1, [None, None, Some(Asks::Listen)]);
    }

    #[test]
    fn pressed_again_while_its_held_a_release_was_missed_and_it_cancels() {
        let (hold, asks) = after(&[DOWN, DOWN, Key::RightCommandUp, DOWN]);

        assert_eq!(asks, [Some(Asks::Listen), Some(Asks::Cancel), None, Some(Asks::Listen)]);
        assert_eq!(hold, Hold::Held);
    }

    #[test]
    fn a_macs_events_say_the_right_command_key_apart_from_the_rest() {
        let right = 0x10_0000 | 0x10;

        assert_eq!(key(FLAGS_CHANGED, 0x36, right), Some(Key::RightCommandDown { alone: true }));
        assert_eq!(key(FLAGS_CHANGED, 0x36, 0x100), Some(Key::RightCommandUp));
        assert_eq!(key(FLAGS_CHANGED, 0x36, right | 0x08), Some(Key::RightCommandDown { alone: false }), "left too");
        assert_eq!(key(FLAGS_CHANGED, 0x36, right | 0x2_0000), Some(Key::RightCommandDown { alone: false }), "Shift");
        assert_eq!(key(FLAGS_CHANGED, 0x37, 0x10_0000 | 0x08), Some(Key::Other), "the left Command key");
        assert_eq!(key(KEY_DOWN, 0x35, right), Some(Key::Other), "Escape");
        assert_eq!(key(LEFT_MOUSE_DOWN, 0, right), Some(Key::Other), "a click");
        assert_eq!(key(11, 0x09, 0), None, "a key let go of");
    }
}
