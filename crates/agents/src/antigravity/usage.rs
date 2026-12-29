//! `agy usage --json` answers from the sign-in on the machine without starting a conversation, as
//! `docs/reference/antigravity-cli.md` says.

use std::sync::Arc;
use std::time::Instant;

use jiff::Timestamp;
use protocol::capability::Report;
use protocol::model::ModelName;
use protocol::model::limits::{A_WEEK, Amount, AtZero, Covers, FIVE_HOURS, Limit};
use serde::Deserialize;
use tracing::{Instrument as _, debug};

use super::launch::Purpose;
use super::probe::Probe;
use super::running::{LaunchContext, Shared};
use crate::acp::{ConfigChoice, ConfigOption, SessionUpdate};
use crate::limits::Unsaid;
use crate::{AgentOptions, AgentOutput};

/// The first `agy` that says who's signed in, without which the limits have no account to go under. It's also the
/// first to leave out an amount it doesn't know, where an older one says none is left.
const FIRST_ASKED: [u32; 3] = [1, 5, 28];

/// How the CLI ends when it's given something it doesn't take, which is also how it refuses a login it has no
/// limits to tell of, such as an API key.
const WONT: i32 = 2;

/// Only a conversation's own process asks, and only of a CLI that says it's new enough.
pub(super) fn asked_of(purpose: &Purpose, version: Option<&str>) -> bool {
    matches!(purpose, Purpose::Agent) && version.and_then(numbers).is_some_and(|version| version >= FIRST_ASKED)
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.').map(|part| part.parse().ok());
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(numbers)
}

/// The CLI never says by itself, so the first of the agent's work asks, and its work after that once the gap has
/// passed.
pub(super) fn after(shared: &Arc<Shared>, update: &SessionUpdate) {
    if works(update) && shared.usage.lock().begin(false, Instant::now()) {
        ask_and_report(shared);
    }
}

pub(super) fn at_a_turns_end(shared: &Arc<Shared>) {
    if shared.usage.lock().begin_now(Instant::now()) {
        ask_and_report(shared);
    }
}

fn ask_and_report(shared: &Arc<Shared>) {
    let shared = shared.clone();
    let span = shared.run.span();
    tokio::spawn(
        async move {
            let answer = ask(&shared.context).await.and_then(|stdout| {
                let offered = models_offered(&shared.state.lock().config_options);
                limits(&stdout, &offered).ok_or(Unsaid::ThisTime)
            });
            let limits = shared.usage.lock().answered(answer);
            if let Some(limits) = limits {
                shared
                    .run
                    .emit(AgentOutput::Report(Report::AccountLimits { limits, complete: true, gone: Vec::new() }))
                    .await;
            }
        }
        .instrument(span),
    );
}

/// What the model writes and the tools it calls are the agent at work. What the CLI says of itself, such as its mode
/// or how full the context is, comes when a conversation opens too.
fn works(update: &SessionUpdate) -> bool {
    matches!(
        update,
        SessionUpdate::AgentThoughtChunk { .. }
            | SessionUpdate::AgentMessageChunk { .. }
            | SessionUpdate::ToolCall(_)
            | SessionUpdate::ToolCallUpdate(_)
    )
}

/// Its PID is recorded beside the conversation's, since that record is its own process's.
pub(super) async fn ask(context: &LaunchContext) -> Result<String, Unsaid> {
    let pid_file = context.options.pid_file.as_ref().map(|file| file.with_extension("usage.pid"));
    let options = AgentOptions { pid_file, ..context.options.clone() };
    let args = ["usage", "--json"];
    let (status, stdout, stderr) = match Probe::default()
        .run(&context.bin, &context.cwd, &context.env, &options, &args)
        .await
    {
        Ok(ran) => ran,
        Err(e) => {
            debug!(name: "antigravity.limits_unasked", error = %e, "Couldn't ask an agent's CLI for its account's limits");
            return Err(Unsaid::ThisTime);
        }
    };
    if !status.success() {
        debug!(
            name: "antigravity.limits_unsaid",
            code = status.code(),
            said = stderr.trim(),
            "An agent's CLI didn't say what's left of its account's limits"
        );
        return Err(if status.code() == Some(WONT) { Unsaid::Ever } else { Unsaid::ThisTime });
    }
    Ok(stdout)
}

/// Each model the conversation's CLI offers, as it names it and as a chat is asked to run it.
fn models_offered(options: &[ConfigOption]) -> Vec<ConfigChoice> {
    options.iter().find(|option| option.id == "model").map_or_else(Vec::new, |option| option.options.clone())
}

#[derive(Deserialize)]
struct Answer {
    command: Command,
}

#[derive(Deserialize)]
struct Command {
    data: Data,
}

#[derive(Deserialize)]
struct Data {
    groups: Vec<Group>,
}

#[derive(Deserialize)]
struct Group {
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    buckets: Vec<Bucket>,
}

#[derive(Deserialize)]
struct Bucket {
    id: String,
    #[serde(default)]
    window: Option<String>,
    #[serde(default)]
    remaining_fraction: Option<f64>,
    #[serde(default)]
    reset_time: Option<String>,
}

/// Every limit the account has, since the CLI lists them all. `None` for an answer that isn't the list. A bucket that
/// doesn't say how much is left is left out, as one the CLI couldn't read is.
fn limits(stdout: &str, offered: &[ConfigChoice]) -> Option<Vec<Limit>> {
    let answer: Answer = serde_json::from_str(stdout).ok()?;
    let limit = |named: &str, covers: &Covers, bucket: Bucket| {
        let window_minutes = bucket.window.as_deref().and_then(window_minutes);
        Some(Limit {
            id: bucket.id.into(),
            label: Some(named.to_string()),
            group: Some(named.to_string()),
            amount: Amount::Share { used_percent: 100 - left_percent(bucket.remaining_fraction?) },
            window_minutes,
            resets_at_ms: bucket.reset_time.and_then(|at| at.parse::<Timestamp>().ok()).map(Timestamp::as_millisecond),
            covers: covers.clone(),
            // Nobody has seen what the CLI does once a group has none left, where the account may go on into credits.
            at_zero: AtZero::Unknown,
            heard_at_ms: None,
            standing: crate::limits::standing_over(window_minutes),
        })
    };
    let mut listed = Vec::new();
    for Group { name, description, buckets } in answer.command.data.groups {
        let covers = covered(description.as_deref(), offered);
        listed.extend(buckets.into_iter().filter_map(|bucket| limit(&name, &covers, bucket)));
    }
    Some(listed)
}

/// A group names its models only in a sentence, a list after a colon of what the CLI calls each. Those of them the
/// conversation's CLI offers are covered, by the names a chat is asked to run them under. With none, as for a
/// sentence in another form, what the group covers isn't known.
fn covered(description: Option<&str>, offered: &[ConfigChoice]) -> Covers {
    let listed = description.and_then(|sentence| sentence.split_once(':')).map_or("", |(_, listed)| listed);
    let named: Vec<&str> = listed.split(',').map(str::trim).collect();
    let models: Vec<ModelName> = offered
        .iter()
        .filter(|model| named.contains(&model.name.as_str()))
        .filter_map(|model| ModelName::try_from(model.value.clone()).ok())
        .collect();
    if models.is_empty() { Covers::Other } else { Covers::Models { models } }
}

/// To the nearest percent, except that only one with none left reads as none, and only a whole one as whole.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a share kept between 0 and 100 before it's cast"
)]
fn left_percent(fraction: f64) -> u8 {
    if fraction <= 0.0 {
        return 0;
    }
    if fraction >= 1.0 {
        return 100;
    }
    (fraction * 100.0).round().clamp(1.0, 99.0) as u8
}

fn window_minutes(window: &str) -> Option<u32> {
    match window {
        "5h" => Some(FIVE_HOURS),
        "weekly" => Some(A_WEEK),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use protocol::model::limits::Standing;
    use serde_json::json;

    use super::*;

    fn said(groups: &serde_json::Value) -> String {
        json!({"status": "SUCCESS", "command": {"name": "usage", "data": {"groups": groups}}}).to_string()
    }

    fn two_groups() -> serde_json::Value {
        json!([
            {"name": "Gemini Models", "description": "Models within this group: Gemini Neon, Orchestrator (Neon)",
             "buckets": [
                {"id": "gemini-weekly", "name": "Weekly Limit Remaining", "window": "weekly",
                 "remaining_fraction": 0.72, "reset_time": "2026-01-05T00:00:00Z"},
                {"id": "gemini-5h", "name": "Five Hour Limit Remaining", "window": "5h", "remaining_fraction": 1},
            ]},
            {"name": "Claude and GPT models", "description": "Models within this group: Claude Opus 5.5",
             "buckets": [
                {"id": "3p-weekly", "name": "Weekly Limit Remaining", "window": "weekly", "remaining_fraction": 0},
            ]},
        ])
    }

    fn offered() -> Vec<ConfigChoice> {
        let model =
            |value: &str, name: &str| ConfigChoice { value: value.into(), name: name.into(), description: None };
        vec![
            model("gemini-4-neon", "Gemini Neon"),
            model("gemini-4-carbon", "Gemini Carbon"),
            model("gemini-pro-orchestrator-neon", "Orchestrator (Neon)"),
            model("claude-opus-5-5", "Claude Opus 5.5"),
        ]
    }

    fn models(names: &[&'static str]) -> Covers {
        Covers::Models { models: names.iter().map(|name| ModelName::named(name)).collect() }
    }

    #[test]
    fn each_bucket_is_a_limit_named_by_its_group_with_its_week_primary_and_its_five_hours_secondary() {
        let limits = limits(&said(&two_groups()), &offered()).unwrap();

        let ids: Vec<&str> = limits.iter().map(|limit| limit.id.as_str()).collect();
        assert_eq!(ids, ["gemini-weekly", "gemini-5h", "3p-weekly"]);
        let week = &limits[0];
        assert_eq!((week.label.as_deref(), week.group.as_deref()), (Some("Gemini Models"), Some("Gemini Models")));
        assert_eq!((week.window_minutes, week.left_percent()), (Some(A_WEEK), Some(72)));
        assert_eq!(week.resets_at_ms, Some(1_767_571_200_000));
        assert_eq!((week.at_zero, week.heard_at_ms, week.standing), (AtZero::Unknown, None, Standing::Primary));
        let five_hours = &limits[1];
        assert_eq!((five_hours.window_minutes, five_hours.left_percent()), (Some(FIVE_HOURS), Some(100)));
        assert_eq!(five_hours.resets_at_ms, None, "nothing used of it, so the CLI says no time");
        assert_eq!(five_hours.standing, Standing::Secondary);
        assert_eq!((limits[2].label.as_deref(), limits[2].left_percent()), (Some("Claude and GPT models"), Some(0)));
    }

    #[test]
    fn a_group_covers_the_models_its_sentence_names_that_the_cli_offers_by_the_names_a_chat_runs_them_under() {
        let limits = limits(&said(&two_groups()), &offered()).unwrap();

        let geminis = models(&["gemini-4-neon", "gemini-pro-orchestrator-neon"]);
        assert_eq!((&limits[0].covers, &limits[1].covers), (&geminis, &geminis), "not Carbon, which it doesn't name");
        assert_eq!(limits[2].covers, models(&["claude-opus-5-5"]));
    }

    #[test]
    fn what_a_group_covers_isnt_known_from_a_sentence_in_another_form_or_one_naming_nothing_the_cli_offers() {
        let covers = |sentence: Option<&str>| covered(sentence, &offered());

        assert_eq!(covers(None), Covers::Other);
        assert_eq!(covers(Some("Gemini Neon and Gemini Carbon share this group")), Covers::Other, "no list");
        assert_eq!(covers(Some("Models within this group: Gemini Argon, GPT 6")), Covers::Other);
        assert_eq!(covers(Some("Models: Gemini Argon,Gemini Carbon ")), models(&["gemini-4-carbon"]));
        assert_eq!(
            covered(Some("Models within this group: Gemini Neon"), &[]),
            Covers::Other,
            "a CLI that offers none"
        );
    }

    #[test]
    fn a_window_that_isnt_the_week_or_five_hours_is_neither_primary_nor_secondary() {
        let daily =
            json!([{"name": "Gemini Models", "buckets": [{"id": "d", "window": "daily", "remaining_fraction": 1}]}]);

        assert_eq!(limits(&said(&daily), &[]).unwrap()[0].standing, Standing::Other);
    }

    #[test]
    fn only_none_left_reads_as_none_and_only_a_whole_one_as_whole() {
        assert_eq!([0.0, 0.001, 0.004, 0.006].map(left_percent), [0, 1, 1, 1]);
        assert_eq!([0.284, 0.286, 0.5].map(left_percent), [28, 29, 50]);
        assert_eq!([0.994, 0.999, 1.0].map(left_percent), [99, 99, 100]);
        assert_eq!([-0.2, 1.3].map(left_percent), [0, 100], "outside what a share can be");
    }

    #[test]
    fn a_bucket_that_says_no_amount_is_left_out_and_one_over_an_unknown_window_is_kept_without_it() {
        let groups = json!([
            {"name": "Shared pool"},
            {"name": "Gemini Models", "buckets": [
                {"id": "gemini-weekly", "window": "weekly"},
                {"id": "gemini-daily", "window": "daily", "remaining_fraction": 0.5, "reset_time": "soon"},
            ]},
        ]);

        let limits = limits(&said(&groups), &[]).unwrap();

        assert_eq!(limits.len(), 1, "a group with no buckets and a bucket with no amount name no limit");
        let daily = &limits[0];
        assert_eq!((daily.id.as_str(), daily.window_minutes, daily.resets_at_ms), ("gemini-daily", None, None));
        assert_eq!(daily.left_percent(), Some(50));
    }

    #[test]
    fn an_answer_that_isnt_the_list_is_no_answer() {
        assert_eq!(limits("", &[]), None);
        assert_eq!(limits("Gemini Models\tWeekly Limit Remaining\t72%", &[]), None);
        assert_eq!(limits(&json!({"status": "SUCCESS", "response": "hello"}).to_string(), &[]), None);
        assert_eq!(limits(&said(&json!([])), &[]), Some(Vec::new()), "the list, with nothing in it");
    }

    #[test]
    fn what_the_agent_writes_and_calls_is_its_work_and_what_the_cli_says_of_itself_isnt() {
        let update = |update: serde_json::Value| crate::acp::parse_session_update(&json!({"update": update}));
        let text = json!({"type": "text", "text": "Hello"});

        assert!(works(&update(json!({"sessionUpdate": "agent_message_chunk", "content": text}))));
        assert!(works(&update(json!({"sessionUpdate": "agent_thought_chunk", "content": text}))));
        assert!(works(&update(json!({"sessionUpdate": "tool_call", "toolCallId": "c", "name": "run_command"}))));
        assert!(works(&update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "c", "status": "completed"}))));
        assert!(!works(&update(json!({"sessionUpdate": "usage_update", "used": 0, "size": 1_048_576}))));
        assert!(!works(&update(json!({"sessionUpdate": "current_mode_update", "currentModeId": "plan"}))));
        assert!(!works(&update(json!({"sessionUpdate": "user_message_chunk", "content": text}))));
        assert!(!works(&update(json!({"sessionUpdate": "available_commands_update", "availableCommands": []}))));
    }

    #[test]
    fn only_a_conversation_on_a_cli_that_says_its_new_enough_asks() {
        assert!(asked_of(&Purpose::Agent, Some("1.5.28")));
        assert!(asked_of(&Purpose::Agent, Some("1.6.1")));
        assert!(asked_of(&Purpose::Agent, Some("2.0.0")));
        assert!(!asked_of(&Purpose::Agent, Some("1.5.27")), "it says none is left where it doesn't know");
        assert!(!asked_of(&Purpose::Agent, Some("1.4.30")));
        assert!(!asked_of(&Purpose::Agent, None), "a CLI that doesn't say");
        assert!(!asked_of(&Purpose::Agent, Some("nightly")));
        assert!(!asked_of(&Purpose::Preflight, Some("1.6.1")), "a one-off call");
    }
}
