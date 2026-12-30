use std::rc::Rc;

use client_ui::CardLocation;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::v_flex;
use gpui_kit::{IntoElement as _, ParentElement as _, Styled as _, div, px, size};
use look::on_boards::Undecided;
use look::{ChipKind, ChipSize, Space, Type, Typeset as _};
use protocol::capability::asking::{FieldOption, ServerRequest};

use crate::call_line;
use crate::server_card::ServerCard;
use crate::server_card::examples::{delivery, field, one, option, request};

#[derive(Clone, Copy)]
pub enum Confirmation {
    Mail,
    Sharing,
    Files,
    Simple,
}

const SEND: &str = "Mail";

const DELETE: &str = "Files";

const MESSAGE: &str = "**To**  Maya Chen <maya@example.com>  \n**Subject**  Friday’s demo\n\nHi Maya, Friday’s demo has moved to 2 pm Pacific. You can use the same meeting link.";

pub fn pending_servers(example: Confirmation, location: CardLocation, count: Option<&'static str>) -> Undecided {
    Undecided::new(move |_, _| {
        let mark = crate::transcript::ServerMark::named(example.server());
        crate::transcript::server_review(mark, count.map(str::to_owned), location).into_any_element()
    })
}

impl Confirmation {
    fn server(self) -> &'static str {
        match self {
            Self::Mail => SEND,
            Self::Files => DELETE,
            Self::Simple | Self::Sharing => "Projects",
        }
    }
}

pub fn draft_message() -> Undecided {
    Undecided::new(move |window, _| {
        v_flex()
            .typeset(Type::Body, window)
            .gap(Space::Large)
            .child(super::yours("Send Maya the new time for Friday’s demo."))
            .child(call_line("draft", Lucide::Plug, "Create draft").chip(look::chip(
                ChipKind::Server,
                ChipSize::Regular,
                SEND,
            )))
            .into_any_element()
    })
}

pub(super) fn confirmation_request(example: Confirmation) -> ServerRequest {
    let (message, fields) = match example {
        Confirmation::Mail => (MESSAGE, vec![delivery()]),
        Confirmation::Sharing => {
            let audience = one(sharing());
            (
                "The Spring preview is ready to share.",
                vec![field("scope", "Who should be able to read the preview?", audience)],
            )
        }
        Confirmation::Files => {
            ("Permanently delete **Demo notes.pdf** from **Shared demos**? This can’t be undone.", vec![])
        }
        Confirmation::Simple => ("Archive **Spring preview**? Its issues will become read-only.", vec![]),
    };
    request(example.server(), message, fields)
}

fn sharing() -> Vec<FieldOption> {
    vec![
        option("team", "Only people already working on this project", false),
        option("group", "Everyone in the design and engineering groups", false),
        option("link", "Anyone with the link, including people outside the company", false),
    ]
}

pub fn sharing_answers() -> Undecided {
    Undecided::new(move |window, cx| {
        let phone = size(px(402.0), px(874.0));
        let answers = crate::server_card::menu(&sharing(), 0, &cx.focus_handle(), |_, _, _| {}, phone, window, cx);
        div().px(Space::Large).child(answers).into_any_element()
    })
}

pub fn confirmation(example: Confirmation) -> Undecided {
    card(("server-confirmation", example as usize), confirmation_request(example))
}

pub(super) fn card(id: (&'static str, usize), request: ServerRequest) -> Undecided {
    Undecided::new(move |window, cx| {
        let view = window.use_keyed_state(id, cx, |window, cx| {
            let mark = crate::transcript::ServerMark::named(request.server.as_str());
            ServerCard::new(request.into(), Rc::default(), mark, window, cx)
        });
        view.into_any_element()
    })
}
