//! Questions belong to the chat. The agent can carry on and hear the answer in a later turn.

use protocol::capability::asking::{Choose, Question, QuestionAnswer, QuestionOption, TypedAnswer};
use protocol::client::drafts::ChatQuestionAnswers;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ApprovalId, ChatQuestion, QuestionProblem};
use protocol::worker::ASK_QUESTION;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::schema::{choices, flag, link, nonempty, object, text};
use super::{Caller, call_of, messages};
use crate::error::internal;
use crate::hub::new_id;
use crate::store::operations::Saved;

pub(super) const ANSWER: &str = "answer_chat_question";

pub(super) fn asking() -> Value {
    let option = object(&["label"], json!({"label":text(),"description":text(),"recommended":{"type":"boolean"}}));
    let question = object(
        &["text"],
        json!({
            "text":text(), "context":text(), "options":nonempty(option),
            "choose": choices(&["one","several"]), "typed":choices(&["yes","no"])
        }),
    );
    json!({
        "name":ASK_QUESTION,"title":"Ask a question",
        "description":"Ask the person one or more short questions. Choices default to one and writing is allowed by default. \
            To recommend an option, set its `recommended` field to true. Keep the label to the answer itself. \
            Only recommend multiple options when `choose` is `several`. Never ask for secrets here. \
            Roundhouse sends the answer as a prompt. Continue with work the answer won’t change. \
            If you need the answer to go further, end your turn. Leave the decision open until you hear back.",
        "inputSchema":object(&["questions"],json!({"questions":nonempty(question)})),
        "outputSchema":object(&["question_id"],json!({"question_id":text()})),
        "annotations":{"readOnlyHint":false,"destructiveHint":false,"idempotentHint":false,"openWorldHint":false}
    })
}

pub(super) fn answering() -> Value {
    let entry = json!({"oneOf":[
        object(&["picked"],json!({"picked":nonempty(text()),"typed":text()})),
        object(&["typed"],json!({"typed":text()})),
        object(&["skip"],json!({"skip":flag()}))
    ]});
    json!({
        "name":ANSWER,"title":"Answer a chat’s question",
        "description":"Use a question_id with can_answer in another chat’s get_chat.waiting_on. Give one answer per question in order. Pick exact labels, write an answer, or skip. A skip gives no consent. If delivery fails, the question reopens.",
        "inputSchema":object(&["chat","question_id","answers"],json!({"chat":link("chat"),"question_id":text(),"answers":nonempty(entry)})),
        "outputSchema":object(&["chat","question_id"],json!({"chat":link("chat"),"question_id":text()})),
        "annotations":{"readOnlyHint":false,"destructiveHint":false,"idempotentHint":false,"openWorldHint":false}
    })
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Ask {
    questions: Vec<Item>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Item {
    text: String,
    context: Option<String>,
    options: Option<Vec<OptionGiven>>,
    #[serde(default)]
    choose: Choose,
    #[serde(default)]
    typed: TypedAnswer,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct OptionGiven {
    label: String,
    description: Option<String>,
    #[serde(default)]
    recommended: bool,
}

fn invalid(problem: impl Into<String>) -> ApiError {
    ApiError::new(ErrorCode::InvalidRequest, problem.into())
}

impl Item {
    fn checked(self) -> Result<ChatQuestion, ApiError> {
        if self.options.as_ref().is_some_and(Vec::is_empty) {
            return Err(invalid("Omit options for a written answer."));
        }
        let options = self
            .options
            .unwrap_or_default()
            .into_iter()
            .map(|o| QuestionOption {
                label: o.label,
                description: o.description,
                recommended: o.recommended,
                preview: None,
            })
            .collect();
        let question = Question { text: self.text, header: None, options, choose: self.choose, typed: self.typed };
        Ok(ChatQuestion { question, context: self.context })
    }
}

pub(super) async fn ask(caller: &Caller<'_>, params: &Map<String, Value>) -> Result<Value, ApiError> {
    let args: Ask = messages::args(params)?;
    let saved = caller
        .write_chat(ASK_QUESTION, call_of(params).as_ref(), args, async |args, op| {
            let questions = args.questions.into_iter().map(Item::checked).collect::<Result<Vec<_>, _>>()?;
            ChatQuestion::check_group(&questions).map_err(|e| invalid(e.to_string()))?;
            let run =
                caller.session.agent_capabilities.as_ref().ok_or_else(|| invalid(protocol::worker::ASK_PARENT))?.run;
            let session = caller.hub.live_session(&caller.session.id).await?;
            let id = ApprovalId::from(new_id());
            op.run(session.ask_question(run, id.clone(), questions)).await?;
            Ok(Saved::Question(id))
        })
        .await?;
    let Saved::Question(id) = saved else { return Err(internal("wrong receipt for a question")) };
    Ok(json!({"question_id":id}))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    chat: String,
    question_id: ApprovalId,
    answers: Vec<Entry>,
}

#[derive(Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
enum Entry {
    Pick { picked: Vec<String>, typed: Option<String> },
    Write { typed: String },
    Skip { skip: bool },
}

impl Entry {
    fn checked(self, q: &ChatQuestion) -> Result<QuestionAnswer, QuestionProblem> {
        match self {
            Self::Skip { skip: true } => Ok(QuestionAnswer::default()),
            Self::Pick { picked, typed } if !picked.is_empty() => q.by_label(&picked, typed),
            Self::Write { typed } => q.by_label(&[], Some(typed)),
            Self::Skip { skip: false } | Self::Pick { .. } => Err(QuestionProblem::Invalid),
        }
    }
}

pub(super) async fn answer(caller: &Caller<'_>, params: &Map<String, Value>) -> Result<Value, ApiError> {
    let args: Answer = messages::args(params)?;
    let chat = messages::chat_link(&args.chat)?;
    let receipt = json!({"chat":args.chat,"question_id":args.question_id});
    caller
        .write_chat(ANSWER, call_of(params).as_ref(), args, async |args, op| {
            messages::target(caller, &chat).await?;
            let id = chat.clone();
            let key = args.question_id.clone();
            let open = caller.hub.blocking(move |store| store.open_question(&id, &key)).await?;
            if args.answers.len() != open.questions.len() {
                return Err(invalid(QuestionProblem::Incomplete.to_string()));
            }
            let answers = args
                .answers
                .into_iter()
                .zip(&open.questions)
                .map(|(a, q)| a.checked(q))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| invalid(e.to_string()))?;
            let change = ChatQuestionAnswers { id: chat, question_id: args.question_id.clone(), answers };
            op.run(caller.hub.answer_question(change, Some(caller.session.id.clone()))).await?;
            Ok(Saved::Question(args.question_id))
        })
        .await?;
    Ok(receipt)
}
