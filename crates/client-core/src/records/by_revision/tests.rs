use protocol::model::{Level, Rev};

use super::super::Taken;
use super::{ByRevision, Revised};

#[derive(Clone, Debug, PartialEq)]
struct Made {
    key: MadeKey,
    value: u8,
    rev: Rev,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct MadeKey {
    at: At,
    of: u8,
}

/// Which list has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum At {
    Hub,
    /// The workspace `w`'s.
    Workspace,
    None,
}

impl Revised for Made {
    type Key = MadeKey;

    fn key(&self) -> Option<MadeKey> {
        Some(self.key.clone())
    }

    fn rev(&self) -> Rev {
        self.rev
    }

    fn level(key: &MadeKey) -> Option<Level> {
        match key.at {
            At::Hub => Some(Level::Hub),
            At::Workspace => Some(w()),
            At::None => None,
        }
    }
}

const LISTED: MadeKey = MadeKey { at: At::Hub, of: 0 };
const APART: MadeKey = MadeKey { at: At::None, of: 1 };
const OF_W: MadeKey = MadeKey { at: At::Workspace, of: 2 };

fn w() -> Level {
    Level::Workspace { id: "w".into() }
}

fn made(key: MadeKey, value: u8, rev: u64) -> Made {
    Made { key, value, rev: Rev::new(rev) }
}

fn value(kept: &ByRevision<Made>, key: &MadeKey) -> Option<u8> {
    kept.held.get(key).map(|held| held.copy.value)
}

#[test]
fn one_no_list_has_outlasts_every_list_but_goes_when_removed() {
    let (mut kept, mut taken) = (ByRevision::<Made>::default(), Taken::default());
    kept.apply_list(&Level::Hub, Rev::new(5), [made(LISTED, 1, 4)], &mut taken);

    assert!(kept.apply(made(APART, 1, 3), &mut taken), "older than the list, which doesn't have it");
    assert!(!kept.apply(made(LISTED, 2, 3), &mut taken), "older than the list, which has it");
    kept.apply_list(&Level::Hub, Rev::new(7), [], &mut taken);
    assert_eq!((value(&kept, &APART), value(&kept, &LISTED)), (Some(1), None), "a list without either");
    assert!(kept.remove(&APART, Rev::new(6), &mut taken), "a removal older than the list, which doesn't have it");
    kept.apply_list(&Level::Hub, Rev::new(8), [], &mut taken);
    assert!(!kept.apply(made(APART, 2, 5), &mut taken), "an older copy after a list, which kept the removal");

    assert_eq!(value(&kept, &APART), None);
}

#[test]
fn a_level_s_list_says_what_any_copy_or_list_of_it_no_newer_says() {
    let (mut kept, mut taken) = (ByRevision::<Made>::default(), Taken::default());
    let also_of_w = MadeKey { at: At::Workspace, of: 3 };
    kept.apply_list(&Level::Hub, Rev::new(9), [made(LISTED, 1, 9)], &mut taken);
    assert!(kept.apply_list(&w(), Rev::new(5), [made(also_of_w.clone(), 1, 3)], &mut taken), "w's level listed");

    assert!(!kept.apply(made(OF_W, 1, 4), &mut taken), "w's, from before w's list, which lacks it");
    assert!(!kept.remove(&OF_W, Rev::new(5), &mut taken), "a removal w's list already says");
    assert!(kept.apply(made(OF_W, 2, 6), &mut taken), "w's, after its list, though the hub's list is newer");
    assert!(!kept.apply_list(&w(), Rev::new(4), [], &mut taken), "a list of w older than the one taken in");
    assert_eq!((value(&kept, &OF_W), value(&kept, &also_of_w)), (Some(2), Some(1)));
    assert!(kept.let_go(&w()));
    assert!(kept.apply(made(OF_W, 3, 4), &mut taken), "w's list was let go of with what's held of it");

    assert_eq!((value(&kept, &OF_W), value(&kept, &LISTED)), (Some(3), Some(1)));
}

/// It replaces them whatever their revisions, since a hub's database replaced from a copy starts its revisions again.
#[test]
fn the_first_list_of_a_level_on_a_connection_replaces_what_earlier_ones_left_of_it() {
    let (mut kept, mut taken) = (ByRevision::<Made>::default(), Taken::default());
    let (also_of_w, gone_from_w) = (MadeKey { at: At::Workspace, of: 3 }, MadeKey { at: At::Workspace, of: 4 });
    kept.apply_list(&Level::Hub, Rev::new(9), [made(LISTED, 1, 9)], &mut taken);
    kept.apply_list(&w(), Rev::new(9), [made(OF_W, 1, 9), made(also_of_w.clone(), 1, 8)], &mut taken);
    kept.remove(&gone_from_w, Rev::new(9), &mut taken);

    kept.connected_again(&mut taken);
    let on_this_one = MadeKey { at: At::Workspace, of: 5 };
    assert!(kept.apply(made(on_this_one.clone(), 2, 10), &mut taken), "newer than any list of w");
    assert!(kept.apply_list(&w(), Rev::new(3), [made(OF_W, 2, 2), made(gone_from_w.clone(), 2, 1)], &mut taken));
    assert!(!kept.apply_list(&w(), Rev::new(2), [], &mut taken), "older than the one taken in on this connection");

    let w_held = [&OF_W, &also_of_w, &gone_from_w, &on_this_one].map(|key| value(&kept, key));
    assert_eq!(w_held, [Some(2), None, Some(2), Some(2)]);
    assert_eq!(value(&kept, &LISTED), Some(1), "the hub's level, which hasn't been listed on this connection");
    assert!(kept.apply_list(&Level::Hub, Rev::new(3), [made(LISTED, 2, 3)], &mut taken));
    assert_eq!(value(&kept, &LISTED), Some(2));
}

#[test]
fn letting_go_of_a_level_drops_its_copies_and_removals_and_nothing_else() {
    let (mut kept, mut taken) = (ByRevision::<Made>::default(), Taken::default());
    let other = MadeKey { at: At::Workspace, of: 3 };
    kept.apply(made(OF_W, 1, 3), &mut taken);
    kept.apply(made(LISTED, 1, 3), &mut taken);
    kept.apply(made(APART, 1, 3), &mut taken);
    kept.remove(&other, Rev::new(6), &mut taken);

    assert!(kept.let_go(&w()));

    assert_eq!((value(&kept, &OF_W), value(&kept, &LISTED), value(&kept, &APART)), (None, Some(1), Some(1)));
    assert!(kept.apply(made(other, 3, 4), &mut taken), "its removal was let go of with it");
    assert!(!kept.let_go(&Level::Workspace { id: "v".into() }), "nothing held of that");
}
