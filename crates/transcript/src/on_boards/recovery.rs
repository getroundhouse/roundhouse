//! The two targets on a failed request share one outline. Only the arrow opens the menu.

use client_ui::{Response, TranscriptCard};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{AnyView, App, IntoElement as _, ParentElement as _, Styled as _, Window, div};
use look::on_boards::Undecided;
use look::{CardKind, CardWidth, ControlSize, Menu, Space, Type, Typeset as _};
use protocol::event::FailureKind;

use crate::rows::failed_request;
use crate::{fresh_context, retry_controls};

const MESSAGE: &str = "This subscription supports text, images, files, tool calls and tool results. One of the items \
                       in the conversation is unsupported. Remove that item or use an API key instead.";

type Show = fn(&mut Window, &mut App, Box<dyn Fn(Menu, &mut Window, &mut App) -> Menu>) -> AnyView;

#[derive(Clone, Copy)]
pub enum Recovery {
    Closed,
    Open,
    UnsupportedInput,
    Restarted,
    BesideHeading,
}

pub fn request_failure(state: Recovery, show: Show) -> Undecided {
    Undecided::new(move |window, cx| {
        let kind = match state {
            Recovery::UnsupportedInput | Recovery::Restarted => FailureKind::UnsupportedInput,
            Recovery::Closed | Recovery::Open | Recovery::BesideHeading => FailureKind::Refused,
        };
        let title = failed_request::title(kind);
        let open = matches!(state, Recovery::Open);
        if matches!(state, Recovery::BesideHeading) {
            return TranscriptCard {
                title: title.into(),
                icon: Lucide::CircleX,
                body: div().child(MESSAGE),
                response: Response::Retry(
                    retry_controls(1).buttons(ControlSize::Regular, window, cx).into_any_element(),
                ),
            }
            .into_any_element();
        }
        let words = div().text_color(look::colors(cx).text_muted).child(MESSAGE);
        let card =
            look::card(CardKind::Stopped, CardWidth::Fills).heading(look::card_heading(title).mark(Lucide::CircleX));
        if matches!(state, Recovery::Restarted) {
            return v_flex()
                .gap(Space::Large)
                .child(card.child(words))
                .child(fresh_context("restarted-fresh", window, cx))
                .into_any_element();
        }
        let retry = retry_controls(1).menu_open(open);
        let body = retry.with_message(words, kind == FailureKind::UnsupportedInput, window, cx);
        let popup = open.then(|| {
            let menu = show(window, cx, Box::new(move |menu, _, _| retry.menu(menu)));
            // Align with the arrow inside the card, one small gap below it.
            h_flex().justify_end().pr(Space::Medium).mt(Space::XSmall.size() - Space::Medium.size()).child(menu)
        });
        v_flex().typeset(Type::Body, window).child(card.child(body)).children(popup).into_any_element()
    })
}
