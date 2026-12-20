//! What the file's bar says of what's typed, and the bar over the lines while nothing typed can be saved.

use client_core::unsaved_edit::{Blocked, Choice, State};
use gpui_kit::{AnyElement, Context, IntoElement as _, ParentElement as _};

use super::FileView;

impl FileView {
    /// What the file's bar says of what's typed.
    pub(super) fn says_of_typing(&self) -> Option<&'static str> {
        match self.typed()? {
            State::Saved => None,
            State::Saving => Some("Saving…"),
            State::NotSaved | State::Blocked(_) => Some("Not saved"),
        }
    }

    /// Says why nothing typed is saved, and offers the two ways on: a clash with the file's newer text, or a save
    /// that failed.
    pub(super) fn blocked_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let State::Blocked(blocked) = self.typed()? else { return None };
        let answer = |id: &'static str, words: &'static str, choice: Choice, cx: &mut Context<Self>| {
            look::button(id, look::ButtonKind::Borderless, look::ControlSize::Small, words)
                .on_click(cx.listener(move |t, _, _, cx| t.choose(choice, cx)))
        };
        let discard = if self.outside() { "Use the version on disk" } else { "Use the worktree's version" };
        let answers = match blocked {
            Blocked::Clash => [
                ("use-the-worktree-s", discard, Choice::DropMine),
                ("save-mine-over-it", "Save mine over it", Choice::SaveMine),
            ],
            Blocked::Failed(_) => {
                [("try-again", "Try again", Choice::SaveMine), ("discard", "Discard", Choice::DropMine)]
            }
        };
        let bar = look::banner(look::BannerKind::Warning).id("file-blocked").child(says(blocked));
        let bar = answers.into_iter().fold(bar, |bar, (id, words, choice)| bar.answer(answer(id, words, choice, cx)));
        Some(bar.into_any_element())
    }

    /// What the bar over the lines says, while nothing typed can be saved.
    #[cfg(any(test, feature = "testing"))]
    pub fn blocked_says(&self) -> Option<String> {
        let State::Blocked(blocked) = self.typed()? else { return None };
        Some(says(blocked))
    }
}

fn says(blocked: Blocked<'_>) -> String {
    match blocked {
        Blocked::Clash => "This file changed where you typed".to_string(),
        Blocked::Failed(why) => why.to_string(),
    }
}
