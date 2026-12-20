use protocol::terminal::{KeyPress, TerminalSize};

use super::window::{Pointer, Replied, SelectBy};
use crate::client::terminals::ReadOrigin;
use crate::drawn::Rgb;

pub(super) enum Given {
    Key(KeyPress),
    Paste(String),
    Text(String),
    Wheel(isize),
    Fit(TerminalSize),
    BeforeClose(flume::Sender<()>),
    Colors(Rgb, Rgb),
    Press(Pointer, SelectBy),
    Drag(Pointer),
    Release,
    SelectAll,
    SelectedText(flume::Sender<String>),
    Fitted(Replied),
    Replied(ReadOrigin, Replied),
}

/// A run of drags, sizes or colours is held as its newest, since the window takes each in place of the one before.
/// Everything else is held in order, and what's given on either side of it stays on its side, since a key pressed
/// after a new size has to reach a program that has it. Turns of the wheel aren't merged either, since a full-screen
/// program reads each line of one as an arrow key.
#[derive(Default)]
pub(super) struct Queue(Vec<Given>);

impl Queue {
    pub(super) fn give(&mut self, given: Given) {
        let taken_in = match self.0.last_mut() {
            Some(last) => last.take_in(given),
            None => Err(given),
        };
        if let Err(given) = taken_in {
            self.0.push(given);
        }
    }

    pub(super) fn take(&mut self) -> Vec<Given> {
        std::mem::take(&mut self.0)
    }
}

impl Given {
    /// Takes in `newer` where the two do as one what they'd do one after the other, or gives it back.
    fn take_in(&mut self, newer: Given) -> Result<(), Given> {
        match (self, newer) {
            (Given::Drag(at), Given::Drag(newer)) => *at = newer,
            (Given::Fit(room), Given::Fit(newer)) => *room = newer,
            (Given::Colors(foreground, background), Given::Colors(newer_foreground, newer_background)) => {
                (*foreground, *background) = (newer_foreground, newer_background);
            }
            (
                _,
                newer @ (Given::Drag(_)
                | Given::Fit(_)
                | Given::BeforeClose(_)
                | Given::Colors(..)
                | Given::Wheel(_)
                | Given::Key(_)
                | Given::Paste(_)
                | Given::Text(_)
                | Given::Press(..)
                | Given::Release
                | Given::SelectAll
                | Given::SelectedText(_)
                | Given::Fitted(_)
                | Given::Replied(..)),
            ) => return Err(newer),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use proptest::collection::vec;
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};
    use protocol::terminal::{Key, Mods};

    use super::*;

    #[derive(Clone, Debug, PartialEq)]
    enum Gave {
        Key(char),
        Paste(String),
        Wheel(isize),
        Fit(u16),
        Colors(u8),
        Drag(u16),
        Release,
    }

    impl Gave {
        fn given(&self) -> Given {
            let gray = |level| Rgb { r: level, g: level, b: level };
            let mods = Mods::default();
            match self.clone() {
                Gave::Key(typed) => {
                    Given::Key(KeyPress { key: Key::Char(typed), mods, text: Some(typed.into()), consumed: mods })
                }
                Gave::Paste(text) => Given::Paste(text),
                Gave::Wheel(lines) => Given::Wheel(lines),
                Gave::Fit(cols) => Given::Fit(TerminalSize { cols, rows: 24 }),
                Gave::Colors(level) => Given::Colors(gray(level), gray(255 - level)),
                Gave::Drag(col) => Given::Drag(Pointer { col: f32::from(col), row: 0.0 }),
                Gave::Release => Given::Release,
            }
        }

        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "made from a u16 by `given`")]
        fn of(given: &Given) -> Gave {
            match given {
                Given::Key(press) => Gave::Key(press.text.as_deref().and_then(|text| text.chars().next()).unwrap()),
                Given::Paste(text) => Gave::Paste(text.clone()),
                Given::Wheel(lines) => Gave::Wheel(*lines),
                Given::Fit(size) => Gave::Fit(size.cols),
                Given::Colors(foreground, _) => Gave::Colors(foreground.r),
                Given::Drag(at) => Gave::Drag(at.col as u16),
                Given::Release => Gave::Release,
                Given::Text(_)
                | Given::Press(..)
                | Given::SelectAll
                | Given::SelectedText(_)
                | Given::BeforeClose(_)
                | Given::Fitted(_)
                | Given::Replied(..) => unreachable!("these tests give none"),
            }
        }

        fn newest_only(&self) -> bool {
            matches!(self, Gave::Fit(_) | Gave::Colors(_) | Gave::Drag(_))
        }
    }

    fn gave() -> impl Strategy<Value = Gave> {
        prop_oneof![
            any::<char>().prop_map(Gave::Key),
            "[a-z]{0,3}".prop_map(Gave::Paste),
            (-3_isize..=3).prop_map(Gave::Wheel),
            (1_u16..4).prop_map(Gave::Fit),
            (0_u8..4).prop_map(Gave::Colors),
            (0_u16..4).prop_map(Gave::Drag),
            Just(Gave::Release),
        ]
    }

    fn held(gave: &[Gave]) -> Vec<Gave> {
        let mut queue = Queue::default();
        for gave in gave {
            queue.give(gave.given());
        }
        queue.take().iter().map(Gave::of).collect()
    }

    /// `gave` in parts, each ending in one of what's always held, if it isn't the last part: that one, and the newest
    /// size, colours and drag given before it in its part.
    fn parts(gave: &[Gave]) -> Vec<(Option<Gave>, [Option<Gave>; 3])> {
        let part = |part: &[Gave]| {
            let newest = |kind: fn(&Gave) -> bool| part.iter().rev().find(|gave| kind(gave)).cloned();
            let always = part.last().filter(|gave| !gave.newest_only()).cloned();
            let newest = [
                newest(|gave| matches!(gave, Gave::Fit(_))),
                newest(|gave| matches!(gave, Gave::Colors(_))),
                newest(|gave| matches!(gave, Gave::Drag(_))),
            ];
            (always, newest)
        };
        gave.split_inclusive(|gave| !gave.newest_only()).map(part).collect()
    }

    proptest! {
        #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

        /// Every key, paste, turn of the wheel and release is held, in order, with the newest size, colours and
        /// drag given between two of them.
        #[test]
        fn a_run_of_what_only_its_newest_matters_for_is_held_as_one(gave in vec(gave(), 0..40)) {
            let held = held(&gave);

            prop_assert_eq!(parts(&held), parts(&gave));
            for pair in held.windows(2) {
                let same = std::mem::discriminant(&pair[0]) == std::mem::discriminant(&pair[1]);
                prop_assert!(!(same && pair[0].newest_only()), "{held:?}");
            }
        }
    }
}
