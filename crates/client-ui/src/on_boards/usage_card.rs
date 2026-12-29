//! A chat's usage card for each kind of account, with made-up limits.

use gpui_kit::component::v_flex;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div};
use look::on_boards::Undecided;
use look::{Space, Type, Typeset as _};
use protocol::model::Reserve;

use crate::usage_card::{Usage, UsageBalance, UsageGroup, UsageLimit, usage_card as card};

#[derive(Clone, Copy)]
pub enum UsageChat {
    /// Two limits and a balance of credits, the shorter limit with nothing used.
    TwoLimits,
    /// A week kept in reserve, and a week for each of two models.
    AModelWithAWeek,
    /// Two groups of models, each with its week and its five hours.
    GroupsOfModels,
    /// A week into its reserve, and five hours partly used that say no time they reset.
    InReserve,
    CanMove,
    LongLogin,
    /// Only the week has been heard.
    OneHeard,
    /// From a worker that doesn't say which is primary, with a model's week under a name its provider made long.
    NoStanding,
}

fn limit(name: &'static str, left_percent: u8, under: Option<&'static str>) -> UsageLimit {
    let said = format!("{name}, {left_percent}% left");
    UsageLimit {
        name: name.into(),
        left_percent,
        under: under.map(SharedString::from),
        reserve: None,
        said: said.into(),
    }
}

fn group(heading: Option<&'static str>, limits: Vec<UsageLimit>) -> UsageGroup {
    UsageGroup { heading: heading.map(SharedString::from), limits }
}

struct Account {
    usage: Usage,
    who: &'static str,
    how: &'static str,
}

fn usage(heading: &'static str, plan: Option<&'static str>, watched: UsageGroup, others: Vec<UsageGroup>) -> Usage {
    Usage { heading: heading.into(), plan: plan.map(SharedString::from), watched, others, balances: Vec::new() }
}

fn week() -> UsageLimit {
    limit("Weekly limit", 59, Some("Resets Thu 7:00 PM"))
}

fn five_hours() -> UsageLimit {
    limit("5-hour limit", 88, Some("Resets 6:00 PM"))
}

fn reserved(left_percent: u8, under: &'static str) -> UsageLimit {
    UsageLimit { reserve: Reserve::new(25), ..limit("Weekly limit", left_percent, Some(under)) }
}

fn codex() -> Account {
    let unused = limit("5-hour limit", 100, Some("Not used yet"));
    let two = group(None, vec![limit("Weekly limit", 72, Some("Resets Mon 9:00 AM")), unused]);
    let credits = UsageBalance { name: "Credits".into(), left: "1,250".into() };
    let usage = Usage { balances: vec![credits], ..usage("Codex usage", Some("Pro"), two, Vec::new()) };
    Account { usage, who: "Work", how: "ChatGPT" }
}

fn antigravity() -> Account {
    let others =
        group(Some("Claude and GPT models"), vec![limit("Weekly limit", 93, None), limit("5-hour limit", 100, None)]);
    let watched = group(Some("Gemini Models"), vec![week(), five_hours()]);
    Account {
        usage: usage("Antigravity usage", None, watched, vec![others]),
        who: "ada@example.com",
        how: "Google OAuth · Google",
    }
}

fn claude(plan: Option<&'static str>, watched: Vec<UsageLimit>, others: Vec<UsageGroup>) -> Account {
    Account {
        usage: usage("Claude usage", plan, group(None, watched), others),
        who: "ada@example.com",
        how: "Claude account",
    }
}

impl UsageChat {
    fn account(self) -> Account {
        match self {
            UsageChat::TwoLimits => codex(),
            UsageChat::AModelWithAWeek => {
                let models = vec![limit("Fable 5.1", 41, None), limit("Opus", 100, None)];
                let week = reserved(59, "Resets Thu 7:00 PM · 25% reserved");
                claude(Some("Max"), vec![week, five_hours()], vec![group(Some("Weekly by model"), models)])
            }
            UsageChat::GroupsOfModels => antigravity(),
            UsageChat::CanMove => {
                let week = UsageLimit {
                    reserve: Reserve::new(50),
                    ..limit("Weekly limit", 41, Some("Resets Wed 3:00 AM · Using the 50% reserved"))
                };
                Account {
                    who: "Personal",
                    how: "Claude account · Chosen automatically",
                    ..claude(None, vec![week, limit("5-hour limit", 90, Some("Resets 6:00 PM"))], Vec::new())
                }
            }
            UsageChat::InReserve | UsageChat::LongLogin => {
                let week = reserved(18, "Resets Thu 7:00 PM · Using the 25% reserved");
                let mut account = claude(Some("Max"), vec![week, limit("5-hour limit", 64, None)], Vec::new());
                if matches!(self, Self::LongLogin) {
                    account.who = "timetable.release.engineering@example.com";
                }
                account
            }
            UsageChat::OneHeard => claude(None, vec![week()], Vec::new()),
            UsageChat::NoStanding => {
                let long = limit("7d Fable 5.1 with extended thinking limit", 41, None);
                claude(Some("Max"), vec![five_hours(), week()], vec![group(None, vec![long])])
            }
        }
    }
}

pub fn usage_card(chat: UsageChat) -> Undecided {
    Undecided::new(move |window, cx| {
        let Account { usage, who, how } = chat.account();
        let account = match chat {
            UsageChat::InReserve => reserve(who, how, false, window, cx),
            UsageChat::CanMove | UsageChat::LongLogin => reserve(who, how, true, window, cx),
            UsageChat::TwoLimits
            | UsageChat::AModelWithAWeek
            | UsageChat::GroupsOfModels
            | UsageChat::OneHeard
            | UsageChat::NoStanding => whose(who, how, window, cx),
        };
        card(usage, Some(account), window, cx).into_any_element()
    })
}

fn reserve(who: &'static str, how: &'static str, moves: bool, window: &Window, cx: &App) -> AnyElement {
    let moving = moves.then(|| {
        look::button("account-move", look::ButtonKind::Borderless, look::ControlSize::Small, "Move").with_caret()
    });
    crate::usage_card::reserved_account(
        who.into(),
        Some(how.into()),
        moving.map(IntoElement::into_any_element),
        window,
        cx,
    )
}

fn whose(who: &'static str, how: &'static str, window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    v_flex()
        .gap(Space::XSmall)
        .child(div().truncate().text_color(colors.text_muted).child(who))
        .child(div().truncate().typeset(Type::Detail, window).text_color(colors.text_faint).child(how))
        .into_any_element()
}
