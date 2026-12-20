//! A chat another chat's agent directs: its brief, the agent's reply, a prompt you sent, another reply, and a shorter
//! prompt from the other chat, so each is seen beside one of yours.

use protocol::event::EventBody;
use protocol::fixtures::events::{first_turn, replied, text, turn_ending_with, user_prompt};
use protocol::model::{QueuedPrompt, SessionId};
use protocol::prompt::{Prompt, PromptFrom};

/// The later prompt the directing chat's agent sends.
const LATER: &str = "The CLI moves in a separate workspace, so drop the alias once your tests pass.";

/// The directing chat, titled "Move the parsers" by its first line.
pub fn directing() -> Vec<EventBody> {
    let asked =
        "Move the parsers\n\nMove each parser in crates/parsers to the new error type, in a workspace for each.";
    first_turn(user_prompt(asked), [text("msg-1", "I'll start a workspace for each of the four parsers.")])
}

/// The chat `directing` sent its brief to, and a later prompt, after one you sent.
pub fn directed(directing: &SessionId) -> Vec<EventBody> {
    let brief = "Move the JSON parser to the new error type. You own crates/parsers/json, and nothing else. Done means \
                 its tests pass and its pull request is open.";
    let first = "I'll move the JSON parser's errors first, then fix its tests.";
    let mut events = first_turn(from(directing, brief), [text("msg-1", first), replied(first, 41, 0.12)]);
    let kept = "The old name stays as an alias. The tests pass, and the pull request is open.";
    turn_ending_with(
        &mut events,
        user_prompt("Keep the old error's name as an alias for now."),
        [text("msg-2", kept)],
        replied(kept, 26, 0.08),
    );
    let later = "The alias is gone, and the tests still pass.";
    turn_ending_with(&mut events, from(directing, LATER), [text("msg-3", later)], replied(later, 12, 0.04));
    events
}

/// The later prompt `directing` sent, waiting in the chat's queue.
pub fn queued(directing: &SessionId) -> QueuedPrompt {
    QueuedPrompt {
        intent: None,
        client_msg_id: "from-a-chat".into(),
        prompt: Prompt::new(LATER),
        from: PromptFrom::Session { session: directing.clone() },
        compaction: None,
    }
}

fn from(directing: &SessionId, said: &str) -> EventBody {
    EventBody::UserPrompt {
        client_msg_id: None,
        prompt: Prompt::new(said),
        from: PromptFrom::Session { session: directing.clone() },
    }
}
