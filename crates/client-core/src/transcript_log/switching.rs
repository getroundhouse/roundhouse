use protocol::capability::conversation::HistoryFormat;
use protocol::event::EventBody;
use protocol::fixtures::event;
use protocol::fixtures::events::{replied, user_prompt};
use protocol::model::{AgentKind, Seq};

use super::TranscriptLog;

fn switch() -> EventBody {
    EventBody::AgentChanged {
        from: AgentKind::Claude,
        to: AgentKind::Codex,
        from_name: "Claude Code".into(),
        to_name: "Codex".into(),
        history: HistoryFormat::Messages,
    }
}

#[test]
fn the_first_turn_keeps_its_agent_after_a_switch() {
    let mut log = TranscriptLog::default();
    let mut plan = event(Seq::new(1), replied("plan", 1, 0.0));
    plan.answered_by = Some(AgentKind::Claude);
    log.apply_event(plan);
    log.apply_event(event(Seq::new(2), switch()));
    log.apply_event(event(Seq::new(3), user_prompt("implement")));
    log.apply_event(event(Seq::new(4), replied("done", 1, 0.0)));
    assert_eq!(log.item_of(Seq::new(1)).unwrap().agent, Some(AgentKind::Claude));
    assert_eq!(log.item_of(Seq::new(4)).unwrap().agent, None);
}
