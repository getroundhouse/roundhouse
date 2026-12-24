//! What the person does: typing, the keyboard leaving, ⌘S, quitting and choosing.

use std::sync::Arc;

use super::edit::Block;
use super::jobs::Way;
use super::{Choice, Step, Steps, UnsavedEdit};

impl UnsavedEdit {
    /// The lines' text, after something was typed, pasted, cut or undone. Nothing is saved for it until asked. What
    /// blocks the edit stops once there's nothing left to save, and a clash then puts in the file's newer text, as
    /// there's nothing to keep over it.
    pub fn typed(&mut self, text: impl Into<Arc<str>>) -> Steps {
        let text = text.into();
        // The lines say what a merge put in them too, which is no more than the edit holds already.
        if text != self.edited {
            self.not_applied = 0;
        }
        self.edited = text;
        let mut steps = Steps::default();
        if !self.is_changed()
            && let Some(block) = self.block.take()
            && let Block::Clash(theirs) = block
        {
            steps.push(Step::Merge(self.job(None, Way::Take, theirs)));
        }
        self.carry_on(steps)
    }

    /// Saves what's typed as the keyboard leaves the lines, unless something blocks it, since then nothing is saved
    /// until the person chooses.
    pub fn keyboard_left(&mut self) -> Steps {
        (self.save_requested, self.not_applied) = (true, 0);
        self.carry_on(Steps::default())
    }

    /// ⌘S: as the keyboard leaving, and after a failure, as trying again, since it's asked for. In a clash it saves
    /// nothing until the person chooses.
    pub fn save(&mut self) -> Steps {
        match self.block {
            Some(Block::Failed(_)) => self.choose(Choice::SaveMine),
            Some(Block::Clash(_)) | None => self.keyboard_left(),
        }
    }

    /// Start saving before Quit yields. An undo during a save can match the old text
    /// but still need saving once the pending write lands.
    pub fn finish(&mut self) -> Steps {
        if self.block.is_none() && (self.is_changed() || self.saving.is_some()) {
            self.save_requested = true;
            // Quit can skip an independent refresh, but a retry needs the new base.
            if !self.recovering {
                self.job.take_if(|job| job.way == Way::Merge);
            }
        }
        self.carry_on(Steps::default())
    }

    /// Goes on from what blocks the edit, as the person chose. A choice that doesn't fit, as one made on a bar that's
    /// gone, changes nothing.
    pub fn choose(&mut self, choice: Choice) -> Steps {
        let Some(block) = self.block.take() else { return Steps::default() };
        self.not_applied = 0;
        let mut steps = Steps::default();
        match (choice, block) {
            (Choice::SaveMine, Block::Failed(_)) => self.save_requested = true,
            (Choice::SaveMine, Block::Clash(theirs)) => {
                self.save_requested = true;
                steps.push(Step::Merge(self.job(None, Way::Over, theirs)));
            }
            (Choice::DropMine, Block::Clash(theirs)) => steps.push(Step::Merge(self.job(None, Way::Take, theirs))),
            (Choice::DropMine, Block::Failed(_)) => {
                let read = self.read.clone();
                steps.push(Step::Merge(self.job(None, Way::Take, read)));
            }
        }
        self.carry_on(steps)
    }
}
