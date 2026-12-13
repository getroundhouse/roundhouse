use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{Anchor, App, Div, IntoElement as _, ParentElement as _, Styled as _, Window, div, px, relative};
use look::on_boards::Undecided;
use look::{ButtonKind, ControlSize, IconSize, IconSizing as _, Space, Strength, Type, Typeset as _};

use super::record::{actions, column, headings, more, name, pane, record};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AccountLayout {
    Together,
    ByAgent,
    Details,
}

#[derive(Clone, Copy)]
enum Standing {
    Left(u8, u8),
    Ending,
    Ended,
    Disconnected,
}

struct Account {
    called: &'static str,
    found: bool,
    standing: Standing,
}

struct Agent {
    called: &'static str,
    default: &'static str,
    accounts: &'static [Account],
}

const AGENTS: &[Agent] = &[
    Agent {
        called: "Claude Code",
        default: "Work",
        accounts: &[
            Account { called: "ada@example.com", found: true, standing: Standing::Left(71, 96) },
            Account { called: "Work", found: false, standing: Standing::Left(38, 82) },
            Account { called: "Personal", found: false, standing: Standing::Ending },
            Account { called: "Side project", found: false, standing: Standing::Ended },
            Account { called: "Contractor", found: false, standing: Standing::Disconnected },
        ],
    },
    Agent {
        called: "Codex",
        default: "Automatic",
        accounts: &[
            Account { called: "dev@example.com", found: true, standing: Standing::Left(64, 77) },
            Account { called: "Team", found: false, standing: Standing::Left(89, 91) },
        ],
    },
];

fn meter(period: &'static str, left: u8, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let bar = div()
        .h(px(4.0))
        .w(px(34.0))
        .rounded_full()
        .bg(Strength::Soft.of(colors.text))
        .child(div().h_full().rounded_full().w(relative(f32::from(left) / 100.0)).bg(colors.text));
    h_flex()
        .gap(Space::Small)
        .text_color(colors.text_muted)
        .typeset(Type::Detail, window)
        .child(period)
        .child(bar)
        .child(format!("{left}% left"))
}

fn status(standing: Standing, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let pair = h_flex().gap(Space::Large);
    let (message, ink) = match standing {
        Standing::Left(hours, days) => {
            return pair.child(meter("5h", hours, window, cx)).child(meter("7d", days, window, cx));
        }
        Standing::Ending => ("Ends in 9 days", colors.warning),
        Standing::Ended => ("Ended Oct 29", colors.stopped),
        Standing::Disconnected => return pair.text_color(colors.text_muted).child("Disconnected"),
    };
    h_flex()
        .gap(Space::Small)
        .text_color(ink)
        .child(Icon::new(Lucide::TriangleAlert).sized(IconSize::Regular, window))
        .child(message)
}

fn labels(layout: AccountLayout, window: &Window, cx: &App) -> Div {
    headings(window, cx)
        .child(name().child("Account"))
        .children((layout == AccountLayout::Together).then(|| column(108.0).child("Agent")))
        .child(column(124.0).child("Login source"))
        .child(column(236.0).child("Status"))
        .child(actions())
}

impl Agent {
    fn picker(&self, window: &Window, cx: &App) -> Div {
        let colors = look::colors(cx);
        let button = look::button(self.called, ButtonKind::Outlined, ControlSize::Regular, self.default)
            .width(px(164.0))
            .menu(Anchor::TopRight, |menu, _, _| menu);
        h_flex()
            .gap(Space::Medium)
            .child(Icon::new(Lucide::Bot).sized(IconSize::Regular, window).text_color(colors.text_muted))
            .child(name().typeset(Type::Heading, window).child(self.called))
            .child(div().text_color(colors.text_muted).child("New chats"))
            .child(button)
    }

    fn row(&self, account: &Account, layout: AccountLayout, window: &Window, cx: &App) -> Div {
        let muted = look::colors(cx).text_muted;
        let menu =
            (!account.found).then(|| more(account.called, "Account actions").menu(Anchor::TopRight, |m, _, _| m));
        let source = if account.found { "On machine" } else { "Added to hub" };
        let label = if layout == AccountLayout::Details {
            let detail = if account.found { "Login found on machine" } else { "Added to this hub" };
            v_flex()
                .flex_1()
                .gap(Space::XSmall)
                .child(div().emphasis().child(account.called))
                .child(div().typeset(Type::Detail, window).text_color(muted).child(detail))
        } else {
            name().child(account.called)
        };
        record(cx)
            .py(Space::Small)
            .min_h(px(44.0))
            .child(label)
            .children((layout == AccountLayout::Together).then(|| column(108.0).text_color(muted).child(self.called)))
            .children((layout != AccountLayout::Details).then(|| column(124.0).text_color(muted).child(source)))
            .child(column(236.0).child(status(account.standing, window, cx)))
            .child(actions().children(menu))
    }
}

pub fn account_rows(layout: AccountLayout) -> Undecided {
    Undecided::new(move |window, cx| {
        let title = h_flex().child(name().typeset(Type::PageTitle, window).child("Agents")).child(
            look::button("connect", ButtonKind::Outlined, ControlSize::Regular, "Connect account").icon(Lucide::Plus),
        );
        let intro = v_flex().gap(Space::Small).child(title).child(
            div()
                .text_color(look::colors(cx).text_muted)
                .child("Choose an account for new chats. Existing chats keep their accounts."),
        );
        let settings = pane(window, cx).child(intro);
        let window = &*window;
        let cx = &*cx;
        let rows =
            |agent: &'static Agent| agent.accounts.iter().map(move |account| agent.row(account, layout, window, cx));
        match layout {
            AccountLayout::Together => settings
                .child(v_flex().gap(Space::Medium).children(AGENTS.iter().map(|agent| agent.picker(window, cx))))
                .child(v_flex().child(labels(layout, window, cx)).children(AGENTS.iter().flat_map(rows))),
            AccountLayout::ByAgent | AccountLayout::Details => settings.children(AGENTS.iter().map(|agent| {
                v_flex().gap(Space::Small).child(agent.picker(window, cx)).child(
                    v_flex()
                        .children((layout == AccountLayout::ByAgent).then(|| labels(layout, window, cx)))
                        .children(rows(agent)),
                )
            })),
        }
        .into_any_element()
    })
}
