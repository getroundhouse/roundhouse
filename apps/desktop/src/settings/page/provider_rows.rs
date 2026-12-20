//! The hub and a project show the same connections with different columns.
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Pixels, Styled as _, Window, div, px};
use look::{IconSize, IconSizing as _, Lined as _, RowSize, Space, Type, Typeset as _};
use protocol::client::providers::Configurations;
use protocol::model::{ConfiguredProvider, ProviderStatus};

pub(super) use super::rows::{select, setting};

fn detail(text: impl Into<String>, window: &Window, cx: &App) -> Div {
    div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(text.into())
}

fn fields<'a>(list: &'a Configurations, p: &ConfiguredProvider) -> impl Iterator<Item = (&'a str, &'a str)> {
    list.info(&p.name).into_iter().flat_map(|info| std::iter::once(&info.first).chain(info.second.as_ref())).filter_map(
        |field| {
            let value = field.value.trim();
            let label = field.label.trim();
            if value.is_empty() || value.chars().any(char::is_control) {
                return None;
            }
            Some((if label.chars().any(char::is_control) { "" } else { label }, value))
        },
    )
}

pub(super) fn details(list: &Configurations, p: &ConfiguredProvider, labels: bool) -> Option<String> {
    let parts = fields(list, p)
        .map(|(label, value)| if labels && !label.is_empty() { format!("{label}  {value}") } else { value.to_owned() })
        .collect::<Vec<_>>();
    (!parts.is_empty()).then(|| parts.join("  ·  "))
}

pub(super) fn choice(list: &Configurations, p: &ConfiguredProvider) -> String {
    let label = p.label();
    details(list, p, false).map_or_else(|| label.to_string(), |info| format!("{label}  ·  {info}"))
}

fn kind(provider: &ConfiguredProvider) -> Option<&str> {
    provider.kind.as_deref().map(|s| match s {
        "aws" => "AWS",
        "microsandbox" => "Microsandbox",
        "local" => "Local",
        other => other,
    })
}

pub(super) fn summary(list: &Configurations, p: &ConfiguredProvider) -> client_ui::collections::Connection {
    let (name, _) = identity(list, p, false);
    let kind = (!p.name.is_local()).then(|| kind(p).unwrap_or("Unknown type").to_owned());
    let mut details = Vec::new();
    for (label, value) in fields(list, p) {
        let mut key = if label.is_empty() { "Detail" } else { label }.to_owned();
        if details.iter().any(|(k, _)| k == &key) {
            key.push_str(" 2");
        }
        details.push((key, value.to_owned()));
    }
    client_ui::collections::Connection {
        id: p.name.to_string(),
        name,
        kind,
        fields: details,
        status: connection(p.status),
    }
}

pub(super) fn identity(list: &Configurations, provider: &ConfiguredProvider, labels: bool) -> (String, Option<String>) {
    let kind = kind(provider);
    let mut title = provider.label().to_owned();
    let mut subtitle = kind.map(str::to_owned);
    if provider.name.is_local() {
        subtitle = Some("On this hub".into());
    } else if let Some(kind) = kind
        && title.eq_ignore_ascii_case(kind)
    {
        if provider.settings.as_ref().is_none_or(|s| s.label.is_none()) {
            kind.clone_into(&mut title);
        }
        subtitle = None;
    }
    if let Some(info) = details(list, provider, labels) {
        subtitle = Some(match subtitle {
            Some(kind) => format!("{kind}  ·  {info}"),
            None => info,
        });
    }
    (title, subtitle)
}

pub(super) fn connection(status: ProviderStatus) -> &'static str {
    match status {
        ProviderStatus::Connected => "Connected",
        ProviderStatus::Connecting => "Connecting",
        ProviderStatus::Failed => "Failed",
        ProviderStatus::Disconnected => "Disconnected",
        ProviderStatus::Unknown => "Unknown",
    }
}

pub(super) fn warning_icon(label: &str, window: &Window, cx: &App) -> Option<Icon> {
    matches!(label, "Failed" | "Build failed" | "Test failed" | "Disconnected")
        .then(|| Icon::new(Lucide::TriangleAlert).sized(IconSize::Regular, window).text_color(look::colors(cx).warning))
}

pub(super) fn status_icon(label: &str, window: &Window, cx: &App) -> Option<Icon> {
    let c = look::colors(cx);
    match label {
        "Ready" | "Connected" | "Test passed" => {
            Some(Icon::new(Lucide::CircleCheck).sized(IconSize::Regular, window).text_color(c.done))
        }
        _ => warning_icon(label, window, cx),
    }
}

pub(super) fn status(label: &str, window: &Window, cx: &App) -> Div {
    let c = look::colors(cx);
    let icon = status_icon(label, window, cx);
    let ink = if icon.is_some() { c.text } else { c.text_muted };
    h_flex().min_w_0().gap(Space::Small).children(icon).child(div().truncate().text_color(ink).child(label.to_owned()))
}

pub(super) fn connection_in_list(state: ProviderStatus, window: &Window, cx: &App) -> Div {
    let label = connection(state);
    if state == ProviderStatus::Connected {
        div().text_color(look::colors(cx).text).child(label)
    } else {
        status(label, window, cx)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Columns {
    wide: bool,
    end: Pixels,
}

impl Columns {
    pub(super) fn connections(width: Pixels) -> Self {
        // Leave room for the warning and “Disconnected” at both widths.
        Self { wide: width >= px(570.0), end: px(136.0) }
    }

    pub(super) fn headings(self, window: &Window, cx: &App) -> Div {
        let head =
            h_flex().px(Space::Medium).pb(Space::Medium).line_under(cx).child(detail("Provider", window, cx).flex_1());
        let arrow = px(16.0) + Space::Medium.size();
        head.children(self.wide.then(|| detail("Available to", window, cx).w(px(204.0))))
            .child(detail("Status", window, cx).w(self.end + arrow))
    }
}

pub(super) fn row_with_status(
    list: &Configurations,
    provider: &ConfiguredProvider,
    (middle, state): (String, Div),
    columns: Columns,
    window: &Window,
    cx: &App,
    open: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let Columns { wide, end } = columns;
    let (title, kind) = identity(list, provider, false);
    let c = look::colors(cx);
    let icon = if provider.name.is_local() { Lucide::HardDrive } else { Lucide::Server };
    let labels = v_flex()
        .flex_1()
        .min_w_0()
        .gap(Space::XSmall)
        .child(div().emphasis().truncate().child(title.clone()))
        .children(kind.map(|kind| detail(kind, window, cx).truncate()));
    let labels = if wide { labels } else { labels.child(detail(middle.clone(), window, cx).truncate()) };
    let cells = h_flex()
        .gap(Space::Medium)
        .flex_1()
        .min_w_0()
        .child(Icon::new(icon).sized(IconSize::Large, window).text_color(c.text_muted))
        .child(labels)
        .children(wide.then(|| div().w(px(192.0)).truncate().child(middle)))
        .child(div().w(end).child(state))
        .child(Icon::new(Lucide::ChevronRight).sized(IconSize::Regular, window).text_color(c.text_faint));
    let row = look::list_row(format!("provider-{}", provider.name), RowSize::Large)
        .link(title)
        .wraps()
        .on_click(open)
        .child(cells);
    div().relative().child(row).child(div().absolute().bottom_0().w_full().line_under(cx))
}

#[cfg(test)]
mod tests {
    use client_core::records::HubRecords;
    use protocol::model::{Observation, Observed, ProviderDeclaration, ProviderSettings, Records, Rev};
    use protocol::provider::{ProviderDetail, ProviderInfo};

    use super::*;

    #[test]
    fn connections_with_the_same_label_and_kind_keep_their_own_details_when_offline() {
        let mut held = HubRecords::default();
        let provider = |id: &str| ConfiguredProvider {
            name: id.into(),
            kind: Some("aws".into()),
            settings: Some(ProviderSettings { label: Some("Builds".into()), ..Default::default() }),
            is_default: false,
            status: ProviderStatus::Disconnected,
            rev: Rev::new(1),
        };
        let west = provider("a");
        let east = provider("b");
        let declaration = |p: &ConfiguredProvider, region: &str| Observation::ProviderDeclared {
            name: p.name.clone(),
            rev: Rev::new(2),
            declaration: Observed::AsOf {
                as_of_ms: 500,
                value: ProviderDeclaration {
                    info: Some(ProviderInfo {
                        first: ProviderDetail { label: "Account".into(), value: "Engineering".into() },
                        second: Some(ProviderDetail { label: "Region".into(), value: region.into() }),
                    }),
                    capabilities: protocol::provider::Capabilities::default(),
                    environment: protocol::provider::WorkerEnvironment::default(),
                },
            },
        };
        held.apply_list(Records {
            providers: vec![west.clone(), east.clone()],
            observations: vec![declaration(&west, "west"), declaration(&east, "east")],
            rev: Rev::new(2),
            ..Records::default()
        });
        let list = held.snapshot().provider_configurations();
        assert_eq!(choice(&list, &west), "Builds  ·  Engineering  ·  west");
        assert_eq!(choice(&list, &east), "Builds  ·  Engineering  ·  east");
        assert_eq!(details(&list, &east, true).as_deref(), Some("Account  Engineering  ·  Region  east"));
    }
}
