use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, Div, IntoElement as _, ParentElement as _, Styled as _, Window, div, px,
};
use look::{
    BannerKind, ButtonKind, CardKind, CardWidth, ControlSize, FieldKind, IconSize, IconSizing as _, Space, TabWidth,
    Type, Typeset as _,
};

use super::parts::{self, ADDRESS, ROLE, button, muted, setting};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Service {
    GitHub,
    Aws(RoleState),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RoleState {
    Empty,
    /// The hub has a public address, and the role isn't saved.
    Typed,
    Works,
    Refused,
    AddressOff,
}

impl RoleState {
    fn has_role(self) -> bool {
        self != Self::Empty
    }

    fn has_address(self) -> bool {
        !matches!(self, Self::Empty | Self::AddressOff)
    }

    fn needs_a_look(self) -> bool {
        matches!(self, Self::Refused | Self::AddressOff)
    }
}

pub(super) fn page(service: Service, window: &mut Window, cx: &mut App) -> Div {
    let mut aws_tab = look::tab("aws", "AWS", TabWidth::Fits).showing(service != Service::GitHub);
    if matches!(service, Service::Aws(state) if state.needs_a_look()) {
        let mark = Icon::new(Lucide::TriangleAlert).sized(IconSize::Small, window);
        aws_tab = aws_tab.mark(mark.text_color(look::colors(cx).warning));
    }
    let github_tab = look::tab("github", "GitHub", TabWidth::Fits).showing(service == Service::GitHub);
    let tabs = look::bar(look::BarKind::Tabs, look::BarSize::Regular).child(github_tab).child(aws_tab);
    let content = match service {
        Service::GitHub => github(window, cx),
        Service::Aws(state) => aws(state, window, cx),
    };
    let title = parts::title("Credentials", window).flex_none();
    v_flex().w_full().gap(Space::XLarge).child(title).child(tabs).child(content)
}

/// What the service gives agents, with how it's doing at the end of the line.
fn about(words: &'static str, after: Vec<AnyElement>, window: &Window, cx: &App) -> Div {
    h_flex()
        .min_h(ControlSize::Regular.height(window))
        .gap(Space::Large)
        .child(muted(words, cx).flex_1().min_w_0())
        .children(after)
}

fn github(window: &Window, cx: &App) -> Div {
    let account = parts::select("github-account", "Hub default · ada", window);
    let manage = button("git-settings", ButtonKind::Outlined, "Git settings").into_any_element();
    v_flex()
        .gap(Space::Small)
        .child(about("Agents push and open pull requests as this account.", vec![manage], window, cx))
        .child(setting("Account", "Used for every repository in this project.", account, window, cx))
}

fn aws(state: RoleState, window: &mut Window, cx: &mut App) -> Div {
    let words = "Agents assume an IAM role, with no static credentials.";
    let settings = v_flex()
        .gap(Space::Small)
        .child(about(words, actions(state, window, cx), window, cx))
        .children(problem(state).map(|banner| div().pt(Space::Small).child(banner)))
        .child(role(state, window, cx));
    v_flex().gap(Space::XLarge).child(settings).child(account(state, window, cx))
}

fn actions(state: RoleState, window: &Window, cx: &App) -> Vec<AnyElement> {
    match state {
        RoleState::Refused => vec![],
        RoleState::Empty => vec![button("setup", ButtonKind::Main, "Set up with an agent").into_any_element()],
        RoleState::Typed => vec![button("setup", ButtonKind::Outlined, "Set up with an agent").into_any_element()],
        RoleState::Works => vec![
            parts::working("Connected", window, cx).into_any_element(),
            button("test", ButtonKind::Outlined, "Test connection").into_any_element(),
        ],
        RoleState::AddressOff => {
            vec![button("test", ButtonKind::Outlined, "Test connection").off(true).into_any_element()]
        }
    }
}

fn problem(state: RoleState) -> Option<AnyElement> {
    match state {
        RoleState::Refused => Some(
            look::banner(BannerKind::Error)
                .child("AWS refused this role. The account has no identity provider for this hub’s public address.")
                .answer(look::button("again", ButtonKind::Quiet, ControlSize::Small, "Test again"))
                .answer(look::button("fix", ButtonKind::Quiet, ControlSize::Small, "Fix with an agent"))
                .into_any_element(),
        ),
        RoleState::AddressOff => Some(
            look::banner(BannerKind::Warning)
                .child("Agents can’t get new credentials while this hub’s public address is off.")
                .answer(look::button("address-on", ButtonKind::Quiet, ControlSize::Small, "Turn on"))
                .into_any_element(),
        ),
        RoleState::Empty | RoleState::Typed | RoleState::Works => None,
    }
}

fn field(id: &'static str, value: &'static str, example: &'static str, window: &mut Window, cx: &mut App) -> Div {
    let input = cx.new(|cx| InputState::new(window, cx).default_value(value).placeholder(example));
    div().w(px(400.0)).child(look::field(id, &input, FieldKind::Boxed, ControlSize::Regular))
}

fn role(state: RoleState, window: &mut Window, cx: &mut App) -> Div {
    let (arn, region) = if state.has_role() { (ROLE, "us-west-2") } else { ("", "") };
    let arn = field("role", arn, "arn:aws:iam::ACCOUNT_ID:role/NAME", window, cx);
    let region = field("region", region, "us-east-1", window, cx);
    let unsaved = (state == RoleState::Typed).then(|| {
        h_flex()
            .pt(Space::Large)
            .gap(Space::Small)
            .child(muted("Unsaved changes", cx).flex_1().typeset(Type::Detail, window))
            .child(button("discard", ButtonKind::Quiet, "Discard"))
            .child(button("save", ButtonKind::Main, "Save"))
    });
    v_flex()
        .child(setting("IAM role", "Every agent in this project can use it.", arn, window, cx))
        .child(setting("Region", "The default for the AWS CLI and SDKs.", region, window, cx))
        .children(unsaved)
}

/// What a person makes in AWS, apart from what they choose here.
fn account(state: RoleState, window: &Window, cx: &App) -> look::Card {
    let line = |name: &'static str, about: Div, control: AnyElement| {
        let words = v_flex().flex_1().min_w_0().gap(Space::XSmall).child(div().emphasis().child(name)).child(about);
        h_flex().gap(Space::Large).child(words).child(div().flex_none().child(control))
    };
    let note = |words: &'static str| muted(words, cx).typeset(Type::Detail, window);
    let provider = if state.has_address() {
        let url = format!("https://{ADDRESS}");
        let copy = look::copy_button("copy-provider", url.clone(), "Copy provider URL", window, cx);
        let about = v_flex()
            .gap(Space::XSmall)
            .child(div().typeset_code(window, cx).child(url))
            .child(note("Audience: sts.amazonaws.com"));
        line("Identity provider", about, copy.into_any_element())
    } else {
        // With a role, the banner has the button.
        let turn_on = if state.has_role() {
            div().into_any_element()
        } else {
            button("turn-on", ButtonKind::Outlined, "Turn on").into_any_element()
        };
        line("Identity provider", note("Needs your hub’s public address, part of Roundhouse Link."), turn_on)
    };
    let copy = button("copy-policy", ButtonKind::Outlined, "Copy policy").off(!state.has_address());
    let policy = note("Lets agents in this project assume the role.");
    look::card(CardKind::InPlace, CardWidth::Fills)
        .roomy()
        .heading(look::card_heading("In your AWS account"))
        .child(provider)
        .rule()
        .child(line("Trust policy", policy, copy.into_any_element()))
}
