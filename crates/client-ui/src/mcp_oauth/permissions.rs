use client_core::mcp_oauth::{Draft, Permissions, description};
use gpui_kit::component::{IconName, h_flex, v_flex};
use gpui_kit::{
    InteractiveElement as _, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, px,
};
use look::{ButtonKind, CardKind, CardWidth, ControlSize, Dialog, FieldKind, RowSize, Space};

use super::Action;
use super::dialog::{Field, View, field};
use super::parts::hint;

impl View<'_> {
    pub(super) fn custom(&self, value: &Field) -> Dialog {
        look::dialog("Add a scope")
            .lead("Enter a scope from the service’s documentation.")
            .child(field("Add a scope", "oauth-scope", value))
            .child(hint("You can also paste several scopes at once.", self.window, self.cx))
            .answer(self.cancel())
            .confirms(self.confirm("Add scope", false))
    }

    pub(super) fn permissions(&self, draft: &Draft, scopes: &Permissions, search: &Field) -> Dialog {
        let (window, cx) = (self.window, self.cx);
        let query = search.read(cx).value();
        let results = scopes.matches(&query);
        let mut dialog = look::dialog(format!("Permissions for {}", draft.target.name));
        if scopes.all.is_empty() {
            dialog = dialog.lead(
                "This server lists no permissions. Use the service’s defaults or add a scope from its documentation.",
            );
        } else {
            let mut card = look::card(CardKind::Inset, CardWidth::Fills);
            if scopes.all.len() > 5 {
                card = card
                    .child(
                        look::field("oauth-search", search, FieldKind::Bare, ControlSize::Large)
                            .icon(IconName::Search)
                            .accessibility_label("Search permissions or scopes"),
                    )
                    .rule();
            }
            let list = self.scope_list(&draft.settings.issuer, scopes, &results);
            let all = results.iter().all(|s| scopes.chosen.contains(s));
            let label = match (all, query.trim().is_empty()) {
                (true, true) => "Clear all",
                (false, true) => "Select all",
                (true, false) => "Clear results",
                (false, false) => "Select all results",
            };
            let count = format!("{} of {} selected", scopes.chosen.len(), scopes.all.len());
            let fixed = results.iter().all(|s| scopes.required(s));
            let toggle =
                self.button("oauth-select", ButtonKind::Borderless, label, Action::Set(results, !all)).off(fixed);
            dialog = dialog
                .child(card.child(list))
                .child(h_flex().justify_between().child(hint(count, window, cx)).child(toggle));
        }
        let missing = !draft.allows_defaults && scopes.chosen.is_empty();
        dialog
            .start(self.button("oauth-add-scope", ButtonKind::Borderless, "Add a scope…", Action::Custom))
            .answer(self.cancel())
            .confirms(self.confirm("Done", missing))
    }

    fn scope_list(&self, issuer: &str, scopes: &Permissions, results: &[String]) -> impl gpui_kit::IntoElement + use<> {
        let (window, cx) = (self.window, self.cx);
        let mut rows = v_flex().id("oauth-scopes").max_h(px(308.0)).overflow_y_scroll();
        if results.is_empty() {
            rows = rows.child(hint("No matching permissions", window, cx));
        }
        for (index, id) in results.iter().enumerate() {
            let checked = scopes.chosen.contains(id);
            let required = scopes.required(id);
            let name = description(issuer, id);
            let label = v_flex()
                .flex_1()
                .min_w_0()
                .child(name.to_owned())
                .children((id != name).then(|| hint(id.clone(), window, cx)));
            let row = h_flex()
                .gap(Space::Medium)
                .child(look::checkbox(checked, window, cx))
                .child(label)
                .children(required.then(|| hint("Required", window, cx)));
            let id_in_list = SharedString::from(format!("oauth-scope-{index}"));
            rows = rows.child(
                look::list_row(id_in_list, RowSize::Large)
                    .listed(name.to_owned())
                    .chosen(checked)
                    .wraps()
                    .off(required)
                    .child(row)
                    .on_click(self.press(Action::Set(vec![id.clone()], !checked))),
            );
        }
        rows
    }
}
