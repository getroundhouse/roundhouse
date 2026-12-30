//! Automatic found no account with usage to spare, and the hub dropped what was sent, so the card stays until the chat
//! is on an account, after which the person sends it again.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, Div, IntoElement as _, ParentElement as _, Pixels, SharedString, Styled as _, WeakEntity,
    Window, div, px,
};
use look::{Region, Typeset as _};
use protocol::client::account_limits::Heard;
use protocol::model::limits::Limit;
use protocol::model::{Account, ChatId, Reserve};

use super::WorkspacePane;
use super::composer::Hub;

/// The width of an account's name, the same in every row so the bars line up.
const NAME: Pixels = px(104.0);
const BAR: Pixels = px(80.0);

#[derive(Debug, PartialEq, Eq)]
enum Standing {
    /// `left` percent of its week, with `reserve` of it reserved. No `left` until an agent has heard its week, and
    /// then nothing is said of how much it has.
    Left { left: Option<u8>, reserve: Option<Reserve> },
    /// Out of a limit until `until`, if an agent heard when it starts again.
    Out { until: Option<i64> },
}

struct Starting {
    pane: WeakEntity<WorkspacePane>,
    chat: ChatId,
    off: bool,
}

impl WorkspacePane {
    /// The card shown while the chat showing needs an account, as its record says.
    pub(super) fn account_wait(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let chat = self.controls().filter(|chat| chat.agent.account.needs_an_account)?;
        let now_ms = look::now_ms(cx);
        let (records, limits) = (self.shown.all(), self.reads.tabs.as_ref()?.limits.heard());
        let mut standings: Vec<(&Account, String, Standing)> = (records.accounts())
            .filter(|account| account.works_for(chat.agent.selection.agent, now_ms))
            .map(|account| (account, crate::names::called(records, account), standing(&limits, account, now_ms)))
            .collect();
        standings.sort_by_cached_key(|(account, called, _)| (called.to_lowercase(), account.id.clone()));
        let starting = Starting { pane: cx.weak_entity(), chat: chat.id.clone(), off: self.hub == Hub::Away };
        let card = card(&standings, &starting, window, cx);
        Some(client_transcript::in_column(card).flex_none().pb(look::Space::Small).into_any_element())
    }
}

fn card(standings: &[(&Account, String, Standing)], starting: &Starting, window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let any_left = standings.iter().any(|(_, _, standing)| matches!(standing, Standing::Left { .. }));
    let (title, said) = if any_left {
        (
            "No account has usage to spare",
            "Each account is down to what it reserves of its week, or out of a limit, so your message wasn't sent. \
             Start this chat on one anyway, then send it again."
                .to_string(),
        )
    } else {
        ("Every account is out of usage", out_until(standings, cx))
    };
    let heading = look::card_heading(title).mark(Lucide::CircleAlert);
    let rows = standings.iter().map(|(account, called, standing)| row(account, called, standing, starting, window, cx));
    look::card(look::CardKind::NeedsYou, look::CardWidth::Fills)
        .region(Region::AccountWait)
        .heading(heading)
        .under_heading(div().text_color(colors.text_muted).child(said))
        .rule()
        .child(v_flex().children(rows))
        .into_any_element()
}

/// Says that every account is out, and which is back first, and when, if an agent heard.
fn out_until(standings: &[(&Account, String, Standing)], cx: &App) -> String {
    const OUT: &str = "Nothing can start this chat until a limit resets, so your message wasn't sent.";
    let soonest = standings
        .iter()
        .filter_map(|(account, called, standing)| match standing {
            Standing::Out { until: Some(at_ms) } => Some((*at_ms, *account, called)),
            _ => None,
        })
        .min_by_key(|(at_ms, account, _)| (*at_ms, account.id.clone()));
    let back = soonest.and_then(|(at_ms, _, called)| Some((called.clone(), look::day_and_time(at_ms, cx)?)));
    match back {
        Some((account, when)) => format!("{OUT} {account} is back first, at {when}. Send it again then."),
        None => format!("{OUT} Send it again once one is back."),
    }
}

fn row(account: &Account, called: &str, standing: &Standing, starting: &Starting, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let called = called.to_string();
    let name = div().flex_none().w(NAME).truncate();
    let line = h_flex().h(look::RowSize::Large.height(window)).items_center().gap(look::Space::Large);
    let tall = crate::limits::BAR_IN_A_CARD;
    match standing {
        Standing::Left { left, reserve } => {
            let line = line.child(name.emphasis().child(called.clone()));
            let Some(left) = left else {
                return line.child(div().flex_1()).child(start_on(account, &called, starting));
            };
            let bar = crate::limits::bar(*left, *reserve, tall, cx);
            let in_reserve = reserve.is_some_and(|reserve| reserve.reached_at(*left));
            let reserved = reserve.map_or_else(String::new, |reserve| format!(", {}% reserved", reserve.percent()));
            let said = div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(if in_reserve { colors.warning } else { colors.text_muted })
                .child(format!("{left}% left{reserved}"));
            line.child(div().flex_none().w(BAR).child(bar)).child(said).child(start_on(account, &called, starting))
        }
        Standing::Out { until } => {
            let when = until.and_then(|at_ms| look::day_and_time(at_ms, cx));
            let said = when.map_or_else(|| "Out of usage".to_string(), |when| format!("Out until {when}"));
            line.child(name.text_color(colors.text_muted).child(called))
                .child(div().flex_none().w(BAR).child(crate::limits::bar(0, None, tall, cx)))
                .child(div().flex_1().min_w_0().truncate().text_color(colors.text_faint).child(said))
        }
    }
}

fn start_on(account: &Account, called: &str, starting: &Starting) -> AnyElement {
    let id = SharedString::from(format!("start-on-{}", account.id));
    let (pane, chat, account) = (starting.pane.clone(), starting.chat.clone(), account.clone());
    look::button(id, look::ButtonKind::Edged, look::ControlSize::Small, format!("Start on {called}"))
        .off(starting.off)
        .on_click(move |_, window, cx| {
            let _ = pane.update(cx, |pane, cx| pane.put_on(chat.clone(), &account, window, cx));
        })
        .into_any_element()
}

/// Out while any limit it has heard of is used up, and otherwise how much of its week is left, if an agent has heard.
fn standing(limits: &Heard, account: &Account, now_ms: i64) -> Standing {
    let limits = limits.of(&account.id);
    if limits.used_up(now_ms).next().is_some() {
        // Back once the last of them has started again.
        return Standing::Out { until: limits.used_up(now_ms).filter_map(|limit| limit.resets_at_ms).max() };
    }
    let left = limits.week(now_ms).and_then(Limit::left_percent);
    Standing::Left { left, reserve: account.reserve.filter(|reserve| *reserve != Reserve::ALL) }
}

#[cfg(test)]
mod tests {
    use protocol::fixtures::limits::{heard, share};
    use protocol::model::limits::{A_WEEK, FIVE_HOURS};

    use super::*;

    #[test]
    fn an_account_says_how_much_of_its_week_is_left_only_once_an_agent_has_heard_it() {
        let account = protocol::fixtures::account("work");
        let standing = |limits: Vec<Limit>| standing(&heard([("work", limits)]), &account, 1_000);
        let left = |left| Standing::Left { left, reserve: None };

        assert_eq!(standing(Vec::new()), left(None), "nothing heard, as from a hub that lists no limits");
        assert_eq!(standing(vec![share(FIVE_HOURS, 30, 9_000)]), left(None), "a limit that isn't its week");
        assert_eq!(standing(vec![share(A_WEEK, 40, 9_000)]), left(Some(60)));
        assert_eq!(standing(vec![share(A_WEEK, 100, 9_000)]), Standing::Out { until: Some(9_000) });
    }
}
