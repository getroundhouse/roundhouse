//! What a step on another computer can say before it has ended: the computer's name, and whether the person is being
//! asked about it.

use ::transcript::calls::RemoteCommand;
use client_core::session_log::SessionLog;
use gpui_kit::SharedString;
use protocol::event::ContentBlock;

use super::Reply;
use crate::rows::computer::{Review, computer_named};
use crate::transcript::Model;

#[derive(Debug, PartialEq, Eq)]
pub(in crate::rows) struct OnComputer {
    /// `None` until a request in what's loaded names it.
    pub(in crate::rows) name: Option<SharedString>,
    pub(in crate::rows) review: Option<Review>,
}

impl OnComputer {
    pub(super) fn read(log: &SessionLog, m: &Model, block: &ContentBlock, reply: &Reply) -> Option<Self> {
        let ContentBlock::Call { id, call } = block else { return None };
        let computer = RemoteCommand::of(call, reply.result())?.awaited_on()?;
        let name = log.items().iter().rev().find_map(|item| computer_named(&item.body, computer));
        Some(Self { name: name.map(|name| name.to_owned().into()), review: m.computers.review(id) })
    }
}

#[cfg(test)]
mod tests {
    use client_core::session_log::SessionLog;
    use protocol::capability::approvals::Asks;
    use protocol::capability::calls::Call;
    use protocol::computer::{Answer, Asked, ComputerRequest};
    use protocol::event::{EventBody, SessionEvent};
    use protocol::fixtures::{cancelled, decided, typed_call};
    use protocol::model::{ClientDevice, Seq};
    use serde_json::{Value, json};

    use super::OnComputer;
    use crate::fixtures::{asking, event, log};
    use crate::rows::around::{Around, Closes};
    use crate::rows::computer::Review;
    use crate::transcript::Model;

    fn on(device: &str) -> ClientDevice {
        ClientDevice { id: device.into(), name: format!("{device}’s Mac") }
    }

    fn asks(id: &str, asked: Asked) -> EventBody {
        asking(id, Asks::Computer { request: ComputerRequest { asked, hub: "Studio".into(), prompt_from: None } })
    }

    fn asks_to_run(id: &str, device: &str) -> EventBody {
        asks_to_run_in(id, device, "/Users/ada")
    }

    fn asks_to_run_in(id: &str, device: &str, cwd: &str) -> EventBody {
        asks(id, Asked::Run { on: on(device), command: "make".into(), cwd: cwd.into() })
    }

    fn step(id: &str, device: &str) -> EventBody {
        runs(id, json!({ "computer": device, "command": "make\n", "reason": "To build it" }))
    }

    fn runs(id: &str, input: Value) -> EventBody {
        calls(id, Call::Mcp { server: "roundhouse".into(), tool: "run_on_computer".into(), input })
    }

    fn calls(id: &str, call: Call) -> EventBody {
        EventBody::Assistant {
            message_id: None,
            subagent: None,
            model: None,
            blocks: vec![typed_call(id, call)],
            first_index: None,
        }
    }

    /// Two steps on two computers, and what the person was asked about each.
    fn two_steps(more: impl IntoIterator<Item = SessionEvent>) -> (SessionLog, Model) {
        let events = [
            event(Seq::new(1), step("a", "ada")),
            event(Seq::new(2), step("b", "bo")),
            event(Seq::new(3), asks_to_run("ask-a", "ada")),
            event(Seq::new(4), asks_to_run("ask-b", "bo")),
        ];
        drawn(events.into_iter().chain(more))
    }

    fn drawn(events: impl IntoIterator<Item = SessionEvent>) -> (SessionLog, Model) {
        let log = log(events);
        let mut m = Model::default();
        m.computers.read(&log, &m.approvals);
        (log, m)
    }

    /// What the first two steps of a chat say about being asked, given each of its events.
    fn reviews(events: impl IntoIterator<Item = EventBody>) -> [Option<Review>; 2] {
        let (log, m) = drawn((1..).zip(events).map(|(seq, body)| event(Seq::new(seq), body)));
        [1, 2].map(|seq| Around::at(&log, &m, Seq::new(seq)).blocks.pop().unwrap().on_computer.unwrap().review)
    }

    #[test]
    fn the_oldest_request_has_the_card_and_the_next_waits_for_it() {
        let (log, m) = two_steps([]);
        let card = |seq| Around::at(&log, &m, Seq::new(seq)).approval_open();
        let step = |seq| Around::at(&log, &m, Seq::new(seq)).blocks.pop().unwrap().on_computer;
        let named = |name: &str, review| Some(OnComputer { name: Some(name.to_owned().into()), review: Some(review) });

        assert_eq!([card(3), card(4)], [true, false]);
        assert_eq!(step(1), named("ada’s Mac", Review::Now));
        assert_eq!(step(2), named("bo’s Mac", Review::Next));
    }

    #[test]
    fn answering_a_request_brings_up_the_next() {
        let (log, m) = two_steps([event(Seq::new(5), decided("ask-a", Answer::RunOnce.decision()))]);
        let around = |seq| Around::at(&log, &m, Seq::new(seq));

        assert_eq!([around(3).approval_open(), around(4).approval_open()], [false, true]);
        let runs = around(1).blocks.pop().unwrap().on_computer.unwrap();
        assert_eq!(runs, OnComputer { name: Some("ada’s Mac".into()), review: None }, "named while it runs");
        assert!(matches!(around(5).closes, Closes::SaidElsewhere), "its step says what came of it");
    }

    #[test]
    fn a_request_whose_computer_went_leaves_its_step_to_say_so() {
        let (log, m) = two_steps([event(Seq::new(5), cancelled("ask-a")), event(Seq::new(6), cancelled("ask-b"))]);

        assert!(!Around::at(&log, &m, Seq::new(4)).approval_open());
        assert!(matches!(Around::at(&log, &m, Seq::new(6)).closes, Closes::SaidElsewhere));
    }

    #[test]
    fn one_command_asked_about_in_two_folders_has_the_card_only_for_a_step_known_to_be_its_own() {
        let asked = [asks_to_run_in("ask-a", "ada", "/tides"), asks_to_run_in("ask-b", "ada", "/notes")];
        let to_run = |id, folder| runs(id, json!({ "computer": "ada", "command": "make", "folder": folder }));

        let told = [to_run("a", "/tides"), to_run("b", "/notes")];
        assert_eq!(reviews(told.into_iter().chain(asked.clone())), [Some(Review::Now), Some(Review::Next)]);
        let untold = [step("a", "ada"), step("b", "ada")];
        assert_eq!(reviews(untold.into_iter().chain(asked)), [Some(Review::Unclear); 2]);
    }

    #[test]
    fn a_step_that_was_allowed_isnt_taken_for_one_still_being_asked_about() {
        let asked = |id, folder| asks_to_run_in(id, "ada", folder);
        let to_run = |id, folder| runs(id, json!({ "computer": "ada", "command": "make", "folder": folder }));
        let allowed = decided("ask-a", Answer::RunOnce.decision());

        let events = [to_run("a", "/tides"), to_run("b", "/notes"), asked("ask-a", "/tides"), asked("ask-b", "/notes")];

        assert_eq!(reviews(events.into_iter().chain([allowed])), [Some(Review::Unclear), Some(Review::Now)]);
    }
}
