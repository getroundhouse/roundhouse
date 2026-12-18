use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{Icon, IconName, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, Div, InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div,
};
use look::on_boards::Undecided;
use look::{
    BannerKind, ButtonKind, CardKind, CardWidth, ControlSize, Dialog, DialogWidth, Field, FieldKind, IconSize,
    IconSizing as _, RowSize, Space, Type, Typeset as _,
};
use protocol::model::ToolServerUrl;

#[derive(Clone, Copy)]
pub enum CatalogView {
    SearchOrPaste(&'static str),
    Drive,
    Analysis,
    Waiting,
}

const PERMISSIONS: &str = "All listed permissions are selected by default. Edit them in OAuth settings.";

struct Service {
    name: &'static str,
    url: &'static str,
    description: &'static str,
}

const ANALYSIS: Service =
    Service { name: "Artificial Analysis", url: "https://mcp.artificialanalysis.ai/mcp", description: "AI benchmarks" };

const DRIVE: Service =
    Service { name: "Google Drive", url: "https://drivemcp.googleapis.com/mcp/v1", description: "Files and folders" };

const SERVICES: &[Service] = &[
    ANALYSIS,
    Service { name: "Figma", url: "https://mcp.figma.com/mcp", description: "Designs and components" },
    Service { name: "GitHub", url: "https://api.githubcopilot.com/mcp/", description: "Code and pull requests" },
    Service { name: "Gmail", url: "https://gmailmcp.googleapis.com/mcp/v1", description: "Messages and drafts" },
    Service {
        name: "Google Calendar",
        url: "https://calendarmcp.googleapis.com/mcp/v1",
        description: "Calendars and events",
    },
    Service { name: "Google Docs", url: "https://docsmcp.googleapis.com/mcp/v1", description: "Documents" },
    DRIVE,
    Service { name: "Google Sheets", url: "https://sheetsmcp.googleapis.com/mcp/v1", description: "Spreadsheets" },
    Service { name: "Linear", url: "https://mcp.linear.app/mcp", description: "Issues and projects" },
    Service { name: "Notion", url: "https://mcp.notion.com/mcp", description: "Pages and databases" },
    Service { name: "Sentry", url: "https://mcp.sentry.dev/mcp", description: "Errors and performance" },
    Service { name: "Slack", url: "https://mcp.slack.com/mcp", description: "Channels and messages" },
];

impl Service {
    fn matches(&self, query: &str) -> bool {
        let host = self.url.trim_start_matches("https://").split('/').next().unwrap_or_default();
        self.name.to_ascii_lowercase().contains(query) || host.contains(query)
    }

    fn icon(&self, window: &Window, cx: &App) -> Div {
        h_flex()
            .flex_none()
            .justify_center()
            .w(IconSize::Large.size(window))
            .children(look::integration_icon(self.url, window, cx))
    }

    fn row(&self, window: &Window, cx: &App) -> look::ListRow {
        let chevron =
            Icon::new(Lucide::ChevronRight).sized(IconSize::Regular, window).text_color(look::colors(cx).text_faint);
        look::list_row(SharedString::from(self.name), RowSize::Large)
            .button(self.name)
            .child(self.icon(window, cx))
            .child(div().flex_1().child(self.name))
            .child(chevron)
    }

    fn connect(&self, window: &Window, cx: &App) -> Dialog {
        let name = self.name.strip_prefix("Google ").unwrap_or(self.name);
        let title =
            h_flex().gap(Space::Small).child(div().emphasis().child(name)).child(detail(self.description, window, cx));
        let server = v_flex().flex_1().child(title).child(detail(self.url, window, cx));
        let edit = look::button("catalog-edit", ButtonKind::Outlined, ControlSize::Regular, "Edit…");
        let details = h_flex().gap(Space::Medium).child(self.icon(window, cx)).child(server).child(edit);
        look::dialog(format!("Add {} to roundhouse", self.name))
            .width(DialogWidth::Wide)
            .child(look::card(CardKind::Inset, CardWidth::Fills).child(details))
            .child(detail(PERMISSIONS, window, cx))
            .start(look::button("catalog-settings", ButtonKind::Borderless, ControlSize::Regular, "OAuth settings…"))
            .answer(look::button("catalog-back", ButtonKind::Quiet, ControlSize::Regular, "Back"))
            .confirms(look::button("catalog-sign-in", ButtonKind::Main, ControlSize::Regular, "Sign in"))
    }
}

fn detail(text: &'static str, window: &Window, cx: &App) -> Div {
    div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(text)
}

fn results(query: &str, window: &Window, cx: &App) -> Div {
    let query = query.trim().to_ascii_lowercase();
    let found: Vec<_> = SERVICES.iter().filter(|service| service.matches(&query)).collect();
    match found.as_slice() {
        [] => {
            return detail("No matching services. Try another name or paste a server URL.", window, cx)
                .p(Space::Medium);
        }
        [only] => return div().child(only.row(window, cx)),
        _ => {}
    }
    let height = RowSize::Large.height(window);
    let rows = v_flex().id("catalog-results").max_h(height * 6.0).overflow_y_scroll();
    div().child(rows.children(found.chunks(2).map(|pair| {
        h_flex()
            .flex_none()
            .gap(Space::Small)
            .child(div().flex_1().child(pair[0].row(window, cx)))
            .child(div().flex_1().children(pair.get(1).map(|service| service.row(window, cx))))
    })))
}

fn field(
    id: &'static str,
    placeholder: &'static str,
    value: &'static str,
    kind: FieldKind,
    window: &mut Window,
    cx: &mut App,
) -> Field {
    let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(value));
    look::field(id, &input, kind, ControlSize::Large).accessibility_label(placeholder)
}

fn browse() -> Dialog {
    look::dialog("Add MCP server to roundhouse").width(DialogWidth::Wide).closes(look::button(
        "catalog-cancel",
        ButtonKind::Quiet,
        ControlSize::Regular,
        "Cancel",
    ))
}

fn combined(query: &'static str, window: &mut Window, cx: &mut App) -> Dialog {
    let prompt = "Search services or paste a server URL";
    let input = field("catalog-search", prompt, query, FieldKind::Bare, window, cx);
    let card = look::card(CardKind::Inset, CardWidth::Fills);
    if !query.contains("://") {
        return browse().child(card.child(input.icon(IconName::Search)).rule().child(results(query, window, cx)));
    }
    let link = Icon::new(Lucide::Link).sized(IconSize::Large, window).text_color(look::colors(cx).text_muted);
    let card = card.child(h_flex().gap(Space::Small).child(link).child(input.grows()));
    let Ok(url) = ToolServerUrl::typed(query) else {
        return browse().child(card.rule().child(detail(
            "Enter a complete http:// or https:// server URL.",
            window,
            cx,
        )));
    };
    if let Some(service) = SERVICES.iter().find(|service| service.url == url.as_str()) {
        return browse().child(card.rule().child(service.row(window, cx)));
    }
    let name = field("catalog-name", "Name in this project", "", FieldKind::Boxed, window, cx);
    let modes = look::switch(look::SwitchKind::Tracked)
        .words("sign-in", "Sign in", true, |_, _| {})
        .words("key", "Key", false, |_, _| {})
        .words("none", "None", false, |_, _| {});
    let auth = h_flex().justify_between().child("Authentication").child(modes);
    browse()
        .child(card)
        .child(v_flex().gap(Space::Small).child("Name").child(name))
        .child(auth)
        .child(detail(PERMISSIONS, window, cx))
        .start(
            look::button("catalog-settings", ButtonKind::Borderless, ControlSize::Regular, "OAuth settings…").off(true),
        )
        .confirms(look::button("catalog-sign-in", ButtonKind::Main, ControlSize::Regular, "Sign in").off(true))
}

pub fn mcp_catalog(view: CatalogView, show: fn(Dialog, &Window, &App) -> AnyElement) -> Undecided {
    Undecided::new(move |window, cx| {
        let dialog = match view {
            CatalogView::SearchOrPaste(query) => combined(query, window, cx),
            CatalogView::Drive => DRIVE.connect(window, cx),
            CatalogView::Analysis => ANALYSIS.connect(window, cx),
            CatalogView::Waiting => {
                return look::banner(BannerKind::Note)
                    .child("Approve Drive at accounts.google.com for drivemcp.googleapis.com to finish adding it to roundhouse.")
                    .answer(look::button("mcp-back", ButtonKind::Quiet, ControlSize::Small, "Back to setup"))
                    .answer(look::button("mcp-open-page", ButtonKind::Borderless, ControlSize::Small, "Reopen browser"))
                    .into_any_element();
            }
        };
        show(dialog, window, cx)
    })
}
