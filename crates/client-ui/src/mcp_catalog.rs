use client_core::mcp_catalog::{Search, Service};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, IconName, h_flex, v_flex};
use gpui_kit::{
    App, Div, InteractiveElement as _, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, div,
};
use look::{
    ButtonKind, CardKind, CardWidth, ControlSize, Dialog, DialogWidth, Field, IconSize, IconSizing as _, RowSize,
    Space, Type, Typeset as _,
};

pub const PROMPT: &str = "Search services or paste a server URL";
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
            return dialog.child(card.child(input.icon(IconName::Search)).rule().child(results));
        }
        let link = Icon::new(Lucide::Link).sized(IconSize::Large, window).text_color(look::colors(cx).text_muted);
        let card = card.child(h_flex().gap(Space::Small).child(link).child(input.grows()));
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

pub(crate) fn detail(text: &'static str, window: &Window, cx: &App) -> Div {
    div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(text)
}
