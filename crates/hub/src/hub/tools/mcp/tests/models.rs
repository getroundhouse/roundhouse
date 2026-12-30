use protocol::capability::Claimed;
use protocol::capability::settings::{Effort, ModelCatalog, ModelOffer, Speed, SpeedInfo};
use protocol::client::chat_controls::ChatControlState;
use protocol::fixtures::offer;
use protocol::link::Link;
use protocol::model::{AgentKind, ModelName};
use protocol::model_scale::{ModelChoice, ModelSpeed, ScaleLevel, ScaleLevelId};
use protocol::prompt::SelectionOrigin;
use serde_json::{Value, json};

use super::reads::read;
use super::{Server, body, said};
use crate::hub::stand_in_workers::{Asked, TIMEOUT, hub_set_up_with_stand_in_workers, hub_with_stand_in_workers};
use crate::hub::tests::{described, hub_offering};
use crate::hub::{AgentOffer, Hub};
use crate::store::tests::control_state;

fn server(offered: Vec<ModelOffer>) -> Server {
    let dir = tempfile::tempdir().unwrap();
    let mut agent = described();
    agent.capabilities.settings.speed = Some(Claimed {});
    let hub =
        hub_offering(dir.path(), vec![AgentOffer::static_models(agent, ModelCatalog { offered, default_model: None })]);
    let mut w = hub.store.get_workspace(&"w".into()).unwrap();
    w.path = Some("/ws".into());
    hub.store.seed_update_workspace(&w).unwrap();
    Server::on(hub, dir)
}

fn choice(name: ModelName) -> ModelChoice {
    ModelChoice { agent: AgentKind::Claude, model: name, effort: Effort::High }
}

fn custom(server: &Server, choices: Vec<ModelChoice>) {
    let store = &server.hub.store;
    let mut prefs = store.model_preferences().unwrap();
    prefs.custom = true;
    prefs.start_level_id = ScaleLevelId(42);
    prefs.levels = vec![
        ScaleLevel { id: ScaleLevelId(1), choices: vec![choice(ModelName::named("missing"))] },
        ScaleLevel { id: prefs.start_level_id, choices },
    ];
    prefs.speeds = vec![ModelSpeed { agent: AgentKind::Claude, model: ModelName::named("opus"), speed: Speed::Fast }];
    store.save_model_preferences(prefs, None, || Ok(())).unwrap().unwrap();
}

async fn start(server: &Server, args: Value) -> ChatControlState {
    let answer = Box::pin(read(server, "start_chat", &args)).await;
    let Link::Chat(id) = answer["chat"].as_str().unwrap().parse().unwrap() else { panic!("chat link") };
    assert_eq!(answer, json!({"chat":answer["chat"],"following":false}));
    control_state(&server.hub.store, &id)
}

#[tokio::test]
async fn positions_and_the_configured_default_use_the_same_priority_and_speed_as_the_preview() {
    let mut opus = offer("opus", "Opus", &[Effort::High], Effort::High);
    opus.speeds.push(Speed::Fast);
    opus.speed_info = Some(SpeedInfo {
        order: vec![Speed::Standard, Speed::Fast, Speed::from("express".to_owned())],
        labels: Vec::new(),
    });
    let server = server(vec![opus, offer("other", "Other", &[Effort::High], Effort::High)]);
    custom(&server, ["gone", "opus", "other"].map(|m| choice(ModelName::named(m))).to_vec());
    let scale = read(&server, "get_model_scale", &json!({"workspace":"roundhouse://workspace/w"})).await;
    assert_eq!(scale["default_level"], 2);
    assert_eq!(scale["levels"][0]["resolved"], Value::Null);
    let second = &scale["levels"][1];
    assert_eq!(second["level"], 2);
    assert_eq!(second["choices"][0]["available"], false);
    assert_eq!(second["resolved"]["selection_id"], "claude/opus/high/fast");
    for args in [
        json!({"prompt":"Use the default"}),
        json!({"prompt":"Use level two","model_scale_level":second["level"],"speed":"express"}),
    ] {
        let chat = start(&server, args).await;
        assert_eq!(chat.agent.selection.model.as_str(), "opus");
        assert_eq!(chat.agent.selection.effort, Effort::High);
        assert_eq!(chat.agent.selection.speed, Speed::Fast);
        let composer = &chat.composer;
        assert_eq!(composer.origin, SelectionOrigin::Level(ScaleLevelId(42)));
        assert_eq!(composer.selection, chat.agent.selection);
    }
    let chat = start(&server, json!({"prompt":"Slow down","speed":"standard"})).await;
    assert_eq!(chat.agent.selection.speed, Speed::Standard);
    let id = &second["choices"][2]["selection_id"];
    let chat = start(&server, json!({"prompt":"Pick another","selection_id":id})).await;
    assert_eq!(chat.agent.selection.model.as_str(), "other");
    assert_eq!(chat.composer.origin, SelectionOrigin::Manual);
}

#[tokio::test]
async fn an_alias_and_its_pin_can_both_start_and_a_model_needing_no_effort_has_a_selection() {
    let mut alias = offer("opus", "Opus 5", &[Effort::High], Effort::High);
    alias.resolved_model = Some(ModelName::named("vendor/opus%2F5"));
    let second = ModelOffer { model: ModelName::named("another"), ..alias.clone() };
    let mut plain = offer("plain", "Plain", &[], Effort::Unset);
    plain.default_effort = None;
    let server = server(vec![alias, second, plain]);
    let catalog = read(&server, "get_model_catalog", &json!({"agent":"claude"})).await;
    assert_eq!(catalog["unavailable_agents"], json!([]));
    let models = catalog["models"].as_array().unwrap();
    assert_eq!(models.len(), 4);
    assert_eq!(models[0]["resolves_to"], models[1]["model"]);
    assert_eq!(models[0]["label"], "Opus");
    assert_eq!(models[1]["label"], "Opus 5");
    assert_eq!(models[1]["selections"][0]["selection_id"], "claude/vendor%2Fopus%252F5/high/standard");
    assert_eq!(models[3]["efforts"], json!([]));
    for model in models {
        let id = &model["selections"][0]["selection_id"];
        let chat = start(&server, json!({"prompt":"Check it","selection_id":id})).await;
        assert_eq!(chat.agent.selection.model.as_str(), model["model"]);
        assert_eq!(chat.agent.selection.effort == Effort::Unset, chat.agent.selection.model.as_str() == "plain");
    }
}

#[tokio::test]
async fn neither_start_accepts_mixed_old_or_unavailable_choices_or_drops_to_another_level() {
    let server = server(vec![offer("sonnet", "Sonnet", &[Effort::High], Effort::High)]);
    for name in ["start_chat", "start_workspace"] {
        for mut args in [
            json!({}),
            json!({"level":1}),
            json!({"model_scale_level":4}),
            json!({"model_scale_level":6}),
            json!({"model_scale_level":0}),
            json!({"model_scale_level":1.5}),
            json!({"model_scale_level":1,"speed":null}),
            json!({"model_scale_level":1,"speed":" "}),
            json!({"speed":"unknown"}),
            json!({"model_scale_level":1,"selection_id":"claude/sonnet/high/standard"}),
            json!({"selection_id":"claude/sonnet/high/standard","speed":"fast"}),
            json!({"selection_id":"claude/sonnet/high"}),
            json!({"selection_id":"claude/sonnet/high/fast"}),
            json!({"selection_id":"claude/sonnet/low/standard"}),
            json!({"selection_id":"claude/hidden/high/standard"}),
            json!({"agent":"claude"}),
            json!({"model":"sonnet"}),
            json!({"effort":"high"}),
        ] {
            args["prompt"] = json!("Check it");
            let call = body("tools/call", &json!({"name":name,"arguments":args}));
            let reply = server.forward(&crate::hub::new_id(), said(), &call).await;
            assert_eq!(reply["result"]["isError"], true, "{name} {args} {reply}");
        }
    }
    assert_eq!(server.hub.store.chats(&"w".into()).unwrap().len(), 1);
    assert_eq!(server.hub.store.list_workspaces(true).unwrap().len(), 1);
    assert!(server.hub.store.open_follows(&"s".into()).unwrap().is_empty());
}

async fn delivered(server: &Server, asked: &Asked, receipt: &Value) -> ChatControlState {
    let Link::Workspace(id) = receipt["workspace"].as_str().unwrap().parse().unwrap() else { panic!("workspace link") };
    waiting::task::until_ok(TIMEOUT, || {
        let chat = server.hub.store.chats(&id).unwrap().pop().ok_or("no chat")?;
        (!asked.prompts_given(&chat.id).is_empty())
            .then(|| control_state(&server.hub.store, &chat.id))
            .ok_or("no prompt")
    })
    .await
}

#[tokio::test]
async fn three_parallel_level_starts_choose_independently_and_leave_the_callers_model_alone() {
    let dir = tempfile::tempdir().unwrap();
    let mut codex = described();
    codex.kind = AgentKind::Codex;
    let astra = offer("gpt-6.3-astra", "Astra", &[Effort::Medium, Effort::High], Effort::High);
    let models = ModelCatalog { offered: vec![astra], default_model: None };
    let offers_codex = |hub: &mut Hub| hub.agents.push(AgentOffer::static_models(codex, models));
    let (hub, asked) = hub_set_up_with_stand_in_workers(dir.path(), offers_codex);
    let server = Server::on(hub, dir);
    let caller = || server.hub.store.chat_selection(&"s".into()).unwrap();
    let before = caller();
    assert_eq!(before.agent, AgentKind::Claude);
    let delegate =
        async |prompt: &str| read(&server, "start_workspace", &json!({"prompt":prompt,"model_scale_level":3})).await;
    let (a, b, c) = tokio::join!(delegate("Importer"), delegate("Exporter"), delegate("Migration"));
    let mut ids = std::collections::HashSet::new();
    for receipt in [a, b, c] {
        assert!(ids.insert(receipt["workspace"].clone()));
        let chat = delivered(&server, &asked, &receipt).await;
        assert_eq!(chat.agent.selection.agent, AgentKind::Codex);
        assert_eq!(chat.agent.selection.model.as_str(), "gpt-6.3-astra");
        assert_eq!(chat.agent.selection.effort, Effort::Medium);
    }
    let default = read(&server, "start_workspace", &json!({"prompt":"Review"})).await;
    let review = delivered(&server, &asked, &default).await;
    assert_eq!(review.agent.selection.agent, AgentKind::Codex);
    assert_eq!(review.agent.selection.effort, Effort::High);
    assert_eq!(caller(), before);
}

#[tokio::test]
async fn a_workspace_uses_the_configured_level_and_retries_keep_its_receipt_after_a_change() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let server = Server::on(hub, dir);
    custom(&server, vec![ModelChoice { effort: Effort::Low, ..choice(ModelName::named("sonnet")) }]);
    let call = body("tools/call", &json!({"name":"start_workspace","arguments":{"prompt":"Fix it"}}));
    let first = server.forward("same", said(), &call).await;
    let receipt = &first["result"]["structuredContent"];
    assert_eq!(first["result"]["isError"], false, "{first}");
    assert_eq!(receipt.as_object().unwrap().len(), 3);
    custom(&server, vec![choice(ModelName::named("gone"))]);
    assert_eq!(server.forward("same", said(), &call).await, first);
    let chat = delivered(&server, &asked, receipt).await;
    assert_eq!(chat.agent.selection.effort, Effort::Low);
    assert_eq!(chat.composer.origin, SelectionOrigin::Level(ScaleLevelId(42)));
}

#[tokio::test]
async fn a_provider_override_selects_from_that_machine_before_creating_the_workspace() {
    use protocol::model::ModelListKey;
    let dir = tempfile::tempdir().unwrap();
    let asks_each_machine = |hub: &mut Hub| {
        let agent = &mut hub.agents[0];
        agent.models = crate::hub::ModelSource::Discoverable { direct: None };
        agent.description.capabilities.settings.speed = Some(Claimed {});
    };
    let (hub, asked) = hub_set_up_with_stand_in_workers(dir.path(), asks_each_machine);
    asked.offer_second(&hub);
    hub.publish_providers().await;
    for (provider, name) in [("local", "sonnet"), ("second", "opus")] {
        let key = ModelListKey::Preflight {
            agent: AgentKind::Claude,
            provider: provider.into(),
            account: None,
            cli_version: None,
        };
        let mut model = offer(name, name, &[Effort::Low, Effort::Medium], Effort::Low);
        model.speeds = vec![Speed::Fast];
        hub.model_list_answered(&key, ModelCatalog { offered: vec![model], default_model: None }).await;
    }
    let server = Server::on(hub, dir);
    let local = read(&server, "get_model_scale", &json!({})).await;
    assert_eq!(local["levels"][2]["resolved"], Value::Null);
    let remote = read(&server, "get_model_scale", &json!({"provider":"second"})).await;
    assert_eq!(remote["levels"][2]["resolved"]["model"], "opus");
    let args = json!({
        "prompt":"Fix it", "provider":"second", "model_scale_level":remote["levels"][2]["level"], "speed":"fast"
    });
    let receipt = &read(&server, "start_workspace", &args).await;
    let chat = delivered(&server, &asked, receipt).await;
    assert_eq!(chat.agent.selection.model.as_str(), "opus");
    assert_eq!(chat.agent.selection.effort, Effort::Medium);
    assert_eq!(chat.agent.selection.speed, Speed::Fast);
    let here = json!({"workspace":receipt["workspace"]});
    let catalog = read(&server, "get_model_catalog", &here).await;
    assert_eq!(catalog["models"][0]["model"], "opus");
    let next = start(&server, json!({"workspace":receipt["workspace"],"model_scale_level":3,"prompt":"Review"})).await;
    assert_eq!(next.agent.selection.model, chat.agent.selection.model);
}

#[tokio::test]
async fn a_page_can_split_a_level_without_losing_the_preview_or_any_choices() {
    let names: Vec<_> = (0..180).map(|i| ModelName::try_from(format!("model-{i}")).unwrap()).collect();
    let offered = names
        .iter()
        .cloned()
        .map(|model| ModelOffer { model, ..offer("example", "Example", &[Effort::High], Effort::High) })
        .collect();
    let server = server(offered);
    let mut entries: Vec<_> =
        names.iter().map(|name| choice(ModelName::try_from(format!("missing-{}", name.as_str())).unwrap())).collect();
    entries.push(choice(names[0].clone()));
    custom(&server, entries.clone());
    for name in ["get_model_catalog", "get_model_scale"] {
        let mut args = json!({});
        let mut seen = Vec::new();
        loop {
            let page = read(&server, name, &args).await;
            if name == "get_model_scale" {
                for level in page["levels"].as_array().unwrap().iter().filter(|l| l["level"] == 2) {
                    assert_eq!(level["resolved"]["model"], "model-0");
                    seen.extend(level["choices"].as_array().unwrap().iter().map(|c| c["model"].clone()));
                }
            } else {
                seen.extend(page["models"].as_array().unwrap().iter().map(|c| c["model"].clone()));
            }
            let Some(after) = page.get("after") else { break };
            assert!(after.as_u64().unwrap() > args["after"].as_u64().unwrap_or_default());
            args["after"] = after.clone();
        }
        assert!(args.get("after").is_some());
        let expected = if name == "get_model_scale" {
            json!(entries.iter().map(|c| &c.model).collect::<Vec<_>>())
        } else {
            json!(names)
        };
        assert_eq!(Value::Array(seen), expected);
    }
}

#[tokio::test]
async fn unconfigured_and_checking_agents_are_omitted_from_mcp_catalog_and_scale() {
    let dir = tempfile::tempdir().unwrap();
    let claude = described();
    let mut codex = described();
    codex.kind = AgentKind::Codex;
    let mut antigravity = described();
    antigravity.kind = AgentKind::Antigravity;
    let offered = vec![offer("opus", "Opus", &[Effort::High], Effort::High)];
    let hub = hub_offering(
        dir.path(),
        vec![
            AgentOffer::static_models(claude, ModelCatalog { offered, default_model: None }),
            AgentOffer::discoverable(codex, None),
            AgentOffer::discoverable(antigravity, None),
        ],
    );
    // Mark Codex explicitly signed out on local; leave Antigravity Checking.
    let key = protocol::model::ModelListKey::Preflight {
        agent: AgentKind::Codex,
        provider: "local".into(),
        account: None,
        cli_version: None,
    };
    hub.model_list_not_signed_in(&key).await;
    let mut w = hub.store.get_workspace(&"w".into()).unwrap();
    w.path = Some("/ws".into());
    hub.store.seed_update_workspace(&w).unwrap();
    let server = Server::on(hub, dir);

    let catalog = read(&server, "get_model_catalog", &json!({})).await;
    assert_eq!(catalog["unavailable_agents"], json!([]));
    let agents: Vec<_> = catalog["models"].as_array().unwrap().iter().map(|m| m["agent"].as_str().unwrap()).collect();
    assert_eq!(agents, ["claude"]);

    let codex_only = read(&server, "get_model_catalog", &json!({"agent": "codex"})).await;
    assert_eq!(codex_only["models"], json!([]));
    assert_eq!(codex_only["unavailable_agents"], json!([]));

    let scale = read(&server, "get_model_scale", &json!({})).await;
    for level in scale["levels"].as_array().unwrap() {
        for choice in level["choices"].as_array().unwrap() {
            assert_eq!(choice["agent"], "claude", "unconfigured agents must not appear in scale: {scale}");
        }
    }
}
