use protocol::capability::approvals::Decision;
use protocol::capability::asking::PlanContext;
use protocol::capability::output::{RerouteLasts, RerouteReason, Rerouted};
use protocol::capability::settings::Settings;
use protocol::capability::{Control, Report};
use protocol::event::{EventBody, TokenUsage};
use protocol::model::limits::{A_WEEK, Amount, FIVE_HOURS, LimitId, Limits};
use protocol::model::{ContextUsage, ModelName, Seq};
use protocol::prompt::Prompt;
use serde_json::{Value, json};

use super::harness::Harness;
use super::script::{bodies, item, message, play, turn};
use crate::codex::claims::{claims, plan};
use crate::codex::usage::{gone_of, limits_of};
use crate::testing::Asking;
use crate::{AgentOutput, AgentProcess};

fn counts(input: u64, read: u64, write: u64, output: u64) -> Value {
    json!({"inputTokens":input,"cachedInputTokens":read,"cacheWriteInputTokens":write,
        "outputTokens":output,"reasoningOutputTokens":output / 2,"totalTokens":input + output})
}

fn update(id: &str, last: &Value, total: &Value) -> Value {
    json!({"method":"thread/tokenUsage/updated","params":{"threadId":"thread","turnId":id,
        "tokenUsage":{"last":last,"total":total,"modelContextWindow":258_400}}})
}

fn reroute(id: &str) -> Value {
    json!({"method":"model/rerouted","params":{"threadId":"thread","turnId":id,
        "fromModel":"gpt-6-luna","toModel":"gpt-6.2-sol","reason":"highRiskCyberActivity"}})
}

#[tokio::test]
async fn only_the_warning_paired_with_the_active_reroute_is_already_in_the_chat() {
    let fixed = "Your account was flagged for potentially high-risk cyber activity and this request was routed to \
                 gpt-5.2 as a fallback. To regain access to gpt-5.3-codex, apply for trusted access: \
                 https://chatgpt.com/cyber or learn more: https://developers.openai.com/codex/concepts/cyber-safety";
    let warning = |message: &str| json!({"method":"warning","params":{"threadId":"thread","message":message}});
    let other = "Your config has an unknown key.";
    let changed = format!("{fixed} More details here.");
    let output = play(vec![
        turn("thread", "root-turn", "inProgress"),
        reroute("stale"),
        warning(fixed),
        reroute("root-turn"),
        warning(other),
        json!({"method":"warning","params":{"message":fixed,"threadId":"thread","turnId":"old"}}),
        warning(&changed),
        warning(fixed),
        turn("thread", "root-turn", "completed"),
        turn("thread", "next", "inProgress"),
        warning(fixed),
        turn("thread", "next", "completed"),
    ])
    .await;
    let warnings: Vec<_> = bodies(&output)
        .into_iter()
        .filter_map(|body| {
            let EventBody::Notice { message, .. } = body else { return None };
            Some(message.as_str())
        })
        .collect();
    assert_eq!(warnings, [fixed, other, fixed, changed.as_str(), fixed]);
    assert!(output.iter().any(|out| matches!(out,
        AgentOutput::Event { body: EventBody::AgentOther { kind, .. }, raw: Some(raw), .. }
        if kind == "warning" && raw.contains(fixed)
    )));
    assert_eq!(output.iter().filter(|out| matches!(out, AgentOutput::Report(Report::Rerouted(_)))).count(), 1);
}

fn cards(output: &[AgentOutput]) -> Vec<(&[ModelName], Option<TokenUsage>)> {
    bodies(output)
        .into_iter()
        .filter_map(|body| {
            let EventBody::TurnEnded { models, tokens, .. } = body else { return None };
            Some((models.as_slice(), *tokens))
        })
        .collect()
}

#[tokio::test]
async fn the_newest_request_says_how_full_the_context_is_and_the_limits_are_a_report() {
    let first = counts(990, 400, 150, 10);
    let second = counts(1980, 410, 160, 20);
    let limits = json!({"method":"account/rateLimits/updated","params":{"rateLimits":{"limitId":"codex",
        "primary":{"usedPercent":67,"windowDurationMins":10_080,"resetsAt":1_795_406_516},"secondary":null,
        "credits":{"hasCredits":false,"unlimited":false,"balance":"0"}}}});
    let actions = vec![
        turn("thread", "root-turn", "inProgress"),
        update("root-turn", &first, &first),
        reroute("root-turn"),
        update("root-turn", &second, &counts(2970, 810, 310, 30)),
        limits,
        turn("thread", "root-turn", "completed"),
    ];

    let output = play(actions).await;
    let contexts: Vec<_> = output
        .iter()
        .filter_map(|out| {
            let AgentOutput::Report(Report::Context { context }) = out else { return None };
            Some(context)
        })
        .collect();
    let context = |used_tokens| ContextUsage {
        used_tokens,
        max_tokens: 258_400,
        model_tokens: None,
        max_set_by: None,
        parts: Vec::new(),
    };
    assert_eq!(contexts, [&context(1000), &context(2000)], "what the newest request held, not the thread's total");
    let models = [ModelName::named("gpt-6-luna"), ModelName::named("gpt-6.2-sol")];
    let tokens = TokenUsage { input_tokens: 1850, output_tokens: 30, cache_read_tokens: 810, cache_write_tokens: 310 };
    assert_eq!(cards(&output), [(models.as_slice(), Some(tokens))]);
    assert!(claims().turns.tokens.is_some());
    assert!(claims().output.rerouting.is_some());
    let routed = Rerouted {
        from: models[0].clone(),
        to: models[1].clone(),
        after_models: 1,
        why: RerouteReason::Safety,
        lasts: RerouteLasts::Turn,
    };
    assert!(output.iter().any(|out| matches!(out, AgentOutput::Report(Report::Rerouted(r)) if *r == routed)));
    let week = crate::limits::of_the_account(A_WEEK, 67, Some(1_795_406_516_000)).unwrap();
    let limits = output.iter().filter_map(|out| {
        let AgentOutput::Report(Report::AccountLimits { limits, complete, gone }) = out else { return None };
        Some((limits.clone(), *complete, gone.clone()))
    });
    let credits: LimitId = "credits".into();
    assert_eq!(limits.collect::<Vec<_>>(), [(vec![week], false, vec![credits])], "outside the log");
    assert!(!bodies(&output).iter().any(|body| matches!(body, EventBody::AgentLimits { .. })));
    assert!(
        !bodies(&output)
            .iter()
            .any(|body| matches!(body, EventBody::AgentOther { kind, .. } if kind != "test/request"))
    );
}

#[tokio::test]
async fn the_card_counts_only_this_turn_even_after_resume_and_compaction() {
    let first = counts(100, 40, 15, 10);
    let prior = counts(500, 200, 75, 50);
    let next = counts(600, 240, 90, 60);
    let late = counts(700, 280, 105, 70);
    let compact = json!({"type":"contextCompaction","id":"compact"});
    let mut estimate = counts(0, 0, 0, 0);
    estimate["totalTokens"] = json!(10_572);
    let output = play(vec![
        turn("thread", "root-turn", "inProgress"),
        update("old", &first, &prior),
        reroute("root-turn"),
        update("root-turn", &first, &next),
        update("root-turn", &first, &next),
        turn("thread", "root-turn", "completed"),
        update("root-turn", &first, &late),
        turn("thread", "next", "inProgress"),
        item("thread", "next", compact.clone(), false),
        update("next", &first, &late),
        update("next", &estimate, &late),
        item("thread", "next", compact, true),
        reroute("root-turn"),
        update("next", &first, &counts(800, 320, 120, 80)),
        turn("thread", "next", "completed"),
        turn("thread", "last", "inProgress"),
        message("thread", "last", "No counts"),
        turn("thread", "last", "completed"),
    ])
    .await;

    let tokens = TokenUsage { input_tokens: 45, output_tokens: 10, cache_read_tokens: 40, cache_write_tokens: 15 };
    let original = [ModelName::named("gpt-6-luna")];
    let routed = [ModelName::named("gpt-6.2-sol")];
    assert_eq!(
        cards(&output),
        [(routed.as_slice(), Some(tokens)), (original.as_slice(), Some(tokens)), (original.as_slice(), None),]
    );
}

#[tokio::test]
async fn the_card_keeps_the_plan_and_the_work_even_when_the_model_changes_while_planning() {
    let taken = |id| item("thread", id, json!({"type":"userMessage"}), true);
    let first = json!({"inputTokens":100,"cachedInputTokens":20,"outputTokens":10,"totalTokens":110});
    let mut h = Harness::new(&json!([
        {"on":"turn/start","at":1,"actions":[
            {"result":{"turn":{"id":"plan"}}}, turn("thread","plan","inProgress"), taken("plan")
        ]},
        {"on":"turn/steer","actions":[
            {"result":{"turnId":"plan"}}, taken("plan"),
            item("thread","plan",json!({"type":"plan","id":"plan-item","text":"Make the change"}),true),
            update("plan",&first,&first), turn("thread","plan","completed")
        ]},
        {"on":"turn/start","at":2,"actions":[
            {"result":{"turn":{"id":"work"}}}, turn("thread","work","inProgress"), taken("work"),
            update("work",&counts(300,90,50,30),&counts(400,110,50,40)),
            {"method":"model/rerouted","params":{"threadId":"thread","turnId":"work",
                "fromModel":"gpt-6.2-sol","toModel":"gpt-6-luna","reason":"highRiskCyberActivity"}},
            message("thread","work","Done"),
            turn("thread","work","completed")
        ]}
    ]));
    let agent = h.started().await;
    agent.control(&Control::Change(Settings { mode: Some(plan()), ..Settings::default() })).await.unwrap();
    agent.prompt(Seq::FIRST, &Prompt::new("Plan")).await.unwrap();
    let model = ModelName::named("gpt-6.2-sol");
    agent.control(&Control::Change(Settings { model: Some(model.clone()), ..Settings::default() })).await.unwrap();
    agent.prompt(Seq::new(2), &Prompt::new("Include tests")).await.unwrap();
    let approval = loop {
        if let AgentOutput::Event { body: EventBody::ApprovalRequested { approval_id, .. }, .. } = h.next().await {
            break approval_id;
        }
    };
    let decision = Decision::ApprovePlan { context: PlanContext::Kept };
    agent.control(&Control::Decide { approval, decision }).await.unwrap();
    let mut positions = Vec::new();
    let (models, tokens) = loop {
        let next = h.next().await;
        if let AgentOutput::Report(Report::Rerouted(route)) = &next {
            positions.push(route.after_models);
        }
        if let AgentOutput::Event { body: EventBody::TurnEnded { models, tokens, .. }, .. } = next {
            break (models, tokens);
        }
    };
    agent.stop().await;
    assert_eq!(positions, [2], "both the plan and the work had replies before the return to Luna");
    assert_eq!(models, [ModelName::named("gpt-6-luna"), model]);
    let total = TokenUsage { input_tokens: 240, output_tokens: 40, cache_read_tokens: 110, cache_write_tokens: 50 };
    assert_eq!(tokens, Some(total));
}

fn window(minutes: u64, used: u64) -> Value {
    json!({"usedPercent": used, "windowDurationMins": minutes, "resetsAt": 10})
}

#[test]
fn an_accounts_credits_are_a_balance_after_its_windows_in_the_clis_own_words() {
    let said = |credits: Value| {
        let snapshot = json!({"limitId": "codex", "primary": window(10080, 5), "credits": credits});
        let limits = limits_of(&snapshot);
        assert_eq!(limits[0].window_minutes, Some(10080), "the window first");
        limits.get(1).map(|limit| (limit.id.to_string(), limit.label.clone(), limit.amount.clone()))
    };
    let balance = |left: &str| {
        let amount = Amount::Balance { left: left.to_string(), used_percent: None };
        Some(("credits".to_string(), Some("Credits".to_string()), amount))
    };

    let some = json!({"hasCredits": true, "unlimited": false, "balance": "1249.5000000000"});
    assert_eq!(said(some), balance("1,250"), "rounded, as the CLI's own interface says it");
    assert_eq!(said(json!({"hasCredits": true, "unlimited": false, "balance": "0"})), balance("0"));
    assert_eq!(said(json!({"hasCredits": true, "unlimited": true, "balance": null})), balance("Unlimited"));
    assert_eq!(said(json!({"hasCredits": false, "unlimited": false, "balance": "40"})), None, "an account with none");
    assert_eq!(said(json!({"hasCredits": true, "unlimited": false, "balance": null})), None, "a balance not said");
    assert_eq!(said(json!({"hasCredits": true, "unlimited": false, "balance": "soon"})), None);
    assert_eq!(said(Value::Null), None, "as under a connected plan, which says nothing");
    let spent = limits_of(&json!({"limitId": "codex", "credits": {"hasCredits": true, "balance": "0"}}));
    assert!(Limits(&spent).used_up(0).next().is_none(), "a balance at none isn't taken to stop the account");
}

#[test]
fn credits_have_gone_only_once_the_account_is_said_to_have_none() {
    let gone = |credits: Value| gone_of(&json!({"limitId": "codex", "primary": window(10080, 5), "credits": credits}));
    let credits: LimitId = "credits".into();

    assert_eq!(gone(json!({"hasCredits": false, "unlimited": false, "balance": "0"})), [credits], "the balance's ID");
    assert_eq!(gone(json!({"hasCredits": true, "unlimited": false, "balance": "40"})), []);
    assert_eq!(gone(json!({"hasCredits": true, "unlimited": false, "balance": null})), [], "a balance not said");
    assert_eq!(gone(Value::Null), [], "an update that says nothing of credits");
    let a_models = json!({"limitId": "gpt-6", "credits": {"hasCredits": false}});
    assert_eq!(gone_of(&a_models), [], "a model's own limit says nothing of the account's");
}

#[test]
fn only_the_windows_of_the_limit_on_every_model_are_named() {
    let both = json!({"limitId":"codex","primary":window(10_080, 40),"secondary":window(300, 150)});
    let named: Vec<_> = limits_of(&both).iter().map(|limit| (limit.window_minutes, limit.left_percent())).collect();
    assert_eq!(named, [(Some(FIVE_HOURS), Some(0)), (Some(A_WEEK), Some(60))], "shortest first, at most all");

    assert!(limits_of(&json!({"limitId":"codex","primary":window(60, 5)})).is_empty(), "a window with no name");
    assert!(limits_of(&json!({"limitId":"gpt-6","primary":window(300, 5)})).is_empty(), "a model's own limit");
    assert_eq!(limits_of(&json!({"primary":window(300, 5)})).len(), 1, "an update that leaves out its ID");
}
