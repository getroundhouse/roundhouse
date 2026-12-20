use gpui_kit::component::{Icon, IconName};
use gpui_kit::{
    Anchor, AnchoredPositionMode, AnyElement, App, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Pixels, Styled as _, TestSupportExt as _, Window, anchored, deferred, div, point, px,
};
use look::{IconSizing as _, Region, Typeset as _};

use crate::app::{BuildLine, UpdateTarget, Updating};

const GAP: look::Space = look::Space::Small;
/// The details' drawing priority: over everything else in the window, as a tooltip is.
const PRIORITY: usize = 1;

pub(super) struct Details {
    from: String,
    to: String,
    what_happens: String,
}

impl Details {
    /// `None` when there's no update to say anything about.
    pub(super) fn of(line: &BuildLine) -> Option<Self> {
        let app = &line.app;
        let (from, to, what_happens) = match line.update.as_ref()? {
            Updating::Ready { next } => (
                app,
                next,
                format!(
                    "Roundhouse {next} is downloaded, and this is {app}. Restarting installs it, and agents keep \
                     running. Quitting installs it too."
                ),
            ),
            Updating::Finishing { hub } => {
                (hub, app, "The hub will restart automatically. Agents keep running.".into())
            }
            Updating::Hub { hub, target: UpdateTarget { version: next, .. }, updating: false, .. } => (
                hub,
                next,
                format!(
                    "The hub you're connected to is {hub}, installed as a service on its machine. The hub downloads the \
                     newest release it can use on its channel and restarts. Agents keep running."
                ),
            ),
            Updating::Hub { hub, target: UpdateTarget { version: next, .. }, updating: true, .. } => (
                hub,
                next,
                format!(
                    "The hub is downloading {next}, and restarts on it once it's in place. Agents keep running, and \
                     the app connects again by itself."
                ),
            ),
        };
        Some(Self { from: from.clone(), to: to.clone(), what_happens })
    }

    pub(super) fn mark(shown: &Entity<Shown>, window: &Window, cx: &App) -> AnyElement {
        let icon =
            Icon::new(IconName::Info).sized(look::IconSize::Regular, window).text_color(look::colors(cx).text_muted);
        let shown = shown.clone();
        // Only for when to show them, so it draws nothing, not even its own box. The kit keeps what a hover card shows
        // clear of the window's edge by more than the card is, so it couldn't line them up with the card.
        let hover = look::hover_card("details").trigger(icon).on_open_change(move |open, _, cx| {
            shown.update(cx, |shown, cx| {
                shown.open = *open;
                cx.notify();
            });
        });
        div()
            .id("update-details")
            .flex_none()
            // Level with the middle of the title beside it, whose line is taller than the mark.
            .mt(px(3.0))
            .child(hover)
            .test_support()
            .into_any_element()
    }

    pub(super) fn shown(&self, shown: &Shown, window: &Window, cx: &App) -> Option<AnyElement> {
        if !shown.open {
            return None;
        }
        let colors = look::colors(cx);
        let what_happens =
            div().typeset(look::Type::Detail, window).text_color(colors.text_muted).child(self.what_happens.clone());
        let details = look::card(look::CardKind::Over, look::CardWidth::Fills)
            .region(Region::UpdateDetails)
            .heading(look::card_heading(format!("{} → {}", self.from, self.to)))
            .under_heading(what_happens);
        // The card's edge is drawn outside its measured width, so the details reach past it by an edge on each side.
        let details = div().w(shown.card_width + look::EDGE * 2.0).child(details);
        let above = anchored()
            .position_mode(AnchoredPositionMode::Local)
            .position(point(-look::EDGE, -(look::EDGE + GAP.size())))
            .anchor(Anchor::BottomLeft)
            .child(details);
        // From the card's corner inside its border, which GPUI puts on a whole point, so they line up with its edges.
        let corner = div().absolute().top_0().left_0().child(deferred(above).with_priority(PRIORITY));
        Some(corner.into_any_element())
    }
}

#[derive(Default)]
pub(super) struct Shown {
    open: bool,
    pub(super) card_width: Pixels,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn versions(line: &BuildLine) -> Option<(String, String)> {
        Details::of(line).map(|details| (details.from, details.to))
    }

    #[test]
    fn a_downloaded_update_goes_from_this_build_to_the_one_downloaded() {
        let line = updating(Updating::Ready { next: "1.0.1".to_string() });

        assert_eq!(versions(&line), Some(("1.0.0".to_string(), "1.0.1".to_string())));
    }

    #[test]
    fn the_service_chooses_the_release_until_the_download_starts() {
        let details = |downloading| {
            Details::of(&updating(Updating::Hub {
                hub: "0.9.0".into(),
                target: UpdateTarget { version: "1.0.1".into(), round: client_core::Round::default() },
                rev: protocol::model::Rev::new(1),
                updating: downloading,
                problem: None,
            }))
            .unwrap()
        };

        let offer = details(false);
        assert_eq!((offer.from.as_str(), offer.to.as_str()), ("0.9.0", "1.0.1"));
        assert_eq!(
            offer.what_happens,
            "The hub you're connected to is 0.9.0, installed as a service on its machine. \
            The hub downloads the newest release it can use on its channel and restarts. Agents keep running."
        );
        let active = details(true);
        assert_eq!(active.to, "1.0.1");
        assert!(active.what_happens.contains("downloading 1.0.1"));
    }

    #[test]
    fn finishing_goes_from_the_hubs_build_to_the_apps() {
        let line = updating(Updating::Finishing { hub: "0.9.0".to_string() });
        let details = Details::of(&line).unwrap();
        assert_eq!((details.from.as_str(), details.to.as_str()), ("0.9.0", "1.0.0"));
        assert_eq!(details.what_happens, "The hub will restart automatically. Agents keep running.");
    }

    fn updating(update: Updating) -> BuildLine {
        BuildLine { app: "1.0.0".to_string(), other_hub: None, update: Some(update) }
    }
}
