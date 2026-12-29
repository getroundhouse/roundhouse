use client_core::mcp_catalog::{Search, Service};
use client_core::tool_server_edits::{Does, NameConflict, Way};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{Icon, IconName, h_flex, v_flex};
use gpui_kit::{
    App, Div, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::{
    Banner, BannerKind, Button, ButtonKind, CardKind, CardWidth, ControlSize, Dialog, DialogWidth, Field, FieldKind,
    FieldNote, IconSize, IconSizing as _, RowSize, Space, Type, Typeset as _,
};

pub const PROMPT: &str = "Search services or paste a server URL";
pub const NAME: &str = "Name in this project";
pub const PERMISSIONS: &str = "All listed permissions are selected by default. Edit them in OAuth settings.";

pub struct Catalog<'a> {
    pub project: &'a str,
    pub window: &'a Window,
    pub cx: &'a App,
}

impl Catalog<'_> {
    fn icon(&self, service: &Service) -> Div {
        let (window, cx) = (self.window, self.cx);
        h_flex().flex_none().justify_center().w(IconSize::Large.size(window)).children(look::integration_icon(
            service.url,
            window,
            cx,
        ))
    }

    fn row(
        &self,
        service: &'static Service,
        choose: impl Fn(&'static Service, &mut Window, &mut App) + 'static,
    ) -> look::ListRow {
        let (window, cx) = (self.window, self.cx);
        let chevron =
            Icon::new(Lucide::ChevronRight).sized(IconSize::Regular, window).text_color(look::colors(cx).text_faint);
        look::list_row(SharedString::from(service.name), RowSize::Large)
            .button(service.name)
            .on_click(move |_, window, cx| choose(service, window, cx))
            .child(self.icon(service))
            .child(div().flex_1().min_w_0().child(service.name))
            .child(chevron)
    }

    pub fn connect(&self, service: &Service, edit: impl Fn(&mut Window, &mut App) + 'static) -> Dialog {
        let (window, cx) = (self.window, self.cx);
        let title = h_flex().gap(Space::Small).child(div().emphasis().child(service.project_name())).child(detail(
            service.description,
            window,
            cx,
        ));
        let server = v_flex().flex_1().min_w_0().child(title).child(detail(service.url, window, cx));
        let edit = look::button("catalog-edit", ButtonKind::Outlined, ControlSize::Regular, "Edit…")
            .on_click(move |_, window, cx| edit(window, cx));
        let details = h_flex().gap(Space::Medium).child(self.icon(service)).child(server).child(edit);
        look::dialog(format!("Add {} to {}", service.name, self.project))
            .width(DialogWidth::Wide)
            .child(look::card(CardKind::Inset, CardWidth::Fills).child(details))
    }

    pub fn browse(
        &self,
        input: Field,
        search: &Search,
        choose: impl Fn(&'static Service, &mut Window, &mut App) + Clone + 'static,
    ) -> Dialog {
        let (window, cx) = (self.window, self.cx);
        let card = look::card(CardKind::Inset, CardWidth::Fills);
        let dialog = look::dialog(format!("Add MCP server to {}", self.project)).width(DialogWidth::Wide);
        if let Search::Results(found) = search {
            let row = |service| self.row(service, choose.clone());
            let results = self.results(found, row);
            let field = div().py(Space::XSmall).child(input.icon(IconName::Search));
            let rule = div().mx(-look::ROWS_INSET.size()).child(look::line());
            let list = crate::collections::frame(cx).p(look::ROWS_INSET).gap(look::ROWS_INSET);
            return dialog.child(list.child(field).child(rule).child(results));
        }
        let link = Icon::new(Lucide::Link).sized(IconSize::Large, window).text_color(look::colors(cx).text_muted);
        let link = h_flex().h(ControlSize::Large.height(window)).child(link);
        let card = card.child(h_flex().items_start().gap(Space::Small).child(link).child(input.grows()));
        dialog.child(match search {
            Search::Exact(service) => card.rule().child(self.row(service, choose)),
            Search::Invalid => {
                card.rule().child(detail("Enter a complete http:// or https:// server URL.", window, cx))
            }
            Search::Custom | Search::Results(_) => card,
        })
    }

    fn results(&self, found: &[&'static Service], row: impl Fn(&'static Service) -> look::ListRow) -> Div {
        let (window, cx) = (self.window, self.cx);
        match found {
            [] => {
                return detail("No matching services. Try another name or paste a server URL.", window, cx)
                    .p(Space::Medium);
            }
            [only] => return div().child(row(only)),
            _ => {}
        }
        let height = RowSize::Large.height(window);
        let rows = v_flex().id("catalog-results").max_h(height * 6.0).overflow_y_scroll();
        div().child(rows.children(found.chunks(2).map(|pair| {
            h_flex()
                .flex_none()
                .gap(Space::Small)
                .child(div().flex_1().child(row(pair[0])))
                .child(div().flex_1().children(pair.get(1).map(|service| row(service))))
        })))
    }
}

fn detail(text: impl IntoElement, window: &Window, cx: &App) -> Div {
    div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(text)
}

pub fn search_field(input: &Entity<InputState>) -> Field {
    look::field("mcp-url", input, FieldKind::Bare, ControlSize::Large).accessibility_label(PROMPT)
}

pub fn custom_name(input: &Entity<InputState>) -> Field {
    look::field("mcp-name", input, FieldKind::Boxed, ControlSize::Large).accessibility_label(NAME)
}

pub fn labelled(label: &'static str, field: Field) -> Div {
    v_flex().gap(Space::Small).child(label).child(field)
}

pub fn fields(name: Field, conflict: Option<NameConflict>) -> Div {
    let fields = v_flex().gap(Space::Large);
    let name = match conflict {
        None => return fields.child(labelled("Name", name)),
        Some(NameConflict::Taken) => name.correction("Name taken"),
        Some(NameConflict::Guidance(how)) => name.correction("Name taken").note(FieldNote::Guidance(how.into())),
        Some(NameConflict::Explanation(why)) => name.note(FieldNote::Error(why.into())),
    };
    fields.child(labelled("Name", name).id("mcp-conflict").test_support())
}

pub fn authentication(way: Way, choose: impl Fn(Way, &mut Window, &mut App) + Clone + 'static) -> Div {
    let select = |way| {
        let choose = choose.clone();
        move |window: &mut Window, cx: &mut App| choose(way, window, cx)
    };
    let modes = look::switch(look::SwitchKind::Tracked)
        .words("mcp-way-sign-in", "Sign in", way == Way::SignIn, select(Way::SignIn))
        .words("mcp-way-key", "Key", way == Way::Key, select(Way::Key))
        .words("mcp-way-none", "None", way == Way::Neither, select(Way::Neither));
    h_flex().justify_between().child("Authentication").child(modes)
}

pub fn note(says: SharedString, window: &Window, cx: &App) -> impl IntoElement + use<> {
    detail(says.clone(), window, cx).id("mcp-way-says").role(Role::Status).aria_label(says).test_support()
}

pub fn cancel() -> Button {
    look::button("mcp-cancel", ButtonKind::Quiet, ControlSize::Regular, "Cancel")
}

pub fn back() -> Button {
    look::button("catalog-back", ButtonKind::Quiet, ControlSize::Regular, "Back")
}

pub fn oauth_settings() -> Button {
    look::button("oauth-settings", ButtonKind::Borderless, ControlSize::Regular, "OAuth settings…")
}

pub fn submit(action: Does, retry: bool) -> Button {
    let label = match action {
        _ if retry => "Try again",
        Does::SignIn => "Sign in",
        Does::Add => "Add server",
        Does::Save => "Save",
    };
    look::button("mcp-panel-go", ButtonKind::Main, ControlSize::Regular, label)
}

pub fn progress(said: String, back_to_setup: bool, cancel: impl Fn(&mut Window, &mut App) + 'static) -> Banner {
    let text = div().id("mcp-panel-says").role(Role::Status).aria_label(said.clone()).child(said).test_support();
    let label = if back_to_setup { "Back to setup" } else { "Cancel" };
    let stop = look::button("mcp-cancel", ButtonKind::Quiet, ControlSize::Small, label);
    look::banner(BannerKind::Note).child(text).answer(stop.on_click(move |_, window, cx| cancel(window, cx)))
}

pub struct Approval<'a> {
    pub project: &'a str,
    pub name: &'a str,
    pub host: &'a str,
    pub page: &'a str,
    pub action: Does,
    pub back_to_setup: bool,
}

impl Approval<'_> {
    pub fn banner(
        self,
        cancel: impl Fn(&mut Window, &mut App) + 'static,
        reopen: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Banner {
        let Self { project, name, host, page, action, back_to_setup } = self;
        let action = match action {
            Does::Add => "adding it to",
            Does::SignIn => "signing in for",
            Does::Save => "saving it for",
        };
        let said = format!("Approve {name} at {page} for {host} to finish {action} {project}.");
        let open = look::button("mcp-open-page", ButtonKind::Borderless, ControlSize::Small, "Reopen browser");
        progress(said, back_to_setup, cancel).answer(open.on_click(move |_, window, cx| reopen(window, cx)))
    }
}
