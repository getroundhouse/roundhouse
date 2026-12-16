//! Each agent's binding gives each scenario a script for its scripted model, which answers to the words here.

use std::time::Duration;

use protocol::capability::approvals::Asks;
use protocol::capability::calls::{Call, CallKind};
use protocol::event::{ContentBlock, EventBody, TurnOutcome};

use super::driver::INTERRUPTED;
use super::scenario::{BOTH, Check, SCRIPTED_ONLY, Scenario};
use super::trial::Trial;

/// Keep the individual tests nextest can select and the list the fixture recorder plays in step.
#[macro_export]
macro_rules! agent_contract_scenarios {
    ($cases:ident) => {
        $cases! {
            plain_turn => PLAIN_TURN,
            cancel_command => CANCEL_COMMAND,
            resume => RESUME,
            thinking => THINKING,
            plan_approved => PLAN_APPROVED,
        }
    };
}

macro_rules! list {
    ($($name:ident => $scenario:ident,)*) => {
        pub static ALL: &[&Scenario] = &[$(&$scenario,)*];
    };
}
agent_contract_scenarios!(list);

pub static PLAIN_TURN: Scenario = Scenario {
    name: "plain_turn",
    against: BOTH,
    plans: false,
    steps: |driver| {
        Box::pin(async move {
            driver.start().await?;
            driver
                .prompt(&format!("Run exactly `{ECHO}` in a shell, then say what it printed. Do nothing else."))
                .await?;
            driver.turn_ended().await
        })
    },
    checks: &[
        A_COMMAND_RAN,
        Check {
            name: "what it printed came back",
            check: |trial| {
                let printed = trial.results().iter().any(|text| text.contains(PRINTED));
                holds(printed, || format!("no tool result says {PRINTED}, of {:?}", trial.results()))
            },
        },
        THE_TURN_SUCCEEDED,
    ],
};

/// Its output isn't in its text, so a result that only quotes the command doesn't pass for what it printed.
pub const ECHO: &str = if cfg!(windows) {
    r#"powershell.exe -NoProfile -NonInteractive -Command "Write-Output ('hello-from-' + (6*7))""#
} else {
    "echo hello-from-$((6*7))"
};
pub const PRINTED: &str = "hello-from-42";

pub static CANCEL_COMMAND: Scenario = Scenario {
    name: "cancel_command",
    against: BOTH,
    plans: false,
    steps: |driver| {
        Box::pin(async move {
            driver.start().await?;
            driver.prompt(&format!("Run exactly `{SLOW}` in a shell. Do nothing else.")).await?;
            driver.made(STARTED).await?;
            driver
                .wait("the running command's call", |output| {
                    matches!(output,
                crate::AgentOutput::Event { body: EventBody::Assistant { blocks, .. }, .. }
                    if blocks.iter().any(|block| matches!(block, ContentBlock::Call { call: Call::Command(_), .. })))
                })
                .await?;
            driver.interrupt().await?;
            driver.turn_ended().await?;
            driver.mark(CANCELLED);
            driver.prompt(READY).await?;
            driver.turn_ended().await
        })
    },
    checks: &[
        A_COMMAND_RAN,
        Check {
            name: "the turn it ran in was cancelled, and the next succeeded",
            check: |trial| turns(trial, &[TurnOutcome::Cancelled, TurnOutcome::Success]),
        },
        Check {
            name: "the turn ended within 10 s of the interrupt",
            check: |trial| {
                let took = trial.between(INTERRUPTED, CANCELLED);
                holds(took.is_some_and(|took| took < Duration::from_secs(10)), || format!("it took {took:?}"))
            },
        },
    ],
};

pub const STARTED: &str = "started";
/// A command that makes `started` and then runs for 30 seconds. On Unix it sleeps in `perl` to avoid a plain `sleep`,
/// which a CLI can refuse, as Claude's does, telling the model to wait with a tool the CLI has for it.
pub const SLOW: &str = if cfg!(windows) {
    r#"powershell.exe -NoProfile -NonInteractive -Command "Set-Content started ok; Start-Sleep -Seconds 30""#
} else {
    "touch started && perl -e 'sleep 30'"
};
const CANCELLED: &str = "cancelled";
pub const READY: &str = "Reply with the single word: ready";

pub static RESUME: Scenario = Scenario {
    name: "resume",
    against: BOTH,
    plans: false,
    steps: |driver| {
        Box::pin(async move {
            driver.start().await?;
            driver.prompt(&format!("Remember this word for later: {WORD}. Reply only with: noted")).await?;
            driver.turn_ended().await?;
            driver.stop().await?;
            driver.resume().await?;
            driver.prompt(ASKED).await?;
            driver.turn_ended().await
        })
    },
    checks: &[
        Check {
            name: "both processes had the same conversation",
            check: |trial| {
                let conversations = trial.conversations();
                let same = conversations.len() >= 2
                    && conversations[0].is_some()
                    && conversations.windows(2).all(|pair| pair[0] == pair[1]);
                holds(same, || format!("their conversations were {conversations:?}"))
            },
        },
        Check {
            name: "the second process remembered what the first was told",
            check: |trial| {
                let said = trial.results_of_turns().last().copied().flatten().unwrap_or_default();
                holds(said.to_lowercase().contains(WORD), || format!("it said {said:?}"))
            },
        },
        Check {
            name: "both turns succeeded",
            check: |trial| turns(trial, &[TurnOutcome::Success, TurnOutcome::Success]),
        },
    ],
};

pub const WORD: &str = "pineapple";
pub const ASKED: &str = "What word did I ask you to remember? Reply with just the word.";

pub static THINKING: Scenario = Scenario {
    name: "thinking",
    against: SCRIPTED_ONLY,
    plans: false,
    steps: |driver| {
        Box::pin(async move {
            driver.start().await?;
            driver.prompt("Think, then answer.").await?;
            driver.turn_ended().await
        })
    },
    checks: &[
        Check {
            name: "the thinking was recorded",
            check: |trial| {
                let thought =
                    trial.blocks().any(|block| matches!(block, ContentBlock::Thinking { text } if text == THOUGHT));
                holds(thought, || "no thinking block says what the model thought".into())
            },
        },
        THE_TURN_SUCCEEDED,
    ],
};

pub const THOUGHT: &str = "Weighing it up.";

pub static PLAN_APPROVED: Scenario = Scenario {
    name: "plan_approved",
    against: BOTH,
    plans: true,
    steps: |driver| {
        Box::pin(async move {
            driver.start().await?;
            driver
                .prompt(&format!(
                    "Present exactly this plan for approval, without reading or \
                     running anything else: {PLAN} Once it's approved, reply with the single word: approved"
                ))
                .await?;
            driver.turn_ended().await
        })
    },
    checks: &[
        Check {
            name: "the agent asked for the plan to be approved",
            check: |trial| {
                let expected = PLAN.replace('`', "");
                let asked = asks_of(trial)
                    .any(|asks| matches!(asks, Asks::Plan { plan, .. } if plan.replace('`', "").contains(&expected)));
                holds(asked, || {
                    let plans: Vec<_> = asks_of(trial).map(|asks| format!("{asks:?}")).collect();
                    format!("no approval asked of the exact plan; requests: {plans:?}")
                })
            },
        },
        Check {
            name: "it left plan mode once approved",
            check: |trial| {
                let modes: Vec<_> = trial
                    .events()
                    .filter_map(|event| if let EventBody::AgentMode { mode } = event { Some(*mode) } else { None })
                    .collect();
                holds(modes.last().is_some_and(|mode| !mode.plan), || format!("its modes were {modes:?}"))
            },
        },
        THE_TURN_SUCCEEDED,
    ],
};

pub const PLAN: &str = "Add the line `Planned.` to README.md.";

const THE_TURN_SUCCEEDED: Check =
    Check { name: "the turn succeeded", check: |trial| turns(trial, &[TurnOutcome::Success]) };

const A_COMMAND_RAN: Check = Check {
    name: "a command ran",
    check: |trial| holds(!trial.calls(&CallKind::Command).is_empty(), || "no command call".into()),
};

fn holds(condition: bool, otherwise: impl FnOnce() -> String) -> Result<(), String> {
    if condition { Ok(()) } else { Err(otherwise()) }
}

fn turns(trial: &Trial, outcomes: &[TurnOutcome]) -> Result<(), String> {
    let ended = trial.outcomes();
    holds(ended == outcomes, || format!("the turns ended {ended:?}"))
}

fn asks_of(trial: &Trial) -> impl Iterator<Item = &Asks> {
    trial.events().filter_map(|event| {
        let EventBody::ApprovalRequested { request, .. } = event else { return None };
        Some(&request.asks)
    })
}
