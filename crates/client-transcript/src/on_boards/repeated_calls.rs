//! Consecutive calls in a chat, with a different tool on either side.
use ::transcript::calls::repeated::MIN_CALLS;
use gpui_kit::assets::IconName;
use gpui_kit::component::v_flex;
use gpui_kit::{AnyElement, App, Div, IntoElement as _, ParentElement as _, Styled as _, Window};
use look::on_boards::Undecided;
use look::{ChipKind, ChipSize, Space, Type, Typeset as _};
use protocol::find::Needle;
use protocol::model::Seq;

use crate::find::{FindLook, Marks, Part, Spot, marked};
use crate::item_key::ItemKey;
use crate::reveal::Reveal;
use crate::rows::repeated::Header;
use crate::rows::{block, expanded_rows, failed_line};
use crate::{call_line, in_column};

#[derive(Clone, Copy)]
pub enum RepeatedCalls {
    Two,
    Three,
    Many,
    Mixed,
    Failed,
    Open,
    Found,
}

pub fn repeated_calls(sample: RepeatedCalls) -> Undecided {
    Undecided::new(move |window, cx| {
        let open = matches!(sample, RepeatedCalls::Open | RepeatedCalls::Found);
        let mut chat = v_flex().typeset(Type::Body, window).gap(Space::Small);
        let calls = examples(sample);
        for group in calls.chunk_by(|a, b| a.error.is_none() && b.error.is_none() && a.tool == b.tool) {
            let rows = || group.iter().map(|call| call.row(window, cx));
            if group.len() < MIN_CALLS as usize {
                chat = chat.children(rows());
                continue;
            }
            chat = chat.child(group[0].header(group.len(), open, window, cx));
            if open {
                chat = chat.child(expanded_rows(window, cx).children(rows()));
            }
        }
        in_column(chat).into_any_element()
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Run,
    Read,
    Mcp { server: &'static str, name: &'static str },
}

struct Call {
    tool: Tool,
    index: usize,
    error: Option<&'static str>,
    found: bool,
}

impl Call {
    fn new(tool: Tool, index: usize) -> Self {
        Self { tool, index, error: None, found: false }
    }

    fn header(&self, count: usize, open: bool, window: &Window, cx: &App) -> AnyElement {
        let (icon, name, server) = match self.tool {
            Tool::Run => (IconName::Terminal, "Run", None),
            Tool::Read => (IconName::FileText, "Read", None),
            Tool::Mcp { name, server } => (IconName::Plug, name, Some(server)),
        };
        Header { icon, name: name.into(), server: server.map(Into::into), count }.draw(
            ("group", self.index).into(),
            open,
            |_| {},
            window,
            cx,
        )
    }

    fn row(&self, window: &Window, cx: &App) -> AnyElement {
        let id = ("call", self.index);
        let line = match self.tool {
            Tool::Run => call_line(id, IconName::Terminal, "Run").pill("git branch --list"),
            Tool::Read => call_line(id, IconName::FileText, "Read").chip(look::chip(
                ChipKind::File,
                ChipSize::Regular,
                "clock.rs",
            )),
            Tool::Mcp { server, name } => {
                let line = call_line(id, IconName::Plug, name).chip(chip(server));
                if self.found {
                    return v_flex()
                        .child(line.open(true))
                        .child(found(&address(self.index), window, cx))
                        .into_any_element();
                }
                line.code(argument(self.index))
            }
        };
        if let Some(why) = self.error {
            v_flex().child(line).child(failed_line("Error", why, window, cx)).into_any_element()
        } else {
            line.into_any_element()
        }
    }
}

fn examples(sample: RepeatedCalls) -> Vec<Call> {
    let get = Tool::Mcp { server: "roundhouse", name: "Get workspace" };
    let diff = Tool::Mcp { server: "roundhouse", name: "Get workspace diff" };
    let count = match sample {
        RepeatedCalls::Two => 2,
        RepeatedCalls::Many => 18,
        RepeatedCalls::Mixed | RepeatedCalls::Three | RepeatedCalls::Open | RepeatedCalls::Found => 3,
        RepeatedCalls::Failed => 5,
    };
    let mut calls = vec![Call::new(Tool::Run, 0)];
    for index in 1..=count {
        let mut call = Call::new(get, index);
        call.found = matches!(sample, RepeatedCalls::Found) && index == 2;
        call.error = (matches!(sample, RepeatedCalls::Failed) && index == 4).then_some("Workspace not found");
        calls.push(call);
    }
    if matches!(sample, RepeatedCalls::Mixed) {
        calls.extend((4..8).map(|i| Call::new(diff, i)));
        calls.extend((8..13).map(|i| Call::new(Tool::Read, i)));
    } else {
        calls.push(Call::new(diff, count + 1));
    }
    calls
}

fn chip(server: &'static str) -> look::Chip {
    look::chip(ChipKind::Server, ChipSize::Regular, server)
}

fn argument(index: usize) -> String {
    format!(r#"workspace: "{}""#, address(index))
}

fn address(index: usize) -> String {
    format!("roundhouse://workspace/{index:02x}3d8c4a-4455-4677-8899-aabbccddeeff")
}

fn found(address: &str, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let input = format!("{{\n  \"workspace\": \"{address}\"\n}}");
    let spans = look::highlight("json", &input);
    let input = marked(input.into(), &Marks::default(), &spans, None);
    let output = "{\n  \"name\": \"oslo\",\n  \"title\": \"Fix the station clock\"\n}";
    let id = (ItemKey::Event(Seq::new(3), 0), Part::Output);
    let here = Spot { text: id.clone(), nth: 0 };
    let find = FindLook::new(Needle::new("station clock").ok(), Some(here), Reveal::default(), colors);
    let output = marked(output.into(), &find.marks(&id, output), &[], None);
    block::frame(cx)
        .child(block::label("Input", window, cx))
        .child(block::printed(&"input".into(), input, colors.text, window, cx))
        .child(block::separator())
        .child(block::label("Output", window, cx))
        .child(block::printed(&"output".into(), output, colors.text, window, cx))
}
