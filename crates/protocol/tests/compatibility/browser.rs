use protocol::attachment::MediaType;
use protocol::model::AskKey;
use protocol::worker::{
    Ask as _, AskReply, BrowserAnswer, BrowserElement, BrowserTabId, BrowserTool, BrowserToolName, FormField,
    PageImage, PageImageBytes, ScrollDirection, UseBrowser, WorkerAsk,
};

use super::keeps_its_form;

#[test]
fn a_call_of_the_browsers_tools_keeps_its_form() {
    let use_tool = |tool| UseBrowser { tool, key: None }.into_ask();
    let keyed = |tool| UseBrowser { tool, key: Some(AskKey::from("k")) }.into_ask();

    keeps_its_form(&use_tool(BrowserTool::TakeScreenshot), r#"{"method":"browser","tool":{"name":"take_screenshot"}}"#);
    keeps_its_form(&use_tool(BrowserTool::Tabs { switch: None }), r#"{"method":"browser","tool":{"name":"tabs"}}"#);
    keeps_its_form(
        &use_tool(BrowserTool::Tabs { switch: Some(BrowserTabId::new("T")) }),
        r#"{"method":"browser","tool":{"name":"tabs","switch":"T"}}"#,
    );
    keeps_its_form(
        &keyed(BrowserTool::Navigate { url: "https://example.com/".into() }),
        r#"{"method":"browser","tool":{"name":"navigate","url":"https://example.com/"},"key":"k"}"#,
    );
    keeps_its_form(
        &keyed(BrowserTool::NavigateBack),
        r#"{"method":"browser","tool":{"name":"navigate_back"},"key":"k"}"#,
    );
    keeps_its_form(
        &use_tool(BrowserTool::Snapshot { find: None }),
        r#"{"method":"browser","tool":{"name":"snapshot"}}"#,
    );
    keeps_its_form(
        &use_tool(BrowserTool::Snapshot { find: Some("search".into()) }),
        r#"{"method":"browser","tool":{"name":"snapshot","find":"search"}}"#,
    );
    keeps_its_form(
        &keyed(BrowserTool::Evaluate { function: "() => document.title".into() }),
        r#"{"method":"browser","tool":{"name":"evaluate","function":"() => document.title"},"key":"k"}"#,
    );
    let newer: WorkerAsk = serde_json::from_str(r#"{"method":"browser","tool":{"name":"drag","to":[1,2]}}"#).unwrap();
    assert_eq!(newer, use_tool(BrowserTool::Unknown), "a newer worker's tool reads as one the hub refuses");
    let unkeyed: WorkerAsk = serde_json::from_str(r#"{"method":"browser","tool":{"name":"navigate_back"}}"#).unwrap();
    assert_eq!(unkeyed, use_tool(BrowserTool::NavigateBack), "an older worker's call has no key");
}

#[test]
fn a_call_of_the_tools_that_act_keeps_its_form() {
    let keyed = |tool| UseBrowser { tool, key: Some(AskKey::from("k")) }.into_ask();
    let element = BrowserElement::new(12);
    keeps_its_form(
        &keyed(BrowserTool::Click { element }),
        r#"{"method":"browser","tool":{"name":"click","element":12},"key":"k"}"#,
    );
    keeps_its_form(
        &keyed(BrowserTool::Type { element, text: "usb c cable".into(), submit: true }),
        r#"{"method":"browser","tool":{"name":"type","element":12,"text":"usb c cable","submit":true},"key":"k"}"#,
    );
    keeps_its_form(
        &keyed(BrowserTool::Type { element, text: String::new(), submit: false }),
        r#"{"method":"browser","tool":{"name":"type","element":12,"text":""},"key":"k"}"#,
    );
    keeps_its_form(
        &keyed(BrowserTool::FillForm { fields: vec![FormField { element, value: "true".into() }] }),
        r#"{"method":"browser","tool":{"name":"fill_form","fields":[{"element":12,"value":"true"}]},"key":"k"}"#,
    );
    keeps_its_form(
        &keyed(BrowserTool::PressKey { key: "Control+a".into() }),
        r#"{"method":"browser","tool":{"name":"press_key","key":"Control+a"},"key":"k"}"#,
    );
    keeps_its_form(
        &keyed(BrowserTool::Scroll { direction: ScrollDirection::Down }),
        r#"{"method":"browser","tool":{"name":"scroll","direction":"down"},"key":"k"}"#,
    );
    let newer: WorkerAsk =
        serde_json::from_str(r#"{"method":"browser","tool":{"name":"scroll","direction":"forward"},"key":"k"}"#)
            .unwrap();
    assert_eq!(
        newer,
        keyed(BrowserTool::Scroll { direction: ScrollDirection::Unknown }),
        "a newer worker's direction reads as one the hub refuses"
    );
    keeps_its_form(
        &keyed(BrowserTool::HandleDialog { accept: true, prompt_text: Some("Ada".into()) }),
        r#"{"method":"browser","tool":{"name":"handle_dialog","accept":true,"prompt_text":"Ada"},"key":"k"}"#,
    );
    keeps_its_form(
        &keyed(BrowserTool::HandleDialog { accept: false, prompt_text: None }),
        r#"{"method":"browser","tool":{"name":"handle_dialog","accept":false},"key":"k"}"#,
    );
}

#[test]
fn what_the_browsers_tools_say_keeps_its_form() {
    let image = PageImage { media_type: MediaType::Png, data: PageImageBytes::new(b"png".to_vec()) };
    let summary = Some("Took a screenshot of example.com".to_string());
    let shown = BrowserAnswer { text: "shown".into(), image: Some(image), failed: false, summary };
    let refused = BrowserAnswer { summary: Some("Couldn't click".into()), ..BrowserAnswer::failed("covered") };

    keeps_its_form(&AskReply::Browser(BrowserAnswer::said("listed")), r#"{"result":"browser","text":"listed"}"#);
    keeps_its_form(
        &AskReply::Browser(shown),
        r#"{"result":"browser","text":"shown","image":{"media_type":"image/png","data":"cG5n"},"summary":"Took a screenshot of example.com"}"#,
    );
    keeps_its_form(
        &AskReply::Browser(BrowserAnswer::failed("off")),
        r#"{"result":"browser","text":"off","failed":true}"#,
    );
    keeps_its_form(
        &AskReply::Browser(refused),
        r#"{"result":"browser","text":"covered","failed":true,"summary":"Couldn't click"}"#,
    );
}

/// Which of the tools a call is of, or `None` for one of a newer worker's.
fn tool_of(call: &BrowserTool) -> Option<BrowserToolName> {
    Some(match call {
        BrowserTool::TakeScreenshot => BrowserToolName::TakeScreenshot,
        BrowserTool::Tabs { .. } => BrowserToolName::Tabs,
        BrowserTool::Navigate { .. } => BrowserToolName::Navigate,
        BrowserTool::NavigateBack => BrowserToolName::NavigateBack,
        BrowserTool::Snapshot { .. } => BrowserToolName::Snapshot,
        BrowserTool::Evaluate { .. } => BrowserToolName::Evaluate,
        BrowserTool::Click { .. } => BrowserToolName::Click,
        BrowserTool::Type { .. } => BrowserToolName::Type,
        BrowserTool::FillForm { .. } => BrowserToolName::FillForm,
        BrowserTool::PressKey { .. } => BrowserToolName::PressKey,
        BrowserTool::Scroll { .. } => BrowserToolName::Scroll,
        BrowserTool::HandleDialog { .. } => BrowserToolName::HandleDialog,
        BrowserTool::Unknown => return None,
    })
}

/// A client tells a call of each tool by the name the agent called, so each tool's name is the one its call is sent by.
#[test]
fn each_tools_name_is_the_one_its_call_is_sent_by() {
    let element = BrowserElement::new(1);
    let calls = [
        BrowserTool::Navigate { url: "https://example.com/".into() },
        BrowserTool::NavigateBack,
        BrowserTool::Snapshot { find: None },
        BrowserTool::Evaluate { function: "() => 1".into() },
        BrowserTool::TakeScreenshot,
        BrowserTool::Tabs { switch: None },
        BrowserTool::Click { element },
        BrowserTool::Type { element, text: String::new(), submit: false },
        BrowserTool::FillForm { fields: Vec::new() },
        BrowserTool::PressKey { key: "Enter".into() },
        BrowserTool::Scroll { direction: ScrollDirection::Down },
        BrowserTool::HandleDialog { accept: true, prompt_text: None },
    ];

    let sent: Vec<String> = calls.iter().map(|call| serde_json::to_value(call).unwrap()["name"].to_string()).collect();
    let named: Vec<String> =
        calls.iter().map(|call| format!("{:?}", tool_of(call).map(BrowserToolName::name))).collect();

    assert_eq!(calls.iter().filter_map(tool_of).collect::<Vec<_>>(), BrowserToolName::ALL, "every tool once");
    assert_eq!(named, sent.iter().map(|name| format!("Some({name})")).collect::<Vec<_>>());
    assert_eq!(tool_of(&BrowserTool::Unknown), None);
    assert_eq!(BrowserToolName::named("drag"), None, "a newer worker's tool");
}
