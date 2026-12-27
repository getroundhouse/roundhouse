use super::{ApprovalRequest, approval_request};
use crate::capability::approvals::Asks;
use crate::computer::{Asked, ComputerRequest};
use crate::event::{About, CommandEnd, EventBody, Printed};
use crate::model::{ClientDevice, CommandId};

/// A command an agent runs on a connected computer, for each event the hub records about it.
pub struct OnComputer {
    pub id: CommandId,
    pub on: ClientDevice,
    pub command: String,
    pub folder: String,
}

/// `computer` is its name, and its ID.
pub fn on_computer(id: &str, computer: &str, command: &str) -> OnComputer {
    let on = ClientDevice { id: computer.into(), name: computer.into() };
    OnComputer { id: id.into(), on, command: command.into(), folder: "/Users/ada".into() }
}

impl OnComputer {
    pub fn asked(&self) -> EventBody {
        EventBody::CommandAsked { id: self.id.clone(), on: self.on.clone(), command: self.command.clone() }
    }

    pub fn needs_approval(&self, approval: &str) -> EventBody {
        let asked = Asked::Run { on: self.on.clone(), command: self.command.clone(), cwd: self.folder.clone() };
        let request = ComputerRequest { asked, hub: "Studio".into(), prompt_from: None };
        let asks = approval_request(approval, Asks::Computer { request });
        ApprovalRequest { about: About::Command(self.id.clone()), ..asks }.because("To check it").into()
    }

    pub fn started(&self) -> EventBody {
        EventBody::CommandStarted { id: self.id.clone(), folder: self.folder.clone() }
    }

    pub fn ended(&self, end: CommandEnd) -> EventBody {
        EventBody::CommandEnded { id: self.id.clone(), end, printed: Printed::default() }
    }

    pub fn exited(&self, status: i32, stdout: &str, stderr: &str) -> EventBody {
        let printed = Printed { stdout: stdout.into(), stderr: stderr.into(), truncated: false };
        EventBody::CommandEnded { id: self.id.clone(), end: CommandEnd::Exited { status }, printed }
    }
}
