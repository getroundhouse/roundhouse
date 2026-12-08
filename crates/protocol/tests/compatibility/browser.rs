use protocol::attachment::MediaType;
use protocol::worker::{
    Ask as _, AskReply, BrowserAnswer, BrowserTabId, BrowserTool, PageImage, PageImageBytes, UseBrowser, WorkerAsk,
};

use super::keeps_its_form;

#[test]
fn a_call_of_the_browsers_tools_keeps_its_form() {
    let use_tool = |tool| UseBrowser { tool }.into_ask();

    keeps_its_form(&use_tool(BrowserTool::TakeScreenshot), r#"{"method":"browser","tool":{"name":"take_screenshot"}}"#);
    keeps_its_form(&use_tool(BrowserTool::Tabs { switch: None }), r#"{"method":"browser","tool":{"name":"tabs"}}"#);
    keeps_its_form(
        &use_tool(BrowserTool::Tabs { switch: Some(BrowserTabId::new("T")) }),
        r#"{"method":"browser","tool":{"name":"tabs","switch":"T"}}"#,
    );
    let newer: WorkerAsk = serde_json::from_str(r#"{"method":"browser","tool":{"name":"click","at":[1,2]}}"#).unwrap();
    assert_eq!(newer, use_tool(BrowserTool::Unknown), "a newer worker's tool reads as one the hub refuses");
}

#[test]
fn what_the_browsers_tools_say_keeps_its_form() {
    let image = PageImage { media_type: MediaType::Png, data: PageImageBytes::new(b"png".to_vec()) };
    let shown = BrowserAnswer { text: "shown".into(), image: Some(image), failed: false };

    keeps_its_form(&AskReply::Browser(BrowserAnswer::said("listed")), r#"{"result":"browser","text":"listed"}"#);
    keeps_its_form(
        &AskReply::Browser(shown),
        r#"{"result":"browser","text":"shown","image":{"media_type":"image/png","data":"cG5n"}}"#,
    );
    keeps_its_form(
        &AskReply::Browser(BrowserAnswer::failed("off")),
        r#"{"result":"browser","text":"off","failed":true}"#,
    );
}
