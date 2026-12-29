#![cfg(test)]
use protocol::capability::Control;
use protocol::capability::approvals::{Decision, Remember};
use protocol::capability::settings::{Effort, Speed};
use protocol::model::{AgentKind, ModelName, Seq};
use protocol::prompt::{ModelSelection, Prompt};
use serde_json::json;
use tokio::io::AsyncBufReadExt as _;

use super::puppet::{Cli, in_a_turn, launched, open, prompt, started, with};
use crate::{Handoff, NotHandedOff};

#[tokio::test]
async fn a_prompt_is_accepted_into_the_turn_it_starts_and_the_next_steers_it() {
    let (mut cli, turn) = in_a_turn().await;

    let giving = cli.give(prompt("b"));
    let steer = cli.prompted("b").await;
    cli.lifecycle(&steer, "queued").await;
    giving.await.unwrap().unwrap();
    cli.lifecycle(&steer, "started").await;
    let accepted = format!("b accepted in {turn}");
    assert_eq!(cli.until(&accepted).await, [accepted]);

    // The CLI says a turn's own prompt ended only after the turn's result.
    cli.lifecycle(&steer, "completed").await;
    cli.ends().await;
    cli.lifecycle(&turn, "completed").await;
    assert_eq!(cli.until("idle, ready").await, ["turn ended: Success", "idle, ready"]);

    cli.give(prompt("c"));
    let next = cli.prompted("c").await;
    cli.takes(&next).await;
    let accepted = format!("c accepted in {next}");
    assert_eq!(cli.until(&accepted).await, [format!("running {next}, ready"), accepted]);
    cli.agent.stop().await;
}

#[tokio::test]
async fn a_prompt_the_cli_never_starts_is_blocked_or_rejected_as_it_says() {
    for (states, outcome) in [
        (&["queued", "cancelled"][..], "a blocked"),
        (&["queued", "discarded"], "a blocked"),
        (&["refused"], "a rejected: Claude Code wouldn't take the prompt"),
        (&["queued", "completed"], "a accepted in ?"),
    ] {
        let mut cli = open().await;
        cli.give(prompt("a"));
        let uuid = cli.prompted("a").await;

        for state in states {
            cli.lifecycle(&uuid, state).await;
        }

        assert_eq!(cli.until(outcome).await, [outcome], "{states:?}");
        cli.agent.stop().await;
    }
}

#[tokio::test]
async fn a_prompt_that_has_to_wait_is_blocked_without_being_sent() {
    let (mut cli, turn) = in_a_turn().await;
    let mut separate = prompt("separate");
    separate.prompt.separate_turn = true;
    let on_another_model = with(ModelSelection { model: ModelName::named("opus"), ..launched() }, "opus");
    for waits in [separate, on_another_model] {
        let blocked = format!("{} blocked", waits.id);
        cli.agent.hand_off(&waits).await.unwrap();
        assert_eq!(cli.until(&blocked).await, [blocked]);
    }

    let giving = cli.give(prompt("b"));
    let steer = cli.prompted("b").await;
    cli.lifecycle(&steer, "queued").await;
    giving.await.unwrap().unwrap();
    cli.agent.hand_off(&prompt("c")).await.unwrap();
    assert_eq!(cli.until("c blocked").await, ["c blocked"], "the CLI has yet to take the one before");
    cli.lifecycle(&steer, "started").await;
    cli.until(&format!("b accepted in {turn}")).await;
    cli.agent.stop().await;
}

#[tokio::test]
async fn a_prompts_own_model_and_effort_are_set_before_its_sent() {
    let mut cli = open().await;
    let opus = ModelSelection { model: ModelName::named("opus"), effort: Effort::Low, ..launched() };
    cli.give(with(opus.clone(), "a"));

    assert_eq!(cli.asked("set_model", json!({"model":"opus"})).await["model"], "opus");
    assert_eq!(cli.asked("apply_flag_settings", json!(null)).await["settings"]["effortLevel"], "low");
    cli.asked("get_settings", json!({"applied":{"effort":"low"}})).await;
    let turn = cli.prompted("a").await;
    cli.takes(&turn).await;
    let accepted = format!("a accepted in {turn}");
    assert_eq!(cli.until(&accepted).await, [format!("running {turn}, ready, opus at Low"), accepted]);

    cli.give(with(ModelSelection { effort: Effort::Max, ..opus.clone() }, "b"));
    assert_eq!(cli.asked("apply_flag_settings", json!(null)).await["settings"]["effortLevel"], "max");
    cli.asked("get_settings", json!({"applied":{"effort":"max"}})).await;
    let steer = cli.prompted("b").await;
    cli.lifecycle(&steer, "started").await;
    let accepted = format!("b accepted in {turn}");
    assert_eq!(cli.until(&accepted).await, [format!("running {turn}, ready, opus at Max"), accepted]);

    cli.give(with(opus, "c"));
    cli.asked("apply_flag_settings", json!(null)).await;
    cli.asked("get_settings", json!({"applied":{"effort":"max"}})).await;
    let rejected = "c rejected: the agent kept its effort at max, rather than low";
    assert_eq!(cli.until(rejected).await, [rejected]);
    cli.agent.stop().await;
}

#[tokio::test]
async fn a_prompt_this_run_could_never_be_set_for_is_rejected() {
    let mut cli = open().await;
    for (selection, why) in [
        (
            ModelSelection { agent: AgentKind::Codex, ..launched() },
            "The prompt is for another agent, and Claude is still running",
        ),
        (ModelSelection { speed: Speed::Fast, ..launched() }, "Claude can't use the prompt's speed"),
        (ModelSelection { effort: Effort::Unknown, ..launched() }, &crate::AgentError::UnknownEffort.to_string()),
    ] {
        cli.agent.hand_off(&with(selection, "a")).await.unwrap();
        let rejected = format!("a rejected: {why}");
        assert_eq!(cli.until(&rejected).await, [rejected]);
    }
    cli.agent.stop().await;
}

#[tokio::test]
async fn a_prompt_the_cli_says_nothing_of_is_unknown_once_and_can_still_be_taken() {
    let mut cli = open().await;
    let giving = cli.give(prompt("a"));
    let turn = cli.prompted("a").await;

    // With nothing else to do, a paused clock goes straight to the end of the wait.
    tokio::time::pause();
    giving.await.unwrap().unwrap();
    tokio::time::resume();
    assert_eq!(cli.until("a unknown").await, ["a unknown"]);

    cli.takes(&turn).await;
    let accepted = format!("a accepted in {turn}");
    assert_eq!(cli.until(&accepted).await, [format!("running {turn}, ready"), accepted]);
    cli.agent.stop().await;
}

#[tokio::test]
async fn a_prompt_whose_sender_gives_up_partway_is_still_sent_whole() {
    let mut cli = open().await;
    // More than the pipes between here and the script hold.
    let long = "word ".repeat(400_000);
    let giving = cli.give(Handoff { prompt: Prompt::new(long.clone()), ..prompt("a") });
    assert!(!waiting::task::for_signal("its start", cli.input.fill_buf()).await.unwrap().is_empty());

    giving.abort();
    assert!(giving.await.unwrap_err().is_cancelled());

    cli.prompted(&long).await;
    cli.agent.stop().await;
}

#[tokio::test]
async fn a_cancel_returns_only_once_the_turn_is_over() {
    let (mut cli, turn) = in_a_turn().await;

    let cancelling = cli.control(Control::Cancel);
    let asked = cli.asked("interrupt", json!({"still_queued":[],"cancelled":[]})).await;
    assert_eq!(asked["cancel_queued"], true);
    let stopping = format!("running {turn}, not ready");
    assert_eq!(cli.until(&stopping).await, [stopping]);
    // Its answer has been read by the time this has.
    cli.agent.hand_off(&prompt("b")).await.unwrap();
    cli.say(json!({"type":"system","subtype":"status","permissionMode":"plan"})).await;
    assert_eq!(cli.until("b blocked").await, ["b blocked"]);
    assert!(!cancelling.is_finished());

    cli.say(json!({"type":"result","subtype":"error_during_execution","is_error":true,
        "terminal_reason":"aborted_tools","errors":[]}))
        .await;
    assert_eq!(cli.until("idle, ready").await, ["turn ended: Cancelled", "idle, ready"]);
    waiting::task::for_signal("the cancel", cancelling).await.unwrap().unwrap();

    let idle = cli.control(Control::Cancel);
    cli.asked("interrupt", json!({"still_queued":[],"cancelled":[]})).await;
    waiting::task::for_signal("a cancel with nothing running", idle).await.unwrap().unwrap();
    cli.agent.stop().await;
}

fn asks(id: &str, subagent: Option<&str>) -> serde_json::Value {
    let mut request = json!({"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"ls"},"tool_use_id":id});
    if let Some(subagent) = subagent {
        request["agent_id"] = json!(subagent);
    }
    json!({"type":"control_request","request_id":id,"request":request})
}

#[tokio::test]
async fn only_the_agents_own_approval_holds_it_up() {
    let (mut cli, turn) = in_a_turn().await;
    cli.say(asks("child", Some("subagent"))).await;
    cli.say(asks("own", None)).await;
    let asking = format!("asking in {turn}, not ready");
    assert_eq!(cli.until(&asking).await, [asking]);
    cli.agent.hand_off(&prompt("b")).await.unwrap();
    assert_eq!(cli.until("b blocked").await, ["b blocked"]);

    let decision = Decision::Allow { remember: Remember::Once };
    cli.agent.control(&Control::Decide { approval: "own".into(), decision }).await.unwrap();

    let running = format!("running {turn}, ready");
    assert_eq!(cli.until(&running).await, [running]);
    cli.agent.stop().await;
}

#[tokio::test]
async fn a_turn_the_agent_starts_by_itself_is_shown_and_can_be_steered() {
    let mut cli = open().await;
    cli.begins().await;
    let giving = cli.give(prompt("a"));
    let steer = cli.prompted("a").await;
    cli.lifecycle(&steer, "started").await;
    giving.await.unwrap().unwrap();
    cli.ends().await;

    let said = cli.until("idle, ready").await;

    let turn = said[0].strip_prefix("running ").and_then(|said| said.strip_suffix(", ready")).unwrap();
    assert_ne!(turn, steer);
    assert_eq!(said[1..], [&format!("a accepted in {turn}"), "turn ended: Success", "idle, ready"]);
    cli.agent.stop().await;
}

#[tokio::test]
async fn nothing_is_given_to_an_agent_thats_compacting() {
    let mut cli = open().await;
    let compacting = cli.control(Control::Compact { asked: Seq::new(7), keeping: None });
    let turn = cli.prompted("/compact").await;
    compacting.await.unwrap().unwrap();
    assert_eq!(cli.until("running ?, not ready").await, ["running ?, not ready"]);
    cli.agent.hand_off(&prompt("a")).await.unwrap();
    assert_eq!(cli.until("a blocked").await, ["a blocked"]);

    cli.takes(&turn).await;
    cli.ends().await;

    let said = cli.until("idle, ready").await;
    assert_eq!(said, [&format!("running {turn}, not ready"), "turn ended: Success", "idle, ready"]);
    cli.agent.stop().await;
}

#[tokio::test]
async fn a_prompt_sent_to_a_launch_that_lost_its_conversation_goes_to_the_next_and_is_accepted_once() {
    let lost = r#"case " $* " in *" --resume s "*) read -r line; echo "No conversation found with session ID: s" >&2; exit 1;; esac"#;
    let (dir, agent, output) = started(lost, true).await;
    let giving = tokio::spawn({
        let agent = agent.clone();
        async move { agent.hand_off(&prompt("a")).await }
    });
    let mut cli = Cli::attached(dir, agent, output).await;

    let turn = cli.prompted("a").await;
    cli.takes(&turn).await;
    giving.await.unwrap().unwrap();
    cli.ends().await;

    let said = cli.until("idle, ready").await;
    assert_eq!(said, ["idle, ready"]);
    let said = cli.until("idle, ready").await;
    let accepted = format!("a accepted in {turn}");
    assert_eq!(said, [&format!("running {turn}, ready"), &accepted, "turn ended: Success", "idle, ready"]);
    cli.agent.stop().await;
    assert_eq!(cli.until("exited").await, ["exited"]);
}

#[tokio::test]
async fn a_broken_pipe_proves_a_miss_only_before_the_first_byte() {
    let ready = r#"echo '{"type":"test/ready"}'"#;
    let closed = format!("exec 0<&-\n{ready}");
    let partial = format!("{ready}\ndd bs=1 count=1 of=/dev/null\nexec 0<&-");
    for (close, expected, reports) in
        [(closed, Err(NotHandedOff::Gone), &["exited"][..]), (partial, Ok(()), &["a unknown", "exited"][..])]
    {
        // Keep the CLI alive until the write has failed, so its supervisor can't report the exit first.
        let script = format!(
            r#"
            mkfifo finish
            echo '{{"type":"system","subtype":"init","session_id":"s"}}'
            read -r context_request
            {close}
            exec cat finish
        "#
        );
        let (_dir, agent, mut output) = started(&script, false).await;
        crate::testing::heard(&mut output, &launched(), "test/ready").await;

        // More than the pipe holds, so a CLI that reads one byte closes it mid-write.
        let handoff = Handoff { prompt: Prompt::new("x".repeat(2 << 20)), ..prompt("a") };
        let sent = agent.hand_off(&handoff).await;
        assert!(agent.stop().await);

        assert_eq!(sent, expected);
        assert_eq!(crate::testing::heard(&mut output, &launched(), "exited").await, reports);
    }
}

#[tokio::test]
async fn an_exit_says_nothing_of_a_prompt_the_cli_never_answered() {
    let mut cli = open().await;
    let giving = cli.give(prompt("a"));
    cli.prompted("a").await;

    cli.agent.stop().await;

    assert_eq!(cli.until("exited").await, ["exited"]);
    waiting::task::for_signal("its sender to be let go", giving).await.unwrap().unwrap();
    assert_eq!(cli.agent.hand_off(&prompt("b")).await, Err(NotHandedOff::Gone));
}
