use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};

use super::asking::{Choose, Field, MAX_FORM_BYTES, Required, ServerAnswer, ServerRequest, ServerWants};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "holds", rename_all = "snake_case")]
pub enum FieldKind {
    Text {
        default: Option<String>,
        format: Option<TextFormat>,
        min_length: Option<u64>,
        max_length: Option<u64>,
    },
    Number {
        default: Option<Number>,
        #[serde(default)]
        integer: bool,
        minimum: Option<Number>,
        maximum: Option<Number>,
    },
    YesOrNo {
        default: Option<bool>,
    },
    // An older reader knows only a list of strings. Let it see an unknown field instead of misreading labels.
    #[serde(rename = "selection", alias = "choice")]
    Choice {
        options: Vec<FieldOption>,
        choose: Choose,
        min_items: Option<u64>,
        max_items: Option<u64>,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TextFormat {
    Email,
    Uri,
    Date,
    DateTime,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(from = "OptionOnWire")]
pub struct FieldOption {
    pub value: String,
    pub label: String,
    pub selected: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum OptionOnWire {
    Plain(String),
    Named { value: String, label: String, selected: bool },
}

impl From<OptionOnWire> for FieldOption {
    fn from(option: OptionOnWire) -> Self {
        match option {
            OptionOnWire::Plain(value) => Self { label: value.clone(), value, selected: false },
            OptionOnWire::Named { value, label, selected } => Self { value, label, selected },
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum FieldError {
    Required,
    Invalid,
    Number,
    Integer,
    Format(TextFormat),
    Minimum(Number),
    Maximum(Number),
}

// Count escaped JSON without allocating a second copy of a large draft on each keystroke.
struct Remaining(usize);

impl std::io::Write for Remaining {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let n = bytes.len().min(self.0);
        self.0 -= n;
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl ServerAnswer {
    pub fn fits(&self) -> bool {
        serde_json::to_writer(Remaining(MAX_FORM_BYTES), self).is_ok()
    }
}

impl ServerRequest {
    pub fn fits(&self) -> bool {
        serde_json::to_writer(Remaining(MAX_FORM_BYTES), self).is_ok()
    }

    pub fn takes(&self, answer: &ServerAnswer) -> bool {
        let ServerWants::Form { fields } = &self.wants else { return false };
        match answer {
            ServerAnswer::Accept { values } => {
                answer.fits()
                    && values.keys().all(|key| fields.iter().any(|f| &f.key == key))
                    && fields.iter().all(|f| f.check(values.get(&f.key)).is_ok())
            }
            ServerAnswer::Cancel | ServerAnswer::Decline => true,
            ServerAnswer::Unknown => false,
        }
    }
}

impl Field {
    pub fn check(&self, value: Option<&Value>) -> Result<(), FieldError> {
        let Some(value) = value else {
            return if self.required == Required::No { Ok(()) } else { Err(FieldError::Required) };
        };
        match (&self.kind, value) {
            (FieldKind::Text { format, min_length, max_length, .. }, Value::String(text)) => {
                if self.required != Required::No && text.trim().is_empty() {
                    return Err(FieldError::Required);
                }
                count(text.chars().count(), *min_length, *max_length)?;
                if let Some(format) = format
                    && !format.accepts(text)
                {
                    return Err(FieldError::Format(*format));
                }
                Ok(())
            }
            (FieldKind::Number { integer, minimum, maximum, .. }, Value::Number(n)) => {
                if *integer && !(n.is_i64() || n.is_u64()) {
                    return Err(FieldError::Integer);
                }
                if let Some(lo) = minimum
                    && less(n, lo)
                {
                    return Err(FieldError::Minimum(lo.clone()));
                }
                if let Some(hi) = maximum
                    && less(hi, n)
                {
                    return Err(FieldError::Maximum(hi.clone()));
                }
                Ok(())
            }
            (FieldKind::YesOrNo { .. }, Value::Bool(_)) => Ok(()),
            (FieldKind::Choice { options, choose: Choose::One, .. }, Value::String(s))
                if options.iter().any(|v| v.value == *s) =>
            {
                Ok(())
            }
            (FieldKind::Choice { options, choose: Choose::Several, min_items, max_items }, Value::Array(items)) => {
                let mut seen = HashSet::new();
                for item in items {
                    if !item.as_str().is_some_and(|s| options.iter().any(|v| v.value == s) && seen.insert(s)) {
                        return Err(FieldError::Invalid);
                    }
                }
                count(items.len(), *min_items, *max_items)
            }
            _ => Err(FieldError::Invalid),
        }
    }
}

fn less(a: &Number, b: &Number) -> bool {
    match (a.as_i128(), b.as_i128()) {
        (Some(a), Some(b)) => a < b,
        _ => a.as_f64() < b.as_f64(),
    }
}

fn count(n: usize, minimum: Option<u64>, maximum: Option<u64>) -> Result<(), FieldError> {
    if let Some(lo) = minimum
        && (n as u64) < lo
    {
        return Err(FieldError::Minimum(lo.into()));
    }
    if let Some(hi) = maximum
        && (n as u64) > hi
    {
        return Err(FieldError::Maximum(hi.into()));
    }
    Ok(())
}

impl TextFormat {
    fn accepts(self, text: &str) -> bool {
        match self {
            Self::Email => email(text),
            Self::Uri => !text.contains(char::is_whitespace) && url::Url::parse(text).is_ok(),
            Self::Date => text.len() == 10 && text.parse::<jiff::civil::Date>().is_ok(),
            Self::DateTime => text.parse::<jiff::Timestamp>().is_ok(),
            Self::Unknown => false,
        }
    }
}

fn email(text: &str) -> bool {
    let Some((name, domain)) = text.split_once('@') else { return false };
    !text.contains(char::is_whitespace)
        && !name.split('.').any(str::is_empty)
        && !domain.contains('@')
        && domain.split('.').all(|part| {
            !part.is_empty()
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.chars().all(|c| c.is_alphanumeric() || c == '-')
        })
}
