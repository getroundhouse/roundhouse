//! A chat whose agent used the hub's browser, each call shown by what it did, as the hub summed it up, and a screenshot
//! it took.

#![cfg(test)]

use client_core::fake_hub::World;
use client_core::fake_hub::events::{first_turn, replied, text, typed_call, typed_result, user_prompt};
use protocol::attachment::{Attachment, MediaType};
use protocol::capability::calls::output::McpContent;
use protocol::capability::calls::{Call, CallOutput};
use protocol::event::EventBody;
use protocol::model::{AttachmentId, SessionStatus};
use serde_json::{Value, json};

use super::pictures;
use super::worlds::sidebar;

/// The screenshot's line, which the screens open.
pub(crate) const SCREENSHOT: &str = "Took a screenshot of shop.example";

pub(crate) fn browser_calls() -> World {
    let mut world = World::default();
    let focus = sidebar(&mut world);
    let shot = pictures::shop_page();
    let size_bytes = u64::try_from(shot.len()).unwrap();
    let image = Attachment {
        id: AttachmentId::from("shot-1"),
        name: "image".to_string(),
        media_type: MediaType::Png,
        size_bytes,
    };
    world.attachments.insert(image.id.clone(), shot);
    world.chat(&focus, SessionStatus::Idle, calls(image));
    world
}

fn calls(image: Attachment) -> Vec<EventBody> {
    let reply = "Added the Braided USB-C cable, 2 m, at $12.99, the cheapest braided one with over a thousand reviews.";
    let mut events = vec![text("msg-1", "I'll search the shop in the browser, since its pages need JavaScript.")];
    for (n, (tool, input, said, failed)) in steps().into_iter().enumerate() {
        let id = format!("browser-{n}");
        let call = Call::Mcp { server: "browser".into(), tool: tool.into(), input };
        events.push(typed_call(&format!("msg-call-{n}"), &id, call));
        events.push(typed_result(&id, texts(&said), failed));
    }
    let shown = vec![
        McpContent::Text { text: SCREENSHOT.into() },
        McpContent::Text { text: "The chat's tab as it shows now: \"Cart\" at https://www.shop.example/cart.".into() },
        McpContent::Image { image },
    ];
    let screenshot = Call::Mcp { server: "browser".into(), tool: "take_screenshot".into(), input: json!({}) };
    events.extend([
        typed_call("msg-shot", "browser-shot", screenshot),
        typed_result("browser-shot", CallOutput::Mcp { content: shown, structured: None }, false),
        text("msg-2", reply),
        replied(reply, 48, 0.21),
    ]);
    first_turn(
        user_prompt("Find a braided USB-C cable under $15 on shop.example and add the best one to my cart."),
        events,
    )
}

fn texts(said: &[&str]) -> CallOutput {
    CallOutput::Mcp {
        content: said.iter().map(|text| McpContent::Text { text: (*text).into() }).collect(),
        structured: None,
    }
}

/// Each call with what the hub said: its summary first, then the rest, as the agent was given it. The last is from an
/// older hub, with no summary, so its line says what its input does.
fn steps() -> Vec<(&'static str, Value, Vec<&'static str>, bool)> {
    vec![
        (
            "navigate",
            json!({ "url": "https://www.shop.example/" }),
            vec!["Opened shop.example", "Loaded \"Shop\" at https://www.shop.example/.\n\nShop\n[Cables](/c/cables)"],
            false,
        ),
        (
            "type",
            json!({ "element": 2, "text": "braided usb c cable", "submit": true }),
            vec![
                "Typed braided usb c cable into Search and pressed Enter on shop.example",
                "Loaded \"Results for braided usb c cable\" at https://www.shop.example/s?k=braided+usb+c+cable.",
            ],
            false,
        ),
        (
            "snapshot",
            json!({ "find": "add to cart" }),
            vec![
                "Found 3 elements matching \"add to cart\" on shop.example",
                "[14] button \"Add to cart\"\n[22] button \"Add to cart\"\n[30] button \"Add to cart\"",
            ],
            false,
        ),
        (
            "click",
            json!({ "element": 14 }),
            vec![
                "Couldn't click Add to cart",
                "Element 14 is under div \"We use cookies\", which a click would reach instead.",
            ],
            true,
        ),
        (
            "click",
            json!({ "element": 31 }),
            vec!["Clicked Accept cookies on shop.example", "The page changed in place, and no new page loaded."],
            false,
        ),
        (
            "scroll",
            json!({ "direction": "down" }),
            vec![
                "Scrolled down on shop.example",
                "The page scrolled down by 900 pixels, and shows 900 to 1800 of its 4200.",
            ],
            false,
        ),
        (
            "click",
            json!({ "element": 14 }),
            vec!["Clicked Add to cart on shop.example", "Loaded \"Cart\" at https://www.shop.example/cart."],
            false,
        ),
        ("evaluate", json!({ "function": "() => document.title" }), vec!["The function returned:\n\n\"Cart\""], false),
    ]
}
