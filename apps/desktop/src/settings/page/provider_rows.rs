//! The hub and a project show the same connections with different columns.
use client_core::records::Snapshot;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{IconSize, IconSizing as _, Lined as _, RowSize, Space, Type, Typeset as _};
use protocol::model::{ConfiguredProvider, ProviderStatus};

pub(super) use super::rows::{select, setting};

fn detail(text: impl Into<String>, window: &Window, cx: &App) -> Div {
    div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(text.into())
}

pub(super) fn ordered(providers: &[ConfiguredProvider]) -> Vec<&ConfiguredProvider> {
    let mut list = providers.iter().collect::<Vec<_>>();
    list.sort_by_cached_key(|p| (!p.is_default, p.label().to_lowercase()));
    list
}

pub(super) fn details(records: &Snapshot, p: &ConfiguredProvider, labels: bool) -> Option<String> {
    let info = records.provider_info(&p.name)?;
    let parts = std::iter::once(&info.first)
        .chain(info.second.as_ref())
        .filter_map(|field| {
            let value = field.value.trim();
            let label = field.label.trim();
            if value.is_empty() || value.chars().any(char::is_control) {
                return None;
            }
            Some(if labels && !label.is_empty() && !label.chars().any(char::is_control) {
                format!("{label}  {value}")
            } else {
                value.to_string()
            })
        })
        .collect::<Vec<_>>();
    (!parts.is_empty()).then(|| parts.join("  ·  "))
}

pub(super) fn choice(records: &Snapshot, p: &ConfiguredProvider) -> String {
    let label = p.label();
    details(records, p, false).map_or_else(|| label.to_string(), |info| format!("{label}  ·  {info}"))
}

pub(super) fn identity(records: &Snapshot, provider: &ConfiguredProvider, labels: bool) -> (String, Option<String>) {
    let kind = provider.kind.as_deref().map(|s| match s {
        "aws" => "AWS",
        "microsandbox" => "Microsandbox",
        "local" => "Local",
        other => other,
    });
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
    if let Some(info) = details(records, provider, labels) {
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

pub(super) fn status_icon(label: &str, window: &Window, cx: &App) -> Option<Icon> {
    let c = look::colors(cx);
    let (id, ink) = match label {
        "Ready" | "Connected" | "Test passed" => (Lucide::CircleCheck, c.done),
        "Failed" | "Build failed" | "Test failed" | "Disconnected" => (Lucide::TriangleAlert, c.warning),
        _ => return None,
    };
    Some(Icon::new(id).sized(IconSize::Regular, window).text_color(ink))
}

pub(super) fn status(label: &str, window: &Window, cx: &App) -> Div {
    let c = look::colors(cx);
    let icon = status_icon(label, window, cx);
    let ink = if icon.is_some() { c.text } else { c.text_muted };
    h_flex().min_w_0().gap(Space::Small).children(icon).child(div().truncate().text_color(ink).child(label.to_owned()))
}

pub(super) fn headings(project: bool, wide: bool, window: &Window, cx: &App) -> Div {
    let (middle, end) = if project { ("Workspace size", "Base image") } else { ("Available to", "Status") };
    let head =
        h_flex().px(Space::Medium).pb(Space::Medium).line_under(cx).child(detail("Provider", window, cx).flex_1());
    if wide {
        head.child(detail(middle, window, cx).w(px(204.0))).child(detail(end, window, cx).w(px(164.0)))
    } else {
        head.child(detail(end, window, cx).w(px(135.0)))
    }
}

pub(super) fn row(
    records: &Snapshot,
    provider: &ConfiguredProvider,
    (middle, state): (String, &str),
    wide: bool,
    window: &Window,
    cx: &App,
    open: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let (title, kind) = identity(records, provider, false);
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
        .child(div().w(px(if wide { 136.0 } else { 107.0 })).child(status(state, window, cx)))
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
        let records = held.snapshot();
        assert_eq!(choice(&records, &west), "Builds  ·  Engineering  ·  west");
        assert_eq!(choice(&records, &east), "Builds  ·  Engineering  ·  east");
        assert_eq!(details(&records, &east, true).as_deref(), Some("Account  Engineering  ·  Region  east"));
    }
}
