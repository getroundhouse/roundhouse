use std::collections::BTreeMap;

use client_ui::references::Links;
use client_ui::{MessageEditor, MessageOptions};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::v_flex;
use gpui_kit::{
    App, AppContext as _, Context, Div, Entity, InteractiveElement as _, ParentElement as _, Styled as _, Subscription,
    Window, div,
};
use look::{ControlSize, FieldNote, RowSize, Space, Type, Typeset as _};
use protocol::capability::asking::{Choose, Field, FieldError, FieldKind, QuestionOption, Required, TextFormat};
use serde_json::Value;

use super::ServerCard;
use crate::QuestionCard;

pub(super) enum Entry {
    Typed { input: Entity<InputState>, _changes: Subscription },
    Lines { editor: MessageEditor, links: Links<()> },
    Checked(bool),
    Picked { rows: Vec<Pick>, several: bool },
    Unknown,
}

pub(super) struct Pick {
    option: QuestionOption,
    value: Value,
    selected: bool,
}

impl Pick {
    fn new(label: String, value: impl Into<Value>, selected: bool) -> Self {
        let option = QuestionOption { label, description: None, recommended: false, preview: None };
        Self { option, value: value.into(), selected }
    }
}

impl Entry {
    pub(super) fn new(field: &Field, window: &mut Window, cx: &mut Context<ServerCard>) -> Self {
        match &field.kind {
            FieldKind::Text { default, format: None, .. } => {
                Self::lines(default.as_deref().unwrap_or_default(), window, cx)
            }
            FieldKind::Text { default, format: Some(format), .. } => {
                let placeholder = match format {
                    TextFormat::Date => "YYYY-MM-DD",
                    TextFormat::DateTime => "2027-01-15T14:00:00-08:00",
                    TextFormat::Email | TextFormat::Uri => "",
                    TextFormat::Unknown => return Self::Unknown,
                };
                Self::typed(default.clone().unwrap_or_default(), placeholder, window, cx)
            }
            FieldKind::Number { default, .. } => {
                Self::typed(default.as_ref().map_or_else(String::new, ToString::to_string), "", window, cx)
            }
            FieldKind::YesOrNo { default } if field.required == Required::No => {
                let rows = vec![
                    Pick::new("Yes".into(), true, *default == Some(true)),
                    Pick::new("No".into(), false, *default == Some(false)),
                ];
                Self::Picked { rows, several: false }
            }
            FieldKind::YesOrNo { default } => Self::Checked(default.unwrap_or(false)),
            FieldKind::Choice { choose: Choose::Unknown, .. } | FieldKind::Unknown => Self::Unknown,
            FieldKind::Choice { options, choose, .. } => {
                let rows = options.iter().map(|o| Pick::new(o.label.clone(), o.value.clone(), o.selected)).collect();
                Self::Picked { rows, several: *choose == Choose::Several }
            }
        }
    }

    fn typed(value: String, placeholder: &'static str, window: &mut Window, cx: &mut Context<ServerCard>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(value).placeholder(placeholder));
        let changes = cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        Self::Typed { input, _changes: changes }
    }

    fn lines(value: &str, window: &mut Window, cx: &mut Context<ServerCard>) -> Self {
        let options = MessageOptions::new(dictation_ui::Place::Answer, "", 1..=6)
            .enter_inserts_newline()
            .dictation_enabled(false);
        let editor = MessageEditor::new(
            options,
            |_, _, _| dictation_ui::About::default(),
            |_, _, _, _| {},
            |_, _, event, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
            window,
            cx,
        );
        editor.input.update(cx, |input, cx| input.set_value(value.to_owned(), window, cx));
        Self::Lines { editor, links: Links::for_editor(cx) }
    }

    pub(super) fn add_to(&self, values: &mut BTreeMap<String, Value>, field: &Field, cx: &App) -> Result<(), String> {
        let value = self.value(field, cx).map_err(|error| correction(field, &error))?;
        field.check(value.as_ref()).map_err(|error| correction(field, &error))?;
        if let Some(value) = value {
            values.insert(field.key.clone(), value);
        }
        Ok(())
    }

    fn value(&self, field: &Field, cx: &App) -> Result<Option<Value>, FieldError> {
        let value = match self {
            Self::Typed { input, .. } => {
                let text = input.read(cx).value();
                if text.is_empty() {
                    None
                } else if matches!(field.kind, FieldKind::Number { .. }) {
                    Some(Value::Number(text.trim().parse().map_err(|_| FieldError::Number)?))
                } else {
                    Some(Value::String(text.to_string()))
                }
            }
            Self::Lines { editor, .. } => {
                let text = editor.text(cx);
                (!text.is_empty()).then_some(Value::String(text))
            }
            Self::Checked(checked) => Some(Value::Bool(*checked)),
            Self::Picked { rows, several } => {
                let mut values = rows.iter().filter(|row| row.selected).map(|row| row.value.clone());
                if *several {
                    let items: Vec<_> = values.collect();
                    (field.required == Required::Yes || !items.is_empty()).then_some(Value::Array(items))
                } else {
                    values.next()
                }
            }
            Self::Unknown => return Err(FieldError::Invalid),
        };
        Ok(value)
    }
}

fn correction(field: &Field, error: &FieldError) -> String {
    match error {
        FieldError::Required => "Required".into(),
        FieldError::Invalid => "Check this answer.".into(),
        FieldError::Number => "Enter a number.".into(),
        FieldError::Integer => "Enter a whole number.".into(),
        FieldError::Format(format) => match format {
            TextFormat::Email => "Enter a full email address.",
            TextFormat::Uri => "Enter a full URL.",
            TextFormat::Date => "Use YYYY-MM-DD.",
            TextFormat::DateTime => "Include the date, time and time zone.",
            TextFormat::Unknown => "Unsupported format.",
        }
        .into(),
        FieldError::Minimum(limit) | FieldError::Maximum(limit) => {
            let bound = if matches!(error, FieldError::Minimum(_)) { "at least" } else { "at most" };
            match field.kind {
                FieldKind::Choice { .. } => format!("Choose {bound} {limit} options."),
                FieldKind::Text { .. } => format!("Enter {bound} {limit} characters."),
                FieldKind::Number { .. } | FieldKind::YesOrNo { .. } | FieldKind::Unknown => {
                    format!("Enter {bound} {limit}.")
                }
            }
        }
    }
}

impl ServerCard {
    pub(super) fn add_field(
        &self,
        mut body: Div,
        field: &Field,
        index: usize,
        error: Option<String>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut title = field.title.clone();
        if field.required == Required::No {
            title.push_str(" (optional)");
        }
        let mut group = v_flex().gap(Space::XSmall);
        let entry = &self.entries[index];
        if !matches!(entry, Entry::Checked(_)) {
            let label = div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted);
            group = group.child(label.child(title.clone()));
        }
        if let Some(detail) = &field.description {
            group = group.child(FieldNote::Guidance(detail.clone().into()));
        }
        match entry {
            Entry::Typed { input, .. } => {
                let control = look::field(("field", index), input, look::FieldKind::Boxed, ControlSize::Regular)
                    .accessibility_label(title)
                    .off(self.sending);
                let control = match error {
                    Some(words) if input.read(cx).value().trim().is_empty() => control.correction(words),
                    Some(words) => control.note(FieldNote::Error(words.into())),
                    None => control,
                };
                return body.child(group.child(control));
            }
            Entry::Lines { editor, links } => {
                let configure =
                    |input: gpui_kit::component::input::Textarea| input.aria_label(title).disabled(self.sending);
                group = group.child(editor.writing_field(links, None, configure, window, cx));
            }
            Entry::Checked(checked) => {
                body = body.child(look::line());
                group = group.child(self.checkbox(index, title, *checked, window, cx));
            }
            Entry::Picked { rows, several } => {
                let choices = rows.iter().enumerate().map(|(i, row)| {
                    QuestionCard::choice_row(&row.option, i, *several, row.selected, window, cx)
                        .off(self.sending)
                        .on_click(cx.listener(move |card, _, _, cx| card.toggle(index, i, cx)))
                });
                group = group.child(v_flex().id(("choices", index)).gap(Space::XSmall).children(choices));
            }
            Entry::Unknown => {}
        }
        body.child(group.children(error.map(|words| FieldNote::Error(words.into()))))
    }

    fn checkbox(
        &self,
        index: usize,
        title: String,
        checked: bool,
        window: &Window,
        cx: &Context<Self>,
    ) -> look::ListRow {
        look::list_row(("check", index), RowSize::Regular)
            .off(self.sending)
            .listed(title.clone())
            .chosen(checked)
            .wraps()
            .child(look::checkbox(checked, window, cx))
            .child(div().min_w_0().flex_1().child(title))
            .on_click(cx.listener(move |card, _, _, cx| card.toggle(index, 0, cx)))
    }

    fn toggle(&mut self, index: usize, option: usize, cx: &mut Context<Self>) {
        if self.sending {
            return;
        }
        match &mut self.entries[index] {
            Entry::Checked(checked) => *checked = !*checked,
            Entry::Picked { rows, several } => {
                for (i, row) in rows.iter_mut().enumerate() {
                    row.selected = if i == option { !row.selected } else { *several && row.selected };
                }
            }
            Entry::Typed { .. } | Entry::Lines { .. } | Entry::Unknown => return,
        }
        cx.notify();
    }
}
