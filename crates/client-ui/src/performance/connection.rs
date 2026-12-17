//! What the selected hub can use, what's open, and the changes up to the selected moment.

use std::sync::Arc;
use std::time::Duration;

use client_core::diagnostics::{IpVersion, Path};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    App, Div, InteractiveElement as _, ParentElement as _, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, TestSupportExt as _, Window, div,
};
use look::{Corner, EDGE, IconSize, IconSizing as _, Lined as _, Shaped as _, Space, Strength, Type, Typeset as _};

use super::metrics::{Reading, column};
use super::route::Destination;

/// Ages are relative to the right edge of the graph.
pub(crate) type Change = (Duration, &'static str);

/// The timeline is oldest first. Show the two latest events at the cursor, newest first.
pub(crate) fn recent(changes: &[Change], selected: Option<usize>) -> impl Iterator<Item = Change> + '_ {
    let start = changes.partition_point(|(age, _)| column(*age).is_none());
    let visible = &changes[start..];
    let end =
        selected.map_or(visible.len(), |at| visible.partition_point(|(age, _)| column(*age).is_some_and(|i| i <= at)));
    visible[..end].iter().rev().take(2).copied()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    Local,
    Direct(Option<IpVersion>),
    PeerWifi,
    Relay,
}

impl Route {
    fn name(self) -> &'static str {
        match self {
            Self::Local => "This computer",
            Self::Direct(Some(IpVersion::V4)) => "Direct IP · IPv4",
            Self::Direct(Some(IpVersion::V6)) => "Direct IP · IPv6",
            Self::Direct(None) => "Direct IP",
            Self::PeerWifi => "Peer-to-peer Wi-Fi",
            Self::Relay => "Relay",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::Local => IconName::AppWindow,
            Self::Direct(_) => IconName::Link,
            Self::PeerWifi => IconName::Wifi,
            Self::Relay => IconName::Server,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    InUse,
    Standby,
    Available,
    Unknown,
    Connecting,
    Disconnected,
    Unreachable,
}

impl Status {
    fn name(self) -> &'static str {
        match self {
            Self::InUse => "In use",
            Self::Standby => "Standby",
            Self::Available => "Available",
            Self::Unknown => "Unknown",
            Self::Connecting => "Connecting",
            Self::Disconnected => "Disconnected",
            Self::Unreachable => "Unreachable",
        }
    }

    fn open(selected: bool, open: bool) -> Self {
        if selected {
            Self::InUse
        } else if open {
            Self::Standby
        } else {
            Self::Available
        }
    }
}

pub(crate) struct Connection {
    pub(crate) hub: SharedString,
    pub(crate) paths: Vec<(Route, Status)>,
    pub(crate) relay: Option<Arc<str>>,
    pub(crate) hint: Option<&'static str>,
    pub(crate) reconnects: u64,
    pub(crate) idle: &'static str,
}

impl Connection {
    pub(super) fn at(destination: Destination<'_>, reading: Reading) -> Self {
        let (name, paths) = match destination {
            Destination::Paired { name, .. } if reading.path == Some(Path::Loopback) => {
                (name, vec![(Route::Local, Status::InUse)])
            }
            Destination::Here(name) => {
                let status = Status::open(reading.path == Some(Path::Loopback), false);
                (name, vec![(Route::Local, status)])
            }
            Destination::Paired { name, relay } => {
                let direct = match reading.path {
                    Some(Path::Direct(family)) => (Route::Direct(Some(family)), Status::InUse),
                    Some(Path::Loopback | Path::Relay) | None => {
                        (Route::Direct(reading.direct), Status::open(false, reading.direct.is_some()))
                    }
                };
                let mut paths = vec![direct];
                let selected = reading.path == Some(Path::Relay);
                if relay || selected || reading.relay.is_some() {
                    paths.push((Route::Relay, Status::open(selected, reading.relay.is_some())));
                }
                (name, paths)
            }
        };
        let idle = match reading.round {
            None => "Waiting for readings from",
            Some(0) => "Waiting for",
            Some(_) if reading.connected => "Connected to",
            Some(_) => "Reconnecting to",
        };
        Self {
            hub: name.to_owned().into(),
            paths,
            relay: reading.relay,
            hint: None,
            reconnects: reading.reconnects,
            idle,
        }
    }

    pub(super) fn details(&self, changes: &[Change], selected: Option<usize>, window: &Window, cx: &App) -> Div {
        let sending = self.paths.iter().find(|(_, status)| *status == Status::InUse).map(|(route, _)| *route);
        let (state, via) = match sending {
            Some(Route::Direct(_) | Route::PeerWifi) => ("Connected directly to", None),
            Some(Route::Relay) => ("Connected to", Some("via relay")),
            Some(Route::Local) => ("Connected to", None),
            None => (self.idle, None),
        };
        let hub = div().min_w_0().truncate().emphasis().text_color(look::colors(cx).text).child(self.hub.clone());
        let destination = h_flex()
            .id("connection-destination")
            .role(Role::Label)
            .aria_label(format!("{state} {}{}", self.hub, via.map_or_default(|text| format!(" {text}"))))
            .test_support()
            .gap(Space::XSmall)
            .child(div().flex_none().child(state))
            .child(hub)
            .children(via.map(|label| div().flex_none().child(label)));
        let rows = self.paths.iter().map(|&(route, status)| path(route, status, self.relay.as_deref(), window, cx));
        let top = v_flex().gap(Space::Small).child(destination).child(v_flex().children(rows));
        v_flex()
            .gap(Space::XSmall)
            .child(top)
            .children(self.hint.map(|hint| div().whitespace_normal().child(hint)))
            .child(self.history(changes, selected, window, cx))
    }

    fn history(&self, events: &[Change], selected: Option<usize>, window: &Window, cx: &App) -> Div {
        let count = match self.reconnects {
            1 => "1 reconnect".to_owned(),
            n => format!("{n} reconnects"),
        };
        let heading = h_flex().justify_between().child(div().emphasis().child("Recent changes")).child(count);
        // Reserve two lines so the heading stays put as changes arrive.
        let height = Type::Detail.default_lines(window) * 3.0 + Space::XSmall.size() * 2.0 + Space::Small.size() + EDGE;
        let changes = v_flex().min_h(height).gap(Space::XSmall).line_over(cx).pt(Space::Small).child(heading);
        let mut recent = recent(events, selected).peekable();
        if recent.peek().is_none() {
            return changes.child("No changes in the last 5 s");
        }
        changes.children(recent.map(|(age, what)| {
            h_flex()
                .gap(Space::Small)
                .justify_between()
                .child(div().min_w_0().whitespace_normal().text_color(look::colors(cx).text).child(what))
                .child(div().flex_none().child(format!("{:.1} s ago", age.as_secs_f32())))
        }))
    }
}

fn path(route: Route, status: Status, relay: Option<&str>, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let mut row = h_flex().gap(Space::Small).px(Space::Small).py(Space::XSmall).corners(Corner::Control);
    let mut label = div().flex_1().child(route.name());
    if status == Status::InUse {
        row = row.bg(Strength::XSoft.of(colors.current)).emphasis().text_color(colors.current);
    } else {
        label = label.text_color(colors.text);
    }
    let row = row.child(Icon::new(route.icon()).sized(IconSize::Regular, window)).child(label).child(status.name());
    let (Route::Relay, Some(host)) = (route, relay) else { return row };
    let indent = IconSize::Regular.size(window) + Space::Small.size() * 2.0;
    let host = div()
        .id("relay-hostname")
        .role(Role::Label)
        .aria_label(host.to_owned())
        .test_support()
        .pl(indent)
        .whitespace_normal()
        .child(host.to_owned());
    v_flex().child(row).child(host)
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::time::Instant;

    use client_core::diagnostics::{ConnectionReading, Network, Pending};
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Context, IntoElement, Render, TestAppContext, px};
    use look::Combination;

    use super::*;
    use crate::performance::card::View;
    use crate::performance::history::{Plot, SPAN};
    use crate::performance::metrics::{History, Sample};
    use crate::performance::popover::{self, StatsArea};
    use crate::performance::usage::Usage;

    const HOST: &str = "euc1.relay.getroundhouse.dev";
    const CUSTOM: &str = "a-long-custom-relay-name-at-the-edge-of-the-network.example.org:8443";
    const HUB: Destination<'_> = Destination::Paired { name: "Studio", relay: true };

    fn frames() -> Plot {
        Plot::new(&VecDeque::new(), None, Usage::default(), Duration::ZERO)
    }

    #[test]
    fn the_latest_change_at_the_cursor_comes_first_and_later_switches_stay_hidden() {
        let ms = Duration::from_millis;
        let changes = [(ms(5000), "old"), (ms(4100), "relay"), (ms(2000), "direct"), (ms(1999), "relay")];
        assert!(recent(&changes, None).eq([changes[3], changes[2]]));
        assert!(recent(&changes, Some(29)).eq([changes[2], changes[1]]));
        assert!(recent(&changes, Some(0)).next().is_none());
        assert!(recent(&[], None).next().is_none());
    }

    #[test]
    fn a_switch_keeps_the_rows_in_place_and_only_a_new_connection_counts_as_a_reconnect() {
        let now = Instant::now();
        let ms = Duration::from_millis;
        let mut history = History::default();
        let relay = Network { path: Some(Path::Relay), relay: Some(HOST.into()), ..Network::default() };
        let v4 = IpVersion::V4;
        let direct = Network { path: Some(Path::Direct(v4)), direct: Some(v4), ..relay.clone() };
        let both = Network { direct: Some(v4), ..relay.clone() };
        for (age, round, network) in [
            (800, 2, Some(relay.clone())),
            (700, 2, Some(both)),
            (500, 2, Some(direct)),
            (300, 2, None),
            (100, 3, Some(relay)),
        ] {
            let connection = ConnectionReading { round, connected: network.is_some(), network };
            let (_, redraw) =
                history.push(Sample { at: now.checked_sub(ms(age)).unwrap(), connection, pending: Pending::default() });
            assert_eq!(redraw, age != 800);
        }
        let plot = history.snapshot(frames(), &[], now);
        let at = |age| Connection::at(HUB, plot.reading(column(ms(age))));
        let direct = Route::Direct(Some(v4));
        let relay = (Route::Relay, Status::InUse);
        assert_eq!(at(800).paths, [(Route::Direct(None), Status::Available), relay]);
        assert_eq!(at(700).paths, [(direct, Status::Standby), relay]);
        assert_eq!(at(500).paths, [(direct, Status::InUse), (Route::Relay, Status::Standby)]);
        assert_eq!(at(500).relay.as_deref(), Some(HOST));
        assert_eq!(at(300).idle, "Reconnecting to");
        assert_eq!(at(300).reconnects, 0);
        assert_eq!(at(300).relay, None);
        assert!(at(300).paths.iter().all(|(_, status)| *status == Status::Available));
        assert_eq!(at(100).reconnects, 1);
        assert_eq!(
            plot.changes,
            [(ms(500), "Switched to direct IP"), (ms(300), "Lost direct IP"), (ms(100), "Reconnected via relay"),]
        );
        assert!(recent(&plot.changes, column(ms(500))).eq([plot.changes[0]]));
        assert!(history.snapshot(frames(), &[], now + SPAN).changes.is_empty());
    }

    #[test]
    fn the_first_connection_starts_at_zero_and_each_new_connection_increments_the_count() {
        let start = Instant::now();
        let mut history = History::default();
        let mut sample = Sample { at: start, connection: ConnectionReading::default(), pending: Pending::default() };
        history.push(sample.clone());
        for round in 1..=2 {
            sample.at += Duration::from_millis(100);
            sample.connection = ConnectionReading { round, connected: true, network: None };
            history.push(sample.clone());
            let plot = history.snapshot(frames(), &[], sample.at);
            let hub = Connection::at(Destination::Paired { name: "Studio", relay: false }, plot.reading(None));
            assert_eq!(hub.idle, "Connected to");
            assert_eq!(hub.paths, [(Route::Direct(None), Status::Available)]);
            assert_eq!(hub.reconnects, round - 1);
            assert_eq!(plot.changes.last().unwrap().1, if round == 1 { "Connected" } else { "Reconnected" });
        }
    }

    #[test]
    fn a_recent_change_expires_in_a_quiet_window() {
        let mut history = History::default();
        let mut sample =
            Sample { at: Instant::now(), connection: ConnectionReading::default(), pending: Pending::default() };
        assert!(!history.push(sample.clone()).1);
        sample.at += Duration::from_millis(100);
        sample.connection = ConnectionReading { round: 1, connected: true, network: None };
        assert!(history.push(sample.clone()).1);
        sample.at += SPAN;
        assert!(history.push(sample.clone()).1);
        assert!(history.snapshot(frames(), &[], sample.at).changes.is_empty());
        sample.at += Duration::from_millis(100);
        assert!(!history.push(sample).1);
    }

    struct Pane(View);

    impl Render for Pane {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let hub = Connection::at(HUB, self.0.plot.reading(self.0.selected));
            div().w(px(351.0)).child(popover::draw(&self.0, Some(hub), window, cx))
        }
    }

    fn check_host(cx: &mut TestAppContext, device: Combination, path: Path, host: &'static str) {
        cx.update(gpui_kit::init);
        cx.update(|cx| look::apply(device, cx));
        let (_, cx) = cx.add_window_view(|window, cx| {
            device.give_to(window);
            let mut plot = History::default().snapshot(frames(), &[], cx.background_executor().now());
            *plot.readings.last_mut().unwrap() =
                Some(Reading { path: Some(path), relay: Some(host.into()), ..Reading::default() });
            Pane(View::new(StatsArea::Connection, plot, None, cx))
        });
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            let name = window.find("relay-hostname");
            assert_eq!(name.label(), Some(host));
            let destination = window.find("connection-destination");
            if host == CUSTOM {
                assert_eq!(destination.label(), Some("Connected directly to Studio"));
                assert!(name.bounds().size.height > destination.bounds().size.height);
                assert!(name.bounds().right() <= px(351.0));
            } else {
                assert_eq!(destination.label(), Some("Connected to Studio via relay"));
            }
        });
    }

    #[gpui_kit::test]
    fn the_full_backup_hostname_wraps_on_a_narrow_phone_without_tapping(cx: &mut TestAppContext) {
        check_host(cx, Combination::PHONE, Path::Direct(IpVersion::V6), CUSTOM);
    }

    #[gpui_kit::test]
    fn the_full_active_relay_hostname_shows_on_desktop_without_hovering(cx: &mut TestAppContext) {
        check_host(cx, Combination::COMPUTER, Path::Relay, HOST);
    }
}
