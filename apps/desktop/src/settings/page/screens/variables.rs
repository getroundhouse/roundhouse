use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    Anchor, App, Div, InteractiveElement as _, ParentElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};
use look::{ButtonKind, ControlSize, Lined as _, Space, Type, Typeset as _};
use protocol::client::providers::Configurations;
use protocol::model::{ConfiguredProvider, HubId, ProjectId, ProviderName, WorkspaceScripts};

use super::choices::Choices;

pub struct ScriptContext<'a> {
    pub providers: Result<&'a Configurations, &'a str>,
    pub project_id: &'a ProjectId,
    pub project_name: &'a str,
    pub hub_id: &'a HubId,
    pub hub_name: &'a str,
    pub preferred: Option<&'a ProviderName>,
}

impl ScriptContext<'_> {
    pub(super) fn variables(
        &self,
        preview: Option<&ProviderName>,
        choose: impl Fn(ProviderName, &mut App) + Clone + 'static,
        window: &Window,
        cx: &App,
    ) -> Div {
        let list = match self.providers {
            Ok(list) => list,
            Err(message) => return div().child(message.to_owned()),
        };
        let providers = super::navigation::ordered(&list.items)
            .into_iter()
            .filter(|p| p.available_to(self.project_id))
            .collect::<Vec<_>>();
        let active = preview_for(&providers, preview, self.preferred);
        let label = active.map_or("No providers available", ConfiguredProvider::label);
        let names = Choices::new(list, providers.iter().copied(), active.map(|p| &p.name));
        let select = look::button("preview-provider", ButtonKind::Quiet, ControlSize::Regular, label.to_owned())
            .gives_way()
            .off(names.len() < 2)
            .menu(Anchor::TopRight, move |menu, _, _| {
                let choose = choose.clone();
                names.append(menu, move |id, _, cx| choose(id, cx))
            });
        let labels = h_flex()
            .gap(Space::Medium)
            .typeset(Type::Detail, window)
            .text_color(look::colors(cx).text_muted)
            .child(div().w(KEY).flex_none().child("Variable"))
            .child(h_flex().min_w_0().child("Preview for").child(select));
        let row = |(key, value)| pair(key, value, window, cx);
        let project =
            WorkspaceScripts::project_variables(self.project_id, self.project_name, self.hub_id, self.hub_name);
        let shared = v_flex().gap(Space::XSmall).children(project.into_iter().map(row));
        let connection = active.map(|p| {
            let values =
                WorkspaceScripts::provider_variables(&p.name, p.label(), p.kind.as_deref().unwrap_or_default());
            v_flex().gap(Space::XSmall).children(values.into_iter().map(row))
        });
        v_flex()
            .pt(Space::Small)
            .pb(Space::Large)
            .line_over(cx)
            .line_under(cx)
            .gap(Space::Medium)
            .child(labels)
            .child(shared)
            .children(connection)
    }
}

fn preview_for<'a>(
    available: &[&'a ConfiguredProvider],
    preview: Option<&ProviderName>,
    preferred: Option<&ProviderName>,
) -> Option<&'a ConfiguredProvider> {
    let find = |name: &ProviderName| available.iter().copied().find(|p| &p.name == name);
    preview
        .and_then(find)
        .or_else(|| preferred.and_then(find))
        .or_else(|| available.iter().copied().find(|p| p.is_default))
        .or_else(|| available.first().copied())
}

// Fits the longest variable name with its copy button.
const KEY: gpui_kit::Pixels = px(219.0);

fn pair(key: &'static str, value: &str, window: &Window, cx: &App) -> impl gpui_kit::IntoElement + use<> {
    let name =
        h_flex().w(KEY).flex_none().justify_between().child(div().typeset_code(window, cx).child(key)).children(
            look::copy_button_shown_while_over(key, format!("key-{key}"), key, "Copy variable name", window, cx),
        );
    let data = h_flex()
        .min_w_0()
        .flex_1()
        .gap(Space::Small)
        .child(
            div()
                .min_w_0()
                .typeset_code(window, cx)
                .truncate()
                .text_color(look::colors(cx).text_muted)
                .child(value.to_owned()),
        )
        .children(look::copy_button_shown_while_over(
            key,
            format!("value-{key}"),
            value.to_owned(),
            "Copy value",
            window,
            cx,
        ));
    h_flex().group(key).id(key).test_support().gap(Space::Medium).child(name).child(data)
}

#[cfg(test)]
mod tests {
    use protocol::model::{ProviderSettings, ProviderStatus, Rev};

    use super::*;

    fn provider(id: &str, label: &str, is_default: bool) -> ConfiguredProvider {
        ConfiguredProvider {
            name: id.into(),
            kind: Some("microsandbox".into()),
            settings: Some(ProviderSettings { label: Some(label.into()), ..Default::default() }),
            status: ProviderStatus::Connected,
            is_default,
            rev: Rev::new(1),
        }
    }

    #[test]
    fn preview_precedes_project_then_hub_without_reordering_or_confusing_identical_names() {
        let mut saved = [
            provider("second", "Linux", true),
            provider("local", "Local", false),
            provider("first", "Linux", false),
            provider("farm", "build farm", false),
        ];
        let ordered = super::super::navigation::ordered;
        let ids = |list: &[ConfiguredProvider]| ordered(list).iter().map(|p| p.name.to_string()).collect::<Vec<_>>();
        assert_eq!(ids(&saved), ["local", "farm", "first", "second"]);
        let list = ordered(&saved);
        let (first, second, local) = (&saved[2].name, &saved[0].name, &saved[1].name);
        assert_eq!(preview_for(&list, None, None).unwrap().name, *second);
        assert_eq!(preview_for(&list, None, Some(first)).unwrap().name, *first);
        assert_eq!(preview_for(&list, Some(local), Some(first)).unwrap().name, *local);
        assert_eq!(preview_for(&list[1..], Some(local), Some(first)).unwrap().name, *first);
        assert!(preview_for(&[], Some(local), Some(first)).is_none());
        assert!(saved[0].is_default);
        saved[0].is_default = false;
        saved[2].is_default = true;
        assert_eq!(ids(&saved), ["local", "farm", "first", "second"]);
    }
}
