use protocol::client::chat_controls::{ChatControlState, ChatStatus};
use protocol::model::DeviceId;
use protocol::tail::Tail;

use super::needs::Needs;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    Waiting,
    Hearing,
    Working { line: Option<String> },
    Speaking,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shows {
    Composer,
    Here { stage: Stage, needs: Needs },
    Elsewhere { device: String, stage: Option<Stage> },
    MovedTo { device: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct HereNow {
    pub hearing: bool,
    /// Reading a reply, but not only a line said for the agent, which the bar shows instead, as every device does.
    pub reading: bool,
    pub needs: Needs,
}

/// Remembers whether the conversation was here, so once another device takes it over, the bar says where it went.
#[derive(Debug, Default)]
pub struct Bar {
    had_it: bool,
}

impl Bar {
    /// `this` is `None` on a client that isn't a device, such as the command line.
    pub fn saw(&mut self, speaker: Option<&DeviceId>, this: Option<&DeviceId>) {
        match speaker {
            Some(device) if Some(device) == this => self.had_it = true,
            Some(_) => {}
            None => self.had_it = false,
        }
    }

    /// Call [`Self::saw`] with the record first.
    pub fn shows(&self, chat: &ChatControlState, tail: &Tail, this: Option<&DeviceId>, here: &HereNow) -> Shows {
        let Some(device) = chat.interaction.device() else {
            return Shows::Composer;
        };
        let working = match chat.activity.status {
            ChatStatus::Preparing
            | ChatStatus::Starting
            | ChatStatus::Working
            | ChatStatus::WaitingApproval
            | ChatStatus::Stopping(false) => {
                Some(Stage::Working { line: tail.covering.as_deref().map(|covering| covering.line.text.clone()) })
            }
            ChatStatus::Idle | ChatStatus::Failed | ChatStatus::Stopped | ChatStatus::Stopping(true) => None,
        };
        if Some(&device.id) == this {
            // Until both are ready, the bar says what's missing, whatever the agent is doing.
            let stage = if !here.needs.ready() {
                Stage::Waiting
            } else if here.hearing {
                Stage::Hearing
            } else if here.reading {
                Stage::Speaking
            } else {
                working.unwrap_or(Stage::Waiting)
            };
            return Shows::Here { stage, needs: here.needs.clone() };
        }
        if self.had_it {
            return Shows::MovedTo { device: device.name.clone() };
        }
        let stage = if tail.speaking.is_some() { Some(Stage::Speaking) } else { working };
        Shows::Elsewhere { device: device.name.clone(), stage }
    }
}

impl Shows {
    /// `None` where each client says it its own way, such as how to talk, or what's being heard.
    pub fn says(&self) -> Option<String> {
        match self {
            Shows::Composer | Shows::Here { stage: Stage::Hearing | Stage::Working { line: None }, .. } => None,
            Shows::Here { stage: Stage::Waiting, needs } => needs.says(),
            Shows::Here { stage: Stage::Speaking, .. } | Shows::Elsewhere { stage: Some(Stage::Speaking), .. } => {
                Some("Speaking".into())
            }
            Shows::Here { stage: Stage::Working { line: Some(line) }, .. }
            | Shows::Elsewhere { stage: Some(Stage::Working { line: Some(line) }), .. } => Some(line.clone()),
            Shows::Elsewhere { device, .. } => Some(format!("The conversation is on {device}")),
            Shows::MovedTo { device } => Some(format!("The conversation moved to {device}")),
        }
    }

    pub fn on(&self) -> Option<String> {
        match self {
            Shows::Elsewhere { device, stage: Some(Stage::Speaking | Stage::Working { line: Some(_) }) } => {
                Some(format!("On {device}"))
            }
            Shows::Composer | Shows::Here { .. } | Shows::Elsewhere { .. } | Shows::MovedTo { .. } => None,
        }
    }
}
