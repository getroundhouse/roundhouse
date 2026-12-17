use protocol::capability::conversation::HistoryFormat;
use protocol::event::EventBody;
use protocol::fixtures::event;
use protocol::fixtures::events::{replied, user_prompt};
use protocol::model::{AgentKind, Place, Seq};

use super::SessionLog;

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
fn the_notice_goes_away_on_send_and_the_first_turn_keeps_its_agent() {
    let mut log = SessionLog::default();
    let mut plan = event(Seq::new(1), replied("plan", 1, 0.0));
    plan.answered_by = Some(AgentKind::Claude);
    log.apply_event(plan);
    log.apply_event(event(Seq::new(2), switch()));
    assert!(log.pending_switch(Seq::new(2)));
    log.take_changes();
    log.apply_event(event(Seq::new(3), user_prompt("implement")));
    assert!(log.take_changes().rows.unwrap().contains(&1));
    assert!(!log.pending_switch(Seq::new(2)));
    log.apply_event(event(Seq::new(4), replied("done", 1, 0.0)));
    assert_eq!(log.answered_by(Seq::new(1)), Some(AgentKind::Claude));
    assert_eq!(log.answered_by(Seq::new(4)), None);
}

#[test]
fn a_switch_on_an_old_page_does_not_promise_to_share_history_again() {
    let mut log = SessionLog::new(Place::new(1000));
    log.insert(event(Seq::new(1), switch()));
    assert!(!log.pending_switch(Seq::new(1)));
}
