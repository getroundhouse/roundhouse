//! The same change of model on a phone and at a desk.
use protocol::event::{EventBody, ModelReroute};
use protocol::fixtures::events::{first_turn, read, read_back, replied, text, user_prompt};
use protocol::model::{AgentKind, ModelName, Session};

const LUNA: ModelName = ModelName::named("gpt-6-luna");
const SOL: ModelName = ModelName::named("gpt-6.2-sol");

pub const END: &str = "turn-end/event/7/0";

#[derive(Clone, Copy)]
pub enum Change {
    BeforeFirstReply,
    AfterFirstReply,
    AfterPlan,
}

impl Change {
    pub fn on_codex(self, session: &mut Session) {
        session.agent = AgentKind::Codex;
        session.model = match self {
            Change::BeforeFirstReply | Change::AfterFirstReply => LUNA,
            Change::AfterPlan => SOL,
        };
    }
}

pub fn finished(change: Change) -> Vec<EventBody> {
    let ask = user_prompt("Where does the sidebar get pull request status?");
    let answer = "The sidebar reads it from the workspace feed.\n\n\
                  The hub checks GitHub and sends the latest status to each client. The sidebar reads `workspace.pull_request` when it draws the row.";
    let mut end = replied(answer, 108, 0.0);
    let EventBody::TurnEnded { models, reroutes, cost_usd, .. } = &mut end else { unreachable!() };
    *cost_usd = None;
    let mut events = first_turn(ask, []);
    let inspect = [
        read("msg-1", "toolu-1", "src/sidebar.rs"),
        read_back("toolu-1", 1, "let status = workspace.pull_request.as_ref();"),
    ];
    *models = match change {
        Change::BeforeFirstReply => vec![SOL],
        Change::AfterFirstReply | Change::AfterPlan => vec![LUNA, SOL],
    };
    let route = |after_models, ms| ModelReroute { from: LUNA, to: SOL, after_models, after_ms: Some(ms) };
    match change {
        Change::BeforeFirstReply => reroutes.push(route(0, 2_000)),
        Change::AfterFirstReply => reroutes.push(route(1, 18_000)),
        Change::AfterPlan => events.push(text("plan", "I'll trace the sidebar's source of pull request status.")),
    }
    let report = reroutes.iter().cloned().map(EventBody::ModelRerouted);
    if matches!(change, Change::AfterFirstReply) {
        events.extend(inspect);
        events.extend(report);
    } else {
        events.extend(report);
        events.extend(inspect);
    }
    events.extend([text("msg-2", answer), end]);
    events
}
