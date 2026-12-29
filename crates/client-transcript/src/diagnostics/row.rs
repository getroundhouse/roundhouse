use ::diagnostics::export::copied;
use ::diagnostics::{Attribute, Attributes, Entry, Fact, Source};
use client_core::session_log::Drawn;
use gpui_kit::assets::IconName;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, ClipboardItem, Div, IntoElement, ParentElement as _, SharedString, Styled as _, WeakEntity,
    Window, div,
};
use look::{ButtonKind, CardKind, CardWidth, ControlSize, Space, Type, Typeset as _};
use protocol::client::reader::{Body, Item};
use protocol::event::EventClock;
use protocol::event::diagnostic::{Completion, Report};
use protocol::model::SessionId;

use super::titles::TitleCheck;
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::transcript::{Model, Transcript};

pub(crate) struct DiagnosticRow<'a> {
    pub chat: &'a SessionId,
    pub agent: Option<&'a str>,
    pub entry: &'a Entry,
    pub open: bool,
}

impl DiagnosticRow<'_> {
    pub(super) fn draw(
        self,
        check: Option<TitleCheck<'_>>,
        toggle: impl Fn(&mut App) + 'static,
        window: &Window,
        cx: &App,
    ) -> Div {
        let entry = self.entry;
        let (label, note) = match check {
            Some(check) => check.heading(),
            None => (title(entry), summary(entry, self.agent)),
        };
        let id = SharedString::from(format!("diagnostic-{}", entry.seq));
        let call = crate::call_line(id, IconName::Activity, label).summary(note).open(self.open).on_toggle(toggle);
        let head = line(clock(entry.at_ms, cx), call, window, cx);
        let row = v_flex().w_full().gap(Space::Small).child(head);
        if !self.open {
            return row;
        }
        let source = source(entry, self.agent);
        let id = SharedString::from(format!("copy-diagnostic-{}", entry.seq));
        let (chat, row_to_copy) = (self.chat.clone(), entry.clone());
        let button = copy(id).on_click(move |_, _, cx| {
            let text = copied(&chat, &row_to_copy, |at| {
                look::local_time(at, cx).map_or_else(|| at.to_string(), |t| t.to_string())
            });
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        });
        let evidence = match check {
            Some(check) => check.details(self.agent, cx),
            None => attributes(entry, cx),
        };
        row.child(details(button, format!("Event {}", entry.seq), &source, evidence, window, cx))
    }
}

impl Model {
    /// A check can finish after a switch, and a workspace can choose another agent altogether.
    #[expect(clippy::wildcard_enum_match_arm, reason = "only title checks have their own model selection")]
    pub(super) fn diagnostic_source<'a>(&self, item: &'a Item) -> (Option<&str>, Option<TitleCheck<'a>>) {
        let check = match &item.body {
            Body::ChatTitleChecked(chat) => Some(TitleCheck::Chat(chat)),
            Body::WorkspaceTitleChecked(workspace) => Some(TitleCheck::Workspace(workspace)),
            _ => None,
        };
        let kind = match check {
            Some(check) => check.result().selection.as_ref().map(|s| s.agent),
            None => item.agent,
        };
        let agent = kind.and_then(|kind| self.records.agents().of(kind)).map(|a| a.name.as_str());
        (agent, check)
    }
}

/// A prompt and its settlement can share a row, and each keeps its own copy action.
pub(crate) fn under_row(
    model: &Model,
    row: &Drawn,
    drawn: AnyElement,
    this: &WeakEntity<Transcript>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let Some(document) = &model.diagnostics else { return drawn };
    let diagnostics = row.events().into_iter().filter_map(|event| {
        let entry = Entry::from_items(document, event.items())?;
        let seq = entry.seq;
        let key = ItemKey::Diagnostic(seq);
        let open = model.folds.is_open(&key, Fold::Output);
        let (agent, check) = model.diagnostic_source(event.first());
        let row = DiagnosticRow { chat: &document.chat, agent, entry: &entry, open };
        let this = this.clone();
        let diagnostic = row.draw(
            check,
            move |cx| {
                let _ = this.update(cx, |transcript, cx| {
                    transcript.set_open(seq, key.clone(), Fold::Output, !open, cx);
                });
            },
            window,
            cx,
        );
        Some(diagnostic.pb(Space::Small))
    });
    let mut diagnostics = diagnostics.peekable();
    if diagnostics.peek().is_none() {
        return drawn;
    }
    v_flex().w_full().child(drawn).children(diagnostics).into_any_element()
}

pub(crate) fn copy(id: impl Into<gpui_kit::ElementId>) -> look::Button {
    look::button(id, ButtonKind::Quiet, ControlSize::Small, "Copy details")
}

pub(crate) fn bar(hide: impl Fn(&mut App) + 'static, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    h_flex()
        .items_center()
        .gap(Space::Small)
        .pb(Space::XSmall)
        .child(div().typeset(Type::Detail, window).emphasis().child("Diagnostics"))
        .child(div().flex_1().typeset(Type::Detail, window).text_color(colors.text_muted).child("Local time"))
        .child(look::key(look::KeyKind::Plain, "secondary-shift-d"))
        .child(
            look::button("hide-diagnostics", ButtonKind::Quiet, ControlSize::Small, "Hide")
                .on_click(move |_, _, cx| hide(cx)),
        )
}

pub(crate) fn line(at: impl IntoElement, call: crate::CallLine, window: &Window, cx: &App) -> Div {
    let time = div().typeset_code(window, cx).text_color(look::colors(cx).text_muted).child(at);
    h_flex()
        .items_start()
        .gap(Space::Small)
        .typeset(Type::Detail, window)
        .child(h_flex().flex_none().h(look::RowSize::Small.height(window)).child(time))
        .child(div().flex_1().min_w_0().child(call))
}

pub(crate) fn details(
    copy: look::Button,
    title: impl Into<SharedString>,
    source: &str,
    fields: Div,
    window: &Window,
    cx: &App,
) -> look::Card {
    let copy = copy.icon(IconName::Copy).only_its_icon_when_compact();
    let source =
        div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(format!("· {source}"));
    look::card(CardKind::Chat, CardWidth::Fills)
        .heading(look::card_heading(title).after(source).control(copy))
        .under_heading(fields.typeset(Type::Detail, window))
}

pub(crate) fn field(label: impl Into<SharedString>, value: impl Into<SharedString>, cx: &App) -> Div {
    let (label, value) = (label.into(), value.into());
    h_flex()
        .items_start()
        .gap(Space::XSmall)
        .child(div().flex_none().text_color(look::colors(cx).text_muted).child(label.clone()).test_text(label))
        .child(div().min_w_0().child(value.clone()).test_text(value))
}

pub(crate) fn fields(items: impl IntoIterator<Item = Div>) -> Div {
    h_flex()
        .flex_wrap()
        .gap_x(Space::XLarge)
        .gap_y(Space::XSmall)
        .children(items.into_iter().map(gpui_kit::Styled::flex_none))
}

pub(crate) fn clock(at: i64, cx: &App) -> String {
    look::local_time(at, cx).map_or_else(|| "Unknown".into(), |time| time.strftime("%H:%M:%S").to_string())
}

pub(crate) fn title(entry: &Entry) -> String {
    if let Fact::RequestFailed { http_status: Some(status), .. } = entry.fact {
        return format!("HTTP {status}");
    }
    entry.fact.title().into()
}

pub(crate) fn source(entry: &Entry, agent: Option<&str>) -> String {
    let who = match entry.fact.source() {
        Source::Agent => agent.unwrap_or("Agent"),
        Source::Worker => "Worker",
        Source::Hub => "Hub",
        Source::Unknown => "Unknown",
    };
    entry.run.map_or_else(|| who.into(), |r| format!("{who} · Run {r}"))
}

#[expect(clippy::wildcard_enum_match_arm, reason = "the source identifies events with no shorter summary")]
pub(crate) fn summary(entry: &Entry, agent: Option<&str>) -> String {
    if entry.timing.is_some_and(|t| t.replayed) {
        return format!("Replayed · {}", source(entry, agent));
    }
    if let Some(timing) = entry.derived {
        let delta = timing.recorded_minus_expiry_ms;
        let side = if delta < 0 { "before" } else { "after" };
        let seconds = delta.unsigned_abs() / 1000;
        return format!("Recorded {seconds}s {side} expiry");
    }
    match &entry.fact {
        Fact::Report(Report::PromptDispatched { .. }) => "Worker connected".into(),
        Fact::Report(Report::CredentialRequested { attempt, .. }) => format!("Attempt {attempt}"),
        Fact::Report(Report::CredentialSupplied { attempt, elapsed_ms, .. }) => {
            format!("Attempt {attempt} · {elapsed_ms} ms")
        }
        Fact::Report(Report::HelperCompleted { attempt, result: Completion::TimedOut, .. }) => {
            format!("Attempt {attempt} · Timed out")
        }
        Fact::Report(Report::HelperCompleted { attempt, result, .. }) => format!("Attempt {attempt} · {result:?}"),
        Fact::TurnEnded { outcome, .. } => format!("{outcome:?}"),
        Fact::AgentExited { reason, .. } => format!("{reason:?}"),
        Fact::AgentStarted { pid, .. } => format!("{} · PID {pid}", source(entry, agent)),
        Fact::AgentState { state } => format!("{state:?}"),
        _ => source(entry, agent),
    }
}

pub(crate) fn attributes(entry: &Entry, cx: &App) -> Div {
    let mut items = Vec::new();
    if let Some(time) = entry.timing {
        let label = match time.clock {
            EventClock::Worker => "Worker time",
            EventClock::Hub => "Hub time",
            EventClock::Unknown => "Observed time",
        };
        items.push(field(label, clock(time.occurred_at_ms, cx), cx));
        if time.replayed {
            items.push(field("Delivery", "Replayed", cx));
        }
    }
    if let Some(timing) = entry.derived {
        let supplied = format!("{} · Event {}", clock(timing.supplied_at_ms, cx), timing.last_supply_seq);
        let refresh = timing.refresh_interval_ms.map_or_else(|| "Unknown".into(), |ms| format!("{} min", ms / 60_000));
        items.extend([
            field("Supplied", supplied, cx),
            field("Expiry", clock(timing.expires_at_ms, cx), cx),
            field("Refresh interval", refresh, cx),
            field("Cause", "Unknown", cx),
        ]);
        return fields(items);
    }
    values("", entry.fact.attributes(), &|at| clock(at, cx), &mut |name, text| {
        items.push(field(name, text, cx));
    });
    if items.is_empty() {
        items.push(field("Event", entry.fact.title(), cx));
    }
    fields(items)
}

pub(super) fn values(
    prefix: &str,
    mut attributes: Attributes<'_>,
    time: &impl Fn(i64) -> String,
    add: &mut impl FnMut(String, String),
) {
    attributes.sort_unstable_by_key(|(name, _)| *name);
    for (name, attribute) in attributes {
        let mut label = format!("{prefix}{}", name.replace('_', " "));
        let text = match attribute {
            Attribute::Group(group) => {
                values(&format!("{label} "), group.attributes(), time, add);
                continue;
            }
            Attribute::Blocks(blocks) => {
                for (i, block) in blocks.iter().enumerate() {
                    values(&format!("{label} {} ", i + 1), block.attributes(), time, add);
                }
                continue;
            }
            Attribute::Time(at) => time(at),
            Attribute::Turns(turns) => turns.iter().map(ToString::to_string).collect::<Vec<_>>().join(", "),
            Attribute::Setting(id) => id.as_str().to_owned(),
            Attribute::Choice(name) => name.replace('_', " "),
            Attribute::Count(n) => n.to_string(),
            Attribute::Code(n) => n.to_string(),
            Attribute::Index(n) => n.to_string(),
            Attribute::Flag(flag) => flag.to_string(),
        };
        if let Some(first) = label.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        add(label, text);
    }
}
