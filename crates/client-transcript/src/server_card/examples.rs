//! Sample forms used by the interactive cards, their history examples and UI tests.

use protocol::capability::asking::{
    Choose, Field, FieldKind, FieldOption, Required, ServerRequest, ServerWants, TextFormat,
};

pub(crate) fn field(key: &str, title: &str, kind: FieldKind) -> Field {
    Field { key: key.into(), title: title.into(), description: None, required: Required::Yes, kind }
}

pub(crate) fn option(value: &str, label: &str, selected: bool) -> FieldOption {
    FieldOption { value: value.into(), label: label.into(), selected }
}

pub(crate) fn text(value: Option<&str>, format: Option<TextFormat>) -> FieldKind {
    FieldKind::Text { default: value.map(str::to_owned), format, min_length: None, max_length: None }
}

pub(crate) fn request(server: &str, message: &str, fields: Vec<Field>) -> ServerRequest {
    ServerRequest { server: server.into(), message: message.into(), wants: ServerWants::Form { fields } }
}

pub(crate) fn one(options: Vec<FieldOption>) -> FieldKind {
    FieldKind::Choice { options, choose: Choose::One, min_items: None, max_items: None }
}

pub(crate) fn delivery() -> Field {
    field(
        "delivery",
        "What should happen to the draft?",
        one(vec![option("send", "Send now", false), option("save", "Keep the draft", false)]),
    )
}

pub(crate) fn format(selected: bool) -> Field {
    field("format", "Format", one(vec![option("pdf", "PDF", selected), option("csv", "Spreadsheet", false)]))
}

#[cfg(feature = "testing")]
pub fn report_request() -> ServerRequest {
    request("Reports_team", "Choose the format.", vec![format(false)])
}
