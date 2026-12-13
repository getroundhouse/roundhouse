use look::on_boards::Undecided;
use protocol::event::{ModelReroute, TokenUsage};
use protocol::model::{ModelName, Seq};

use crate::rows::{Times, TurnCard, reroute_line};

#[derive(Clone, Copy)]
pub enum Turn {
    OneModel,
    BeforeFirstReply,
    AfterFirstReply,
    ChangedAfterPlan,
}

const FIRST: ModelName = ModelName::named("gpt-6-luna");
const SECOND: ModelName = ModelName::named("gpt-6.2-sol");

fn route(after_models: u64, after_ms: u64) -> ModelReroute {
    ModelReroute { from: FIRST, to: SECOND, after_models, after_ms: Some(after_ms) }
}

pub fn rerouted() -> Undecided {
    Undecided::new(|window, cx| reroute_line(Seq::new(2), Some("Codex"), &route(1, 18_000), window, cx))
}

pub fn models_in_turn(turn: Turn) -> Undecided {
    Undecided::new(move |window, cx| {
        let (models, reroutes) = match turn {
            Turn::OneModel => (vec![FIRST], vec![]),
            Turn::BeforeFirstReply => (vec![SECOND], vec![route(0, 2_000)]),
            Turn::AfterFirstReply => (vec![FIRST, SECOND], vec![route(1, 18_000)]),
            Turn::ChangedAfterPlan => (vec![FIRST, SECOND], vec![]),
        };
        let times = Times {
            day: Some("Nov 1, 2026".into()),
            rows: vec![("Started", "2:13 PM".into()), ("Ended", "2:15 PM".into()), ("Duration", "1m, 48s".into())],
        };
        let tokens = TokenUsage {
            input_tokens: 3240,
            output_tokens: 1840,
            cache_read_tokens: 412_000,
            cache_write_tokens: 9600,
        };
        let turn = TurnCard { agent: Some("Codex".into()), models, reroutes, tokens: Some(tokens), cache: None };
        turn.card(Some(times), window, cx)
    })
}
