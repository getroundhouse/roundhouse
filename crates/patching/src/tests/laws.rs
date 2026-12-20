use proptest::collection::vec;
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};
use protocol::model::TextHash;

use crate::hunk::{Side, lines};
use crate::{Applied, NotApplied, Patch};

/// Few kinds of line, so texts repeat lines, with CRLF among them, and sometimes no last line ending.
fn text() -> impl Strategy<Value = String> {
    let line = prop::sample::select(vec!["a\n", "b\n", "c\n", "a\r\n"]);
    let unended = prop::option::of(prop::sample::select(vec!["a", "b"]));
    (vec(line, 0..14), unended).prop_map(|(lines, last)| format!("{}{}", lines.concat(), last.unwrap_or_default()))
}

proptest! {
    #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

    #[test]
    fn a_patch_reads_back_as_written_and_makes_its_text(before in text(), after in text()) {
        prop_assume!(before != after);
        let patch = Patch::between(&before, &after).unwrap();
        let made_from = TextHash::of(&before);

        prop_assert_eq!(Patch::read(&patch.to_string()), Ok(patch.clone()));
        prop_assert_eq!(patch.apply(&before, &made_from), Ok(Applied::AsMade(after.clone())));
        prop_assert_eq!(patch.apply(&after, &made_from), Ok(Applied::AsMade(after.clone())), "sent again");
    }

    /// Found by its lines alone, as over another change, it applies where it was made, or not at all.
    #[test]
    fn a_patch_found_by_its_lines_never_lands_anywhere_else(before in text(), after in text()) {
        prop_assume!(before != after);
        let patch = Patch::between(&before, &after).unwrap();
        let neither = TextHash::of(&format!("{before}\0"));
        let above = format!("z\n{before}");

        for (text, made) in [(&before, after.clone()), (&after, after.clone()), (&above, format!("z\n{after}"))] {
            let applied = patch.apply(text, &neither);
            let landed = applied == Ok(Applied::OverChanges(made)) || applied == Err(NotApplied::Conflict);
            prop_assert!(landed, "{:?} on {:?}: {:?}", patch.to_string(), text, applied);
        }
    }

    /// An agent's change to a line no hunk holds, its context included, leaves each hunk where it was made, so the
    /// patch applies there, or isn't applied where the change made a hunk's lines fit a second place too. Where the
    /// agent changed a hunk's own lines, they can fit another place nearby, which no patch of lines alone can tell.
    #[test]
    fn an_agent_s_change_beside_the_hunks_leaves_them_where_they_were_made(
        before in vec(prop::sample::select(vec!["a\n", "b\n", "c\n", "d\n", "e\n", "f\n"]), 8..40),
        edits in vec((any::<prop::sample::Index>(), prop::option::of("[x-z]\n")), 1..3),
        theirs in (any::<prop::sample::Index>(), "[x-z]\n"),
    ) {
        let mut after: Vec<&str> = before.clone();
        for (at, line) in &edits {
            let at = at.index(after.len() + 1);
            match line {
                Some(line) if at < after.len() => after[at] = line,
                Some(line) => after.push(line),
                None if at < after.len() => _ = after.remove(at),
                None => {}
            }
        }
        let patch = Patch::between(&before.concat(), &after.concat());
        prop_assume!(patch.is_some());
        let patch = patch.unwrap();
        let beside: Vec<usize> =
            (0..before.len()).filter(|at| patch.hunks.iter().all(|hunk| !(hunk.old_at..hunk.old_end()).contains(at))).collect();
        prop_assume!(!beside.is_empty());
        let at = beside[theirs.0.index(beside.len())];
        let mut changed = before.clone();
        changed[at] = &theirs.1;

        let both = patch.at_its_lines(&changed, Side::Old).expect("each hunk's lines, untouched");
        let applied = patch.apply(&changed.concat(), &TextHash::of(&before.concat()));

        let landed = applied == Ok(Applied::OverChanges(both)) || applied == Err(NotApplied::Conflict);
        prop_assert!(landed, "{:?} on {:?}: {:?}", patch.to_string(), changed.concat(), applied);
    }

    /// Wherever an agent changed a line, its own lines among them, a patch applied over it changes one line of the
    /// agent's text, not the agent's line, to the person's, or isn't applied. Where that isn't the line the person
    /// changed, it's where the agent's change made the hunk's lines fit.
    #[test]
    fn a_patch_over_an_agent_s_change_keeps_both_lines_or_isnt_applied(
        before in vec(prop::sample::select(vec!["a\n", "b\n", "c\n"]), 1..16),
        mine in (any::<prop::sample::Index>(), "[x-z]\n"),
        theirs in (any::<prop::sample::Index>(), "[x-z]\n"),
    ) {
        let (mine_at, theirs_at) = (mine.0.index(before.len()), theirs.0.index(before.len()));
        let (mut after, mut changed) = (before.clone(), before.clone());
        after[mine_at] = &mine.1;
        changed[theirs_at] = &theirs.1;
        let patch = Patch::between(&before.concat(), &after.concat()).unwrap();

        let applied = patch.apply(&changed.concat(), &TextHash::of(&before.concat()));

        let shown = format!("{:?} on {:?}: {:?}", patch.to_string(), changed.concat(), applied);
        match &applied {
            Err(NotApplied::Conflict) => {}
            Ok(Applied::AsMade(text)) => prop_assert!(*text == changed.concat() && changed == after, "{}", shown),
            Ok(Applied::OverChanges(text)) => {
                let text = lines(text);
                prop_assert_eq!(text.len(), changed.len(), "{}", shown);
                let differ: Vec<usize> = (0..text.len()).filter(|&at| text[at] != changed[at]).collect();
                prop_assert!(differ.len() == 1 && text[differ[0]] == mine.1 && differ[0] != theirs_at, "{}", shown);
                let moved = differ[0].wrapping_sub(mine_at);
                let hunk = patch.hunks.iter().find(|hunk| (hunk.old_at..hunk.old_end()).contains(&mine_at)).unwrap();
                let found = hunk.old_at.wrapping_add(moved)..hunk.old_end().wrapping_add(moved);
                prop_assert!(moved == 0 || found.contains(&theirs_at), "{}", shown);
            }
            Err(NotApplied::Unfit) => prop_assert!(false, "{}", shown),
        }
    }
}
