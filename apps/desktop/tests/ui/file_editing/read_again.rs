//! A file changed in the worktree while it's typed in: read again as the summary of the workspace's changes gives it
//! another version, with what's typed kept, ⌘Z after it, and the bar that offers a way out of a clash.

#![cfg(test)]

use gpui_kit::TestAppContext;
use spec_link::spec;

use super::editing::{Editing, PATH, editing, numbered, says};
use crate::all_files::shown_text;

/// The agent changed line 3, above the caret, and the line typed in stays where it was, with the caret after what
/// was typed. It comes in as the agent writes it, with nothing saved.
#[gpui_kit::test]
#[spec("files/merging.md", "only-the-lines-typed-are-saved-as-a-change-to-the-file-as-it-was-last-read")]
fn an_agent_s_change_to_other_lines_is_read_in_under_what_s_typed(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(20));
    e.type_at_the_end_of(15, "A");
    let theirs = numbered(20).replace("line 3\n", "line three\nand a line more\n");

    e.agent_writes(&theirs);

    let both = theirs.replace("line 15\n", "line 15A\n");
    e.ui.wait("the agent's change, with what's typed", |ui| shown_text(ui).as_deref() == Some(both.as_str()));
    assert_eq!(e.saves_made(), 0);
    e.ui.input("B");
    assert_eq!(e.shown(), theirs.replace("line 15\n", "line 15AB\n"), "the caret stayed after what was typed");
    e.ui.press("secondary-s");
    e.wait_for_the_save("the save", &theirs.replace("line 15\n", "line 15AB\n"));
    assert!(!e.patch().contains("three"), "only the line typed in is saved");
}

/// The agent changed the line after the one typed in since the file was read, so the hub refuses the save, which
/// merges the two and goes again, with nothing to choose.
#[gpui_kit::test]
#[spec("files/merging.md", "only-the-lines-typed-are-saved-as-a-change-to-the-file-as-it-was-last-read")]
fn an_agent_s_change_to_the_next_line_merges_with_what_s_typed(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(10));
    e.type_at_the_end_of(5, " mine");
    let theirs = numbered(10).replace("line 6\n", "six\n");
    e.texts.write(PATH, &theirs);

    e.ui.press("secondary-s");

    let both = theirs.replace("line 5\n", "line 5 mine\n");
    e.wait_for_the_save("both saved", &both);
    assert!(!e.ui.has("file-blocked"));
    assert_eq!(e.shown(), both);
}

/// What was typed before the agent's change undoes, and the agent's change stays.
#[gpui_kit::test]
#[spec(
    "files/merging.md",
    "z-takes-back-what-was-typed-after-an-agent-s-change-too-as-far-back-as-the-first-thing-typed-that-the-change-touched"
)]
fn cmd_z_after_an_agent_s_change_takes_back_only_what_was_typed(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(20));
    e.type_at_the_end_of(15, "A");
    let theirs = numbered(20).replace("line 3\n", "line three\n");
    e.agent_writes(&theirs);
    let both = theirs.replace("line 15\n", "line 15A\n");
    e.ui.wait("the agent's change, with what's typed", |ui| shown_text(ui).as_deref() == Some(both.as_str()));

    e.ui.press("secondary-z");

    assert_eq!(e.shown(), theirs);
    e.ui.press("secondary-z");
    assert_eq!(e.shown(), theirs, "nothing older to take back");
    e.ui.press("secondary-s");
    assert_eq!(e.saves_made(), 0, "what's shown is the file");
}

/// The agent changed the line typed in, and another, and the bar shows as it writes them.
pub(super) fn a_clash(cx: &mut TestAppContext) -> (Editing<'_>, String, String) {
    let mut e = editing(cx, &numbered(10));
    e.type_at_the_end_of(5, " mine");
    let mine = numbered(10).replace("line 5\n", "line 5 mine\n");
    let theirs = numbered(10).replace("line 5\n", "five\n").replace("line 9\n", "nine\n");
    e.agent_writes(&theirs);
    e.ui.wait("the bar", |ui| ui.has("file-blocked"));
    (e, mine, theirs)
}

#[gpui_kit::test]
#[spec(
    "files/merging.md",
    "where-what-s-typed-and-an-agent-s-change-touch-the-same-lines-what-s-typed-stays-and-nothing-is-saved-until-the-person-chooses"
)]
fn a_clash_keeps_what_s_typed_and_saves_nothing_until_the_worktree_s_is_chosen(cx: &mut TestAppContext) {
    let (mut e, mine, theirs) = a_clash(cx);
    assert_eq!(e.shown(), mine);
    assert_eq!(says(&mut e.ui), Some("Not saved"));
    e.ui.press("secondary-s");
    e.ui.send_to_back();
    e.ui.bring_to_front();
    assert_eq!(e.saves_made(), 0, "nothing until a choice");

    e.ui.click("use-the-worktree-s");

    e.ui.wait("the worktree's", |ui| shown_text(ui).as_deref() == Some(theirs.as_str()));
    assert!(!e.ui.has("file-blocked"));
    assert_eq!(says(&mut e.ui), None);
    assert_eq!((e.saves_made(), e.saved()), (0, theirs));
}

/// What was typed wins on the line both changed, and the agent's other line stays, in the file and on screen.
#[gpui_kit::test]
#[spec(
    "files/merging.md",
    "where-what-s-typed-and-an-agent-s-change-touch-the-same-lines-what-s-typed-stays-and-nothing-is-saved-until-the-person-chooses"
)]
fn save_mine_over_it_keeps_what_s_typed_and_the_agent_s_other_lines(cx: &mut TestAppContext) {
    let (mut e, mine, _) = a_clash(cx);

    e.ui.click("save-mine-over-it");

    let both = mine.replace("line 9\n", "nine\n");
    e.wait_for_the_save("mine saved over theirs", &both);
    assert!(!e.ui.has("file-blocked"));
    assert_eq!(e.shown(), both);
}
