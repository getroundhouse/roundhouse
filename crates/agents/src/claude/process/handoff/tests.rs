#![cfg(test)]
use protocol::capability::settings::{Effort, Speed};
use protocol::model::{AgentKind, ModelName};
use protocol::prompt::{ModelSelection, Prompt};
use protocol::worker::executions::Intent;
use serde_json::json;
use tokio::io::AsyncBufReadExt as _;

use super::puppet::{Cli, in_a_turn, launched, open, prompt, started, with};
use crate::{Handoff, NotHandedOff};

#[tokio::test]
async fn a_prompt_is_accepted_into_the_turn_it_starts_and_the_next_steers_it() {
    let (mut cli, first) = in_a_turn().await;

    let giving = cli.give(prompt("b"));
    let steer = cli.prompted("b").await;
    cli.lifecycle(&steer, "queued").await;
    giving.await.unwrap().unwrap();
    cli.lifecycle(&steer, "started").await;
    assert_eq!(cli.until("b accepted").await, ["b accepted"]);

    // The CLI says a turn's own prompt ended only after the turn's result.
    cli.lifecycle(&steer, "completed").await;
    cli.ends().await;
    cli.lifecycle(&first, "completed").await;
    assert_eq!(cli.until("idle, ready").await, ["turn ended: Success", "idle, ready"]);

    cli.give(prompt("c"));
    let next = cli.prompted("c").await;
    cli.takes(&next).await;
    assert_eq!(cli.until("c accepted").await, ["begin working, ready", "c accepted"]);
    cli.agent.stop().await;
}

#[tokio::test]
async fn a_prompt_can_settle_without_a_turn_start() {
    for (states, outcome) in [
        (&["queued", "cancelled"][..], "a blocked"),
        (&["queued", "discarded"], "a blocked"),
        (&["refused"], "a rejected: Claude Code wouldn't take the prompt"),
        (&["queued", "completed"], "a accepted"),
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
    let (mut cli, _) = in_a_turn().await;
    let mut separate = prompt("separate");
    separate.intent = Intent::SeparateTurn;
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
    cli.until("b accepted").await;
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
    assert_eq!(
        cli.until("a accepted").await,
        ["idle, ready, opus at Low", "begin working, ready, opus at Low", "a accepted"]
    );

    cli.give(with(ModelSelection { effort: Effort::Max, ..opus.clone() }, "b"));
    assert_eq!(cli.asked("apply_flag_settings", json!(null)).await["settings"]["effortLevel"], "max");
    cli.asked("get_settings", json!({"applied":{"effort":"max"}})).await;
    let steer = cli.prompted("b").await;
    cli.lifecycle(&steer, "started").await;
    assert_eq!(cli.until("b accepted").await, ["during working, ready, opus at Max", "b accepted"]);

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
    assert_eq!(cli.until("a accepted").await, ["begin working, ready", "a accepted"]);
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
    assert_eq!(said, ["begin working, ready", "a accepted", "turn ended: Success", "idle, ready"]);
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
