//! The hub keeps what's chosen and typed as a draft of the decision, so it's there when the app opens again and in any
//! other client.

use gpui_kit::{App, Context, Window};
use protocol::model::{AnswerSoFar, DecisionDraft};

use super::QuestionPanel;
use crate::questions::choice::Choice;
use crate::transcript::TranscriptEvent;

impl QuestionPanel {
    /// Whether anything is typed in an answer, which would be lost with what's asked.
    pub fn has_typed(&self, cx: &App) -> bool {
        self.asked.iter().any(|asked| !asked.typed(cx).trim().is_empty())
    }

    /// `None` with nothing, or once it's answered. A tool's use keeps the answer chosen by name, so each client reads
    /// it alike.
    pub fn so_far(&self, cx: &App) -> Option<DecisionDraft> {
        if self.answered {
            return None;
        }
        let answers: Vec<AnswerSoFar> = self
            .asked
            .iter()
            .enumerate()
            .map(|(index, asked)| {
                if self.asks.secret(index) {
                    return AnswerSoFar::default();
                }
                let (picked, other) = asked.choice.kept();
                let picked = picked.iter().map(|&option| u32::try_from(option).unwrap_or(u32::MAX)).collect();
                AnswerSoFar { picked, typed: asked.typed(cx), other }
            })
            .collect();
        let draft = DecisionDraft { approval_id: self.approval_id.clone(), so_far: self.asks.drafted(answers) };
        draft.says_anything().then_some(draft)
    }

    /// The hub has it already, so it isn't kept again, and the focus stays where it is. A choice that changes ignores
    /// keys for the half second the panel does when it's just come, so an Enter meant for what was chosen here can't
    /// send what was chosen elsewhere.
    pub fn take_so_far(&mut self, kept: Option<&DecisionDraft>, window: &mut Window, cx: &mut Context<Self>) {
        if self.answered {
            return;
        }
        let kept = kept.map_or_default(|kept| self.asks.answers_drafted(&kept.so_far));
        for q in 0..self.asked.len() {
            if self.asks.secret(q) {
                continue;
            }
            let so_far = kept.get(q).cloned().unwrap_or_default();
            let Some(asked) = self.asked.get_mut(q) else { continue };
            let picked = so_far.picked.iter().filter_map(|&option| usize::try_from(option).ok());
            let choice = Choice::from_kept(picked, so_far.other, asked.question.options.len());
            if choice != asked.choice {
                self.quiet_until = cx.background_executor().now() + super::SETTLE;
            }
            asked.choice = choice;
            if so_far.typed.is_empty() && asked.other.is_none() {
                continue;
            }
            if let Some(super::typing::Other::Text(editor)) = self.other(q, window, cx) {
                editor.restore_at_end(so_far.typed, window, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn answering(&self, at_once: bool, cx: &mut Context<Self>) {
        let _ = self.transcript.update(cx, |_, cx| cx.emit(TranscriptEvent::Answering { at_once }));
    }
}
