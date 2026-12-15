use client_core::diagnostics::Path;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    App, Div, InteractiveElement as _, ParentElement as _, Role, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div,
};
use look::{IconSize, IconSizing as _, Input, Space, Tooltipped as _, Typeset as _};

use super::card::View;
use super::metrics::Reading;
use super::readings::value;

pub(super) fn name(path: Option<Path>) -> &'static str {
    match path {
        Some(Path::DirectV4) => "Direct · IPv4",
        Some(Path::DirectV6) => "Direct · IPv6",
        Some(Path::Loopback) => "Loopback",
        Some(Path::Relay) => "Relay",
        None => "—",
    }
}

fn relay_name(host: &str) -> &str {
    host.strip_suffix(".relay.getroundhouse.dev")
        .filter(|region| !region.is_empty() && !region.contains('.'))
        .unwrap_or(host)
}

pub(super) fn line(view: &View, net: &Reading, window: &Window, cx: &App) -> Div {
    let reconnects = value("Reconnects", Some(view.plot.reconnects.to_string()), cx).flex_none();
    let mut line = h_flex().justify_between().gap(Space::XSmall);
    let Some(host) = net.relay.as_deref() else {
        return line.child(name(net.path)).child(reconnects);
    };
    let backup = net.path != Some(Path::Relay);
    if backup {
        line = line.child(div().flex_none().child(name(net.path)));
    }
    let name = relay_name(host);
    let relay = h_flex()
        .id("network-relay")
        .test_support()
        .gap(Space::XSmall)
        .min_w_0()
        .child(div().flex_none().child("Relay"))
        .child(div().min_w_0().truncate().emphasis().text_color(look::colors(cx).text).child(name.to_owned()));
    if Input::of(window) == Input::Pointer {
        return line.child(relay.says(host.to_owned(), window)).child(reconnects);
    }
    let expanded = view.relay_expanded(cx);
    let arrow = if expanded { IconName::ChevronUp } else { IconName::ChevronDown };
    let control = view.clone();
    let relay = relay
        .role(Role::Button)
        .aria_label(format!("Relay {name}"))
        .aria_expanded(expanded)
        .on_click(move |_, _, cx| control.toggle_relay(cx))
        .child(Icon::new(arrow).sized(IconSize::Small, window));
    let line = line.child(relay).child(reconnects);
    if !expanded {
        return line;
    }
    let host = div()
        .id("relay-hostname")
        .role(Role::Label)
        .aria_label(host.to_owned())
        .test_support()
        .min_w_0()
        .whitespace_normal()
        .emphasis()
        .text_color(look::colors(cx).text)
        .child(host.to_owned());
    let heading = v_flex().child(line);
    if backup {
        heading.child(h_flex().gap(Space::XSmall).child(div().flex_none().child("Backup relay")).child(host))
    } else {
        heading.child(host)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::time::Duration;

    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Context, IntoElement, Modifiers, Render, TestAppContext, VisualTestContext, px};
    use look::Combination;

    use super::*;
    use crate::performance::history::Plot;
    use crate::performance::metrics::History;
    use crate::performance::popover::{self, StatsArea};
    use crate::performance::usage::Usage;

    const HOST: &str = "euc1.relay.getroundhouse.dev";
    const CUSTOM: &str = "a-long-custom-relay-name-at-the-edge-of-the-network.example.org:8443";

    #[test]
    fn only_roundhouse_relays_use_the_region_as_their_short_name() {
        assert_eq!(relay_name(HOST), "euc1");
        for host in [CUSTOM, "east.custom.relay.getroundhouse.dev", "example.org:8443", "[::1]:8080"] {
            assert_eq!(relay_name(host), host);
        }
    }

    struct NetworkPane(View);

    impl Render for NetworkPane {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().w(px(351.0)).child(popover::draw(&self.0, window, cx))
        }
    }

    fn open<'a>(
        cx: &'a mut TestAppContext,
        device: Combination,
        path: Path,
        host: &'static str,
    ) -> &'a mut VisualTestContext {
        cx.update(gpui_kit::init);
        cx.update(|cx| look::apply(device, cx));
        let (_, cx) = cx.add_window_view(|window, cx| {
            device.give_to(window);
            let frames = Plot::new(&VecDeque::new(), None, Usage::default(), Duration::ZERO);
            let mut plot = History::default().snapshot(frames, &[], cx.background_executor().now());
            *plot.readings.last_mut().unwrap() =
                Some(Reading { path: Some(path), relay: Some(host.into()), ..Reading::default() });
            NetworkPane(View::new(StatsArea::Network, plot, None, cx))
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx
    }

    #[gpui_kit::test]
    fn tapping_relay_shows_the_whole_custom_name_across_lines_then_hides_it(cx: &mut TestAppContext) {
        let cx = open(cx, Combination::PHONE, Path::DirectV6, CUSTOM);
        cx.update(|window, cx| {
            let relay = window.find("network-relay");
            assert_eq!(relay.expanded(), Some(false));
            assert!(window.try_find("relay-hostname").is_none());

            window.click("network-relay", cx);
            window.draw(cx).clear(cx);
            let host = window.find("relay-hostname");
            assert_eq!(window.find("network-relay").expanded(), Some(true));
            assert_eq!(host.label(), Some(CUSTOM));
            assert!(host.bounds().size.height > relay.bounds().size.height);
            assert!(host.bounds().right() <= px(351.0));

            window.click("network-relay", cx);
            window.draw(cx).clear(cx);
            assert!(window.try_find("relay-hostname").is_none());
        });
    }

    #[gpui_kit::test]
    fn hovering_over_the_relay_shows_its_hostname_until_the_pointer_leaves(cx: &mut TestAppContext) {
        let cx = open(cx, Combination::COMPUTER, Path::Relay, HOST);
        let over = cx.update(|window, _| window.find("network-relay").bounds().center());
        cx.simulate_mouse_move(over, None, Modifiers::default());
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            assert_eq!(window.find("tooltip-words").label(), Some(HOST));
        });

        cx.simulate_mouse_move(gpui_kit::Point::default(), None, Modifiers::default());
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            assert!(window.try_find("tooltip-words").is_none());
        });
    }
}
