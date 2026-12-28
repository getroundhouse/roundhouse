use protocol::capability::turns::{Goal, GoalAction, GoalResolution, GoalStatus};
use protocol::event::EventBody;
use protocol::fixtures::events::{first_turn, replied, text, turn_ending_with, user_prompt};
use protocol::model::{Place, Seq};

use crate::chats::{ASK, ATTACHED_REPLY, REPLY};

pub fn goal() -> Goal {
    Goal {
        created_at: Some(17),
        objective: "Show PR status at both sidebar widths without covering the branch name.".into(),
        status: GoalStatus::Active,
        used_tokens: 8420,
        budget_tokens: Some(20000),
        used_seconds: Some(372),
        turns: None,
        reply: None,
        blocked_at: None,
    }
}

pub fn blocked_goal() -> (Vec<EventBody>, Goal) {
    let reply = "The badge fits in the wide sidebar. At the narrowest width, should I shorten the branch name or hide the badge?";
    let mut goal = Goal { status: GoalStatus::Blocked, reply: Some("msg-1".into()), budget_tokens: None, ..goal() };
    let block = EventBody::GoalBlocked { goal: Box::new(goal.clone()), resolution: None };
    let events =
        first_turn(user_prompt("Check both sidebar widths."), [text("msg-1", reply), block, replied(reply, 9, 0.04)]);
    goal.blocked_at = blocked_at(&events);
    (events, goal)
}

/// Where a chat of only `events` shows the goal's card.
pub fn blocked_at(events: &[EventBody]) -> Option<Place> {
    let place = (1..).map(Place::new).zip(events).find(|(_, event)| matches!(event, EventBody::GoalBlocked { .. }));
    place.map(|(place, _)| place)
}

pub fn met_goal() -> (Vec<EventBody>, Goal) {
    let reply = "The PR badge stays visible at both widths. Long branch names now end in an ellipsis before the badge.";
    let goal = Goal { status: GoalStatus::Met, budget_tokens: None, ..goal() };
    let events = first_turn(
        user_prompt("Check both sidebar widths."),
        [text("msg-1", reply), EventBody::GoalMet((&goal).into()), replied(reply, 9, 0.04)],
    );
    (events, goal)
}

/// The reply that needs attention is above the latest exchange.
pub fn goal_to_review() -> (Vec<EventBody>, Goal) {
    let (mut events, goal) = blocked_goal();
    for (id, prompt, reply) in [("why", "Why do they overlap?", ATTACHED_REPLY), ("feed", ASK, REPLY)] {
        turn_ending_with(&mut events, user_prompt(prompt), [text(id, reply)], replied(reply, 21, 0.08));
    }
    (events, goal)
}

pub fn resolved_goal() -> Vec<EventBody> {
    let (mut events, _) = blocked_goal();
    let resolution = GoalResolution { action: GoalAction::Cleared, wait_ms: Some(120_000) };
    events.push(EventBody::GoalResolved { blocked: Seq::new(4), resolution });
    events
}
