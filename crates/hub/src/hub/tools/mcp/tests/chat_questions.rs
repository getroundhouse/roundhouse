use protocol::worker::{ASK_QUESTION, WITHDRAW_QUESTION};
use serde_json::{Value, json};

use super::support::{Working, problem};
use super::{Reply, headers, questions, request, wire};

async fn ask(w: &Working, key: &str, args: &Value) -> Value {
    from_chat(w, key, ASK_QUESTION, args).await
}

async fn from_chat(w: &Working, key: &str, name: &str, args: &Value) -> Value {
    let mut caller = w.server.caller(&w.id, key);
    caller.from = w.from;
    caller.can_ask = true;
    let run = caller.from.run;
    let head = headers("tools/call", Some(name));
    let bytes = request("tools/call", &json!({"name":name,"arguments":args}));
    let Reply::Answer(answer) = wire::serve(&caller, &head, &bytes, Some(run)).await else { panic!() };
    answer.outcome.unwrap()
}

#[tokio::test]
async fn a_chat_question_is_answered_once_from_another_chat() {
    let w = Working::new().await;
    let args = json!({"questions":[
        {"text":"Where?","context":"Pick a branch.","options":[{"label":"main"},{"label":"release","recommended":true}]},
        {"text":"Why?"}
    ]});
    let asked = ask(&w, "ask", &args).await;
    assert_eq!(asked["isError"], false, "{asked}");
    let id = &asked["structuredContent"]["question_id"];
    assert!(id.is_string());
    assert_eq!(ask(&w, "ask", &args).await, asked);
    let chat = json!({"chat":w.chat});
    let before = w.success("get", "get_chat", &chat).await;
    let pending = before["waiting_on"].as_array().unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0]["question_id"], *id);
    assert_eq!(pending[0]["can_answer"], true);
    let own = from_chat(&w, "self", "get_chat", &chat).await;
    assert_eq!(own["structuredContent"]["waiting_on"][0]["can_answer"], false, "{own}");
    assert_eq!(pending[0]["questions"][0]["context"], "Pick a branch.");
    assert_eq!(pending[0]["questions"][0]["options"], args["questions"][0]["options"]);
    let reply =
        json!({"chat":w.chat,"question_id":id,"answers":[{"picked":["release"],"typed":"Today"},{"skip":true}]});
    let send = || w.success("reply", questions::ANSWER, &reply);
    let (first, again) = tokio::join!(send(), send());
    assert_eq!(first, again);
    assert_eq!(first, json!({"chat":w.chat,"question_id":id}));
    let [_, (told, _)] = &w.prompts(&w.id)[..] else { panic!("it's told once") };
    let json: Value = serde_json::from_str(told).unwrap();
    assert_eq!(
        json,
        json!({"from":"roundhouse","happened":"question_answered","answered_by":"roundhouse://chat/s",
        "question_id":id,"answers":[{"question":"Where?","picked":["release"],"typed":"Today"},{"question":"Why?","skip":true}]})
    );
    assert!(w.success("after", "get_chat", &chat).await.get("waiting_on").is_none());
    let withdraw = json!({"question_id":id,"why":"No longer needed."});
    problem(&from_chat(&w, "withdraw", WITHDRAW_QUESTION, &withdraw).await);
    let search = w.success("lookup", "search_transcript", &json!({"chat":w.chat,"query":"Today"})).await;
    assert_eq!(search["hits"][0]["from"], "agent", "{search}");
    assert_eq!(w.call("late", questions::ANSWER, &reply).await["isError"], true);
    assert_eq!(ask(&w, "ask", &args).await, asked);
}

#[tokio::test]
async fn withdrawing_a_group_requires_a_reason_and_never_sends_an_answer() {
    let w = Working::new().await;
    let args = json!({"questions":[{"text":"Where?"},{"text":"Why?"}]});
    let made = ask(&w, "ask", &args).await;
    let id = &made["structuredContent"]["question_id"];
    let withdraw = |key, args| from_chat(&w, key, WITHDRAW_QUESTION, args);
    for (i, invalid) in [
        json!({"question_id":id}),
        json!({"question_id":id,"why":"   "}),
        json!({"question_id":id,"why":"Done.","chat":w.chat}),
    ]
    .iter()
    .enumerate()
    {
        problem(&from_chat(&w, &format!("invalid-{i}"), WITHDRAW_QUESTION, invalid).await);
    }
    let chat = json!({"chat":w.chat});
    assert_eq!(w.success("pending", "get_chat", &chat).await["waiting_on"][0]["question_id"], *id);
    let args = json!({"question_id":id,"why":"I found the answer."});
    let result = withdraw("withdraw", &args).await;
    assert_eq!(result["structuredContent"], json!({"question_id":id,"withdrawn":true}), "{result}");
    assert_eq!(withdraw("withdraw", &args).await, result);
    problem(&withdraw("another", &args).await);
    assert!(w.success("after", "get_chat", &chat).await.get("waiting_on").is_none());
    let late = json!({"chat":w.chat,"question_id":id,"answers":[{"skip":true},{"skip":true}]});
    problem(&w.call("late", questions::ANSWER, &late).await);
    assert_eq!(w.prompts(&w.id).len(), 1);
}

#[tokio::test]
async fn bad_chat_questions_and_answers_never_create_a_prompt() {
    let w = Working::new().await;
    for (i, item) in [
        json!({"text":"Token?","typed":"secret"}),
        json!({"text":"Which?","extra":1}),
        json!({"text":"Which?","options":[]}),
        json!({"text":"Which?","options":[{"label":"A","recommended":true},{"label":"B","recommended":true}]}),
        json!({"text":"Which?","options":[{"label":"A","recommended":"yes"}]}),
    ]
    .iter()
    .enumerate()
    {
        let failed = ask(&w, &format!("bad-{i}"), &json!({"questions":[item]})).await;
        problem(&failed);
    }
    let made = ask(&w, "ask", &json!({"questions":[{"text":"Where?"}]})).await;
    let id = &made["structuredContent"]["question_id"];
    for (i, entry) in
        [json!({"skip":false}), json!({"skip":true,"typed":"both"}), json!({"picked":["none"]}), json!({"typed":" "})]
            .iter()
            .enumerate()
    {
        let reply = json!({"chat":w.chat,"question_id":id,"answers":[entry]});
        problem(&w.call(&format!("reply-{i}"), questions::ANSWER, &reply).await);
    }
    assert_eq!(w.server.hub.store.open_questions(&w.id).unwrap().len(), 1);
    assert_eq!(w.prompts(&w.id).len(), 1);
}

#[tokio::test]
async fn discovery_during_launch_does_not_authorize_a_call_from_the_wrong_run() {
    let server = super::Server::new();
    let hub = &server.hub;
    let caller = server.caller(&"s".into(), "list");
    let run = caller.from.run;
    let head = headers("tools/list", None);
    let bytes = request("tools/list", &json!({}));
    for verified in [None, Some(run)] {
        let request = protocol::worker::ForwardMcp {
            key: "list".into(),
            headers: head.clone(),
            question_run: verified,
            body: String::from_utf8(bytes.clone()).unwrap(),
            turn: None,
        };
        let response = wire::answer(hub, caller.chat.clone(), caller.from, request).await;
        let result = &response.body.unwrap()["result"];
        let tools = result["tools"].as_array().unwrap();
        let withdraw = tools.iter().find(|item| item["name"] == WITHDRAW_QUESTION);
        assert_eq!(withdraw.is_some(), verified.is_some());
        if let Some(withdraw) = withdraw {
            assert_eq!(withdraw["inputSchema"]["required"], json!(["question_id", "why"]));
        }
        let ask = tools.iter().find(|item| item["name"] == ASK_QUESTION);
        assert_eq!(ask.is_some(), verified.is_some());
        if let Some(ask) = ask {
            assert_eq!(ask["annotations"]["readOnlyHint"], false);
            assert_eq!(ask["outputSchema"]["required"], json!(["question_id"]));
            let question = &ask["inputSchema"]["properties"]["questions"]["items"]["properties"];
            assert_eq!(question["options"]["items"]["properties"]["recommended"]["type"], "boolean");
        }
    }
    for name in [ASK_QUESTION, WITHDRAW_QUESTION] {
        let head = headers("tools/call", Some(name));
        let bytes = request("tools/call", &json!({"name":name,"arguments":{}}));
        let other = protocol::model::RunId::new(run.get() + 1);
        for verified in [None, Some(other), Some(run)] {
            let Reply::Answer(answer) = wire::serve(&caller, &head, &bytes, verified).await else { panic!() };
            let refusal = problem(&answer.outcome.unwrap());
            assert_eq!(refusal["message"], protocol::worker::ASK_PARENT);
        }
    }
    assert!(hub.store.open_questions(&caller.chat.chat_id).unwrap().is_empty());
}

#[tokio::test]
async fn a_follow_gets_one_preview_and_a_draft_never_leaves_the_chat() {
    let w = Working::new().await;
    let chat = json!({"chat":w.chat});
    w.success("watch", "follow_chat", &chat).await;
    let args = json!({"questions":[{"text":"Where?"},{"text":"Why?"}]});
    let made = ask(&w, "ask", &args).await;
    let id = &made["structuredContent"]["question_id"];
    let hub = &w.server.hub;
    let key = id.as_str().unwrap().into();
    let answer =
        protocol::capability::asking::QuestionAnswer { picked: Vec::new(), typed: Some("Still thinking".into()) };
    hub.store.draft_question(&w.id, &key, &[answer], 1).unwrap();
    assert_eq!(ask(&w, "ask", &args).await, made);
    let read = w.success("see", "get_chat", &chat).await;
    assert!(!read.to_string().contains("Still thinking"));
    let told = w.prompts(&"s".into());
    let news: Vec<_> = told.iter().filter_map(|(_, from)| protocol::worker::reads::follow_prompt(from)).collect();
    assert_eq!(news.len(), 1, "{news:?}");
    assert_eq!(news[0]["question_id"], *id);
    assert_eq!(news[0]["first_question"], "Where?");
    assert_eq!(news[0]["question_count"], 2);
}
