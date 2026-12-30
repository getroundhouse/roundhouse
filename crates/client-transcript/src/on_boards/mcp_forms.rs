use look::on_boards::Undecided;
use protocol::capability::asking::{Choose, Field, FieldKind, Required, ServerRequest, TextFormat};

use super::mcp_confirmation::card;
use crate::server_card::examples::{field, format, option, request, text};

#[derive(Clone, Copy)]
pub enum ServerForm {
    Ticket,
    Report,
    Booking,
    Invalid,
    Publication,
}

pub(super) const SUBJECT: &str = "Invitation still shows the old time";
pub(super) const ADDRESS: &str = "maya@example.com";

pub fn server_form(example: ServerForm) -> Undecided {
    let form = match example {
        ServerForm::Ticket => ticket(),
        ServerForm::Report => request("Reports", "Choose what to include in the workshop report.", report()),
        ServerForm::Booking | ServerForm::Invalid => request(
            "Workshops",
            "Reserve up to 8 seats for the design workshop. We’ll email you a confirmation.",
            booking(matches!(example, ServerForm::Invalid)),
        ),
        ServerForm::Publication => request(
            "Releases",
            "Check when the release goes live and where to find the notes.",
            vec![
                field("publish", "Publish at", text(Some("2027-01-15T14:00:00-08:00"), Some(TextFormat::DateTime))),
                Field {
                    required: Required::No,
                    ..field(
                        "notes",
                        "Release notes URL",
                        text(Some("https://example.com/releases/2.1"), Some(TextFormat::Uri)),
                    )
                },
            ],
        ),
    };
    card(("server-form", example as usize), form)
}

pub(super) fn ticket() -> ServerRequest {
    request(
        "Support",
        "Check the details before opening a ticket with the support team.",
        vec![
            field("subject", "Subject", text(Some(SUBJECT), None)),
            field("reply", "Reply to", text(Some(ADDRESS), Some(TextFormat::Email))),
        ],
    )
}

fn report() -> Vec<Field> {
    vec![
        format(true),
        field(
            "sections",
            "Sections · Choose one or more",
            FieldKind::Choice {
                options: vec![
                    option("people", "Attendance", true),
                    option("feedback", "Feedback", true),
                    option("expenses", "Expenses", false),
                ],
                choose: Choose::Several,
                min_items: Some(1),
                max_items: None,
            },
        ),
        field("copy", "Email me a copy", FieldKind::YesOrNo { default: None }),
        Field {
            required: Required::No,
            ..field("private", "Include private notes", FieldKind::YesOrNo { default: None })
        },
    ]
}

fn booking(invalid: bool) -> Vec<Field> {
    vec![
        field("name", "Name", text((!invalid).then_some("Maya Chen"), None)),
        field("email", "Email", text(Some(if invalid { "maya@" } else { ADDRESS }), Some(TextFormat::Email))),
        field("date", "Workshop date", text(Some("2027-01-15"), Some(TextFormat::Date))),
        field(
            "seats",
            "Seats",
            FieldKind::Number {
                integer: true,
                minimum: Some(1.into()),
                maximum: Some(8.into()),
                default: Some(if invalid { 14 } else { 4 }.into()),
            },
        ),
    ]
}
