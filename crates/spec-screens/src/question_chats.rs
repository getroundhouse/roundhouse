use protocol::capability::approvals::{Asks, Decision};
use protocol::capability::asking::{Choose, Question, QuestionAnswer, QuestionOption, TypedAnswer};
use protocol::capability::calls::Call;
use protocol::event::EventBody;
use protocol::fixtures::events::{
    first_turn, next_seq, replied, said as said_to, start_turn, text, typed_call, user_prompt,
};
use protocol::fixtures::{ApprovalRequest, approval_request, decided};
use protocol::model::{ChatQuestion, Place, QuestionReply, ToolUseId};
use protocol::prompt::{Prompt, PromptFrom};

use crate::chats::looked_around;

pub const TWO_ASKED: &str = "Asked 2 questions";

pub fn in_chat() -> Vec<EventBody> {
    let mut events = looked_around();
    let mut first = pr_state();
    first.header = None;
    first.options[0].recommended = true;
    let mut next = refresh();
    next.header = None;
    let context = Some("You can have the same workspace open on your phone and desktop.".into());
    let questions = vec![ChatQuestion { question: first, context }, ChatQuestion { question: next, context: None }];
    events.push(EventBody::QuestionAsked { question_id: "source".into(), questions, reply: None, withdrawn: None });
    events
}

pub const FAILED_CHECK: &str = "call/event/3/0";

pub fn answered_in_chat() -> Vec<EventBody> {
    let mut events = first_turn(user_prompt("Let me open a failed check from the sidebar."), []);
    let mut choice = protocol::fixtures::question(
        "What should open when you click a failed check?",
        &["Build log in a new tab", "Check page"],
        false,
    );
    choice.options[0].recommended = true;
    let context =
        "The build log shows the first error. The check page also lists earlier runs and lets you retry the check.";
    let target = ChatQuestion { question: choice, context: Some(context.into()) };
    let tooltip = ChatQuestion {
        question: protocol::fixtures::question("What should the tooltip say?", &[], false),
        context: None,
    };
    for (id, item, answer) in
        [("target", target, picked(&[0], None)), ("tooltip", tooltip, picked(&[], Some("Open build log")))]
    {
        let asked = next_seq(&events);
        let prompt = Prompt::new(item.question.said(&answer).collect::<Vec<_>>().join(", "));
        events.push(EventBody::QuestionAsked {
            question_id: id.into(),
            questions: vec![item],
            reply: None,
            withdrawn: None,
        });
        let from = PromptFrom::QuestionReply {
            question_id: id.into(),
            asked,
            asked_at: Place::new(asked.get()),
            reply: Box::new(QuestionReply { by: None, answers: vec![answer] }),
        };
        start_turn(&mut events, EventBody::UserPrompt { client_msg_id: None, prompt, from });
    }
    let answer = "I’ll open the build log in a new tab and use “Open build log” for the tooltip.";
    events.push(text("msg-1", answer));
    events.push(replied(answer, 40, 0.08));
    events
}

pub fn further_up() -> Vec<EventBody> {
    let mut events = in_chat();
    events.push(text("msg-3", "While you decide, I checked what the sidebar already knows about a workspace. It has the repository and branch name, so it can show a pull request without opening the chat."));
    let question = protocol::fixtures::question(MARK, &["Open", "Merged", "Closed", "Draft"], true);
    let questions = vec![ChatQuestion { question, context: None }];
    events.push(EventBody::QuestionAsked { question_id: "mark".into(), questions, reply: None, withdrawn: None });
    events.push(text("msg-4", "I’ll check how much room the mark has next to a long workspace name."));
    events
}

pub fn question() -> Vec<EventBody> {
    let mut events = looked_around();
    events.extend(asking("msg-3", "toolu-3", "approval-1", vec![pr_state()]));
    events
}

pub fn written_answer() -> Vec<EventBody> {
    let mut events = looked_around();
    let words = asked("How should the sidebar behave while the hub reconnects?", "Reconnecting", false, &[]);
    events.extend(asking("msg-3", "toolu-3", "approval-1", vec![words]));
    events
}

/// Three questions, the second of which takes several.
pub fn questions() -> Vec<EventBody> {
    let mut events = looked_around();
    events.extend(asking("msg-3", "toolu-3", "approval-1", vec![pr_state(), mark(), refresh()]));
    events
}

/// [`question`] answered, then two more, of which only the first was answered.
pub fn answered() -> Vec<EventBody> {
    let mut events = question();
    events.extend(answer("toolu-3", "approval-1", &[pr_state()], vec![picked(&[0], None)]));
    events.push(text("msg-4", TWO_MORE));
    events.extend(asking("msg-5", "toolu-4", "approval-2", vec![mark(), refresh()]));
    let marked = picked(&[0, 1], Some("Only while it's open"));
    events.extend(answer("toolu-4", "approval-2", &[mark(), refresh()], vec![marked, QuestionAnswer::default()]));
    events.push(text("msg-6", REPLY));
    events.push(replied(REPLY, 64, 0.18));
    events
}

pub const TWO_MORE: &str = "The hub, then. Two more things decide how the sidebar shows it.";
pub const MARKED: &str = "Open, Merged, Only while it's open";
pub const REPLY: &str = "I'll have the hub ask GitHub for each workspace's pull request and keep it on the workspace's \
                     record. The mark will show it while it's open or merged, and only while the pull request is \
                     open. I've left how often the hub asks again as it is, since you didn't say.";

pub const PR_STATE: &str = "Where should the PR state be fetched?";
pub const MARK: &str = "Which states should the sidebar's mark show?";
pub const REFRESH: &str = "How often should the hub ask GitHub again?";

fn pr_state() -> Question {
    let options = [
        ("In the hub", Some("Asked once, and every client gets it from the feed")),
        ("In each client", Some("Simpler, but every window asks GitHub on its own")),
    ];
    asked(PR_STATE, "PR state", false, &options)
}

fn mark() -> Question {
    let options = [
        ("Open", Some("Green, while it waits for review")),
        ("Merged", Some("Purple, until the workspace is archived")),
        ("Closed", Some("A muted red")),
        ("Draft", Some("Its own grey")),
    ];
    asked(MARK, "Mark", true, &options)
}

fn refresh() -> Question {
    asked(REFRESH, "Refresh", false, &[("Every minute", None), ("Every five minutes", None)])
}

fn asked(text: &str, header: &str, several: bool, options: &[(&str, Option<&str>)]) -> Question {
    let option = |(label, description): &(&str, Option<&str>)| QuestionOption {
        label: (*label).into(),
        description: description.map(Into::into),
        recommended: false,
        preview: None,
    };
    let choose = if several { Choose::Several } else { Choose::One };
    Question {
        text: text.into(),
        header: Some(header.into()),
        options: options.iter().map(option).collect(),
        choose,
        typed: TypedAnswer::Yes,
    }
}

fn picked(picked: &[u32], typed: Option<&str>) -> QuestionAnswer {
    QuestionAnswer { picked: picked.to_vec(), typed: typed.map(str::to_string) }
}

fn asking(message: &str, call: &str, approval: &str, questions: Vec<Question>) -> Vec<EventBody> {
    vec![
        typed_call(message, call, Call::Questions),
        ApprovalRequest {
            tool_use_id: Some(ToolUseId::from(call)),
            ..approval_request(approval, Asks::Questions { questions })
        }
        .into(),
    ]
}

fn answer(call: &str, approval: &str, questions: &[Question], answers: Vec<QuestionAnswer>) -> Vec<EventBody> {
    let said = |(question, answer): (&Question, &QuestionAnswer)| {
        let said: Vec<&str> = question.said(answer).collect();
        (!said.is_empty()).then(|| format!("\"{}\"=\"{}\"", question.text, said.join(", ")))
    };
    let told: Vec<String> = questions.iter().zip(&answers).filter_map(said).collect();
    let told = format!(
        "Your questions have been answered: {}. You can now continue with these answers in mind.",
        told.join(", ")
    );
    vec![decided(approval, Decision::Answer { answers }), said_to(call, &told)]
}
