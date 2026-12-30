use protocol::client::chat_controls::ChatControlState;
use protocol::model::Rev;

/// Send takes its settings from the controls. The update can arrive before or after the command reply.
#[derive(Default)]
pub struct Edits {
    pub selecting: bool,
    /// The last press while the mode command is in flight.
    pub plan_asked: Option<bool>,
    through: Rev,
}

impl Edits {
    pub fn waiting(&self, chat: &ChatControlState) -> bool {
        self.plan_asked.is_some() || self.selecting_model(chat)
    }

    pub fn selecting_model(&self, chat: &ChatControlState) -> bool {
        self.selecting || chat.rev < self.through
    }

    pub fn picked(&mut self, result: Result<Rev, String>) -> Result<(), String> {
        self.selecting = false;
        self.record(result)
    }

    pub fn planned(&mut self, result: Result<Rev, String>) -> Result<Option<bool>, String> {
        let wanted = self.plan_asked.take();
        self.record(result)?;
        Ok(wanted)
    }

    fn record(&mut self, result: Result<Rev, String>) -> Result<(), String> {
        self.through = self.through.max(result?);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use protocol::fixtures::{open_chat, plan_mode};
    use protocol::model::ModelName;

    use super::*;

    #[test]
    fn send_waits_for_the_reply_and_control_state_in_either_order() {
        for reply_first in [true, false] {
            for planning in [true, false] {
                let mut chat = open_chat("chat");
                let mut edits = Edits::default();
                if planning {
                    edits.plan_asked = Some(true);
                } else {
                    edits.selecting = true;
                }
                let rev = Rev::new(chat.rev.get() + 1);
                let reply = |edits: &mut Edits| {
                    if planning {
                        assert_eq!(edits.planned(Ok(rev)), Ok(Some(true)));
                    } else {
                        edits.picked(Ok(rev)).unwrap();
                    }
                };
                assert!(edits.waiting(&chat));
                if reply_first {
                    reply(&mut edits);
                    assert!(edits.waiting(&chat));
                }
                chat.rev = rev;
                if planning {
                    chat.agent.mode = plan_mode();
                } else {
                    chat.composer.selection.model = ModelName::named("sonnet");
                }
                if !reply_first {
                    assert!(edits.waiting(&chat));
                    reply(&mut edits);
                }
                assert!(!edits.waiting(&chat));
            }
        }
    }

    #[test]
    fn a_later_edit_can_supersede_a_pick_even_when_its_reply_arrives_first() {
        let mut chat = open_chat("chat");
        let mut edits = Edits { selecting: true, plan_asked: Some(true), ..Edits::default() };
        edits.planned(Ok(Rev::new(5))).unwrap();
        edits.picked(Ok(Rev::new(3))).unwrap();
        chat.rev = Rev::new(4);
        assert!(edits.waiting(&chat));
        chat.rev = Rev::new(6);
        assert!(!edits.waiting(&chat));

        edits.selecting = true;
        edits.plan_asked = Some(false);
        edits.picked(Ok(chat.rev)).unwrap();
        assert!(edits.waiting(&chat));
        assert!(edits.planned(Err("refused".into())).is_err());
        assert!(!edits.waiting(&chat));
    }
}
