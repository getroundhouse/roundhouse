use std::collections::HashSet;

use protocol::capability::asking::{
    Choose, Field, FieldError, FieldKind, FieldOption, MAX_FORM_BYTES, Required, ServerAnswer, ServerRequest,
    ServerWants, TextFormat,
};
use serde::de::DeserializeOwned;
use serde_json::{Number, Value, json};

const MAX_FIELDS: usize = 64;
const MAX_CHOICES: usize = 256;
const INVALID: &str = "The server sent an invalid form.";
const UNSUPPORTED: &str = "This form asks for a field Roundhouse can’t show.";
const TOO_LARGE: &str = "This form is too large for Roundhouse to show.";
type Parsed<T> = Result<T, &'static str>;

pub(crate) fn answer(answer: &ServerAnswer) -> Option<Value> {
    match answer {
        ServerAnswer::Accept { values } => Some(json!({"action":"accept","content":values})),
        ServerAnswer::Decline => Some(json!({"action":"decline"})),
        ServerAnswer::Cancel => Some(json!({"action":"cancel"})),
        ServerAnswer::Unknown => None,
    }
}

pub(crate) struct Elicitation<'a> {
    pub(crate) mode: Option<&'a Value>,
    pub(crate) server: Option<&'a str>,
    pub(crate) message: Option<&'a str>,
    pub(crate) schema: &'a Value,
    pub(crate) raw_bytes: usize,
}

impl Elicitation<'_> {
    pub(crate) fn parse(self) -> Parsed<ServerRequest> {
        let Self { mode, server, message, schema, raw_bytes } = self;
        if mode.is_some_and(|mode| mode != "form") {
            return Err("Roundhouse can only show MCP forms.");
        }
        if raw_bytes > MAX_FORM_BYTES {
            return Err(TOO_LARGE);
        }
        let server = server.filter(|s| !s.trim().is_empty()).ok_or(INVALID)?;
        let message = message.ok_or(INVALID)?.to_owned();
        let properties = schema["properties"].as_object().ok_or(INVALID)?;
        if properties.len() > MAX_FIELDS {
            return Err(TOO_LARGE);
        }
        if schema["type"] != "object" {
            return Err(UNSUPPORTED);
        }
        let required = read::<Vec<String>>(schema, "required")?.unwrap_or_default();
        if required.iter().any(|key| !properties.contains_key(key)) {
            return Err(INVALID);
        }
        let mut fields = Vec::new();
        for (key, property) in properties {
            fields.push(field(key, property, required.contains(key))?);
        }
        let request = ServerRequest { server: server.into(), message, wants: ServerWants::Form { fields } };
        request.fits().then_some(request).ok_or(TOO_LARGE)
    }
}

fn read<T: DeserializeOwned>(value: &Value, key: &str) -> Parsed<Option<T>> {
    value.get(key).map(|v| T::deserialize(v).map_err(|_| INVALID)).transpose()
}

fn limits<T: DeserializeOwned + PartialOrd>(value: &Value, min: &str, max: &str) -> Parsed<(Option<T>, Option<T>)> {
    let (lo, hi) = (read(value, min)?, read(value, max)?);
    if let (Some(lo), Some(hi)) = (&lo, &hi)
        && lo > hi
    {
        return Err(INVALID);
    }
    Ok((lo, hi))
}

fn field(key: &str, value: &Value, required: bool) -> Parsed<Field> {
    if key.trim().is_empty() || value["writeOnly"] == true {
        return Err(UNSUPPORTED);
    }
    let format = match value.get("format").map(Value::as_str) {
        None => None,
        Some(Some("email")) => Some(TextFormat::Email),
        Some(Some("uri")) => Some(TextFormat::Uri),
        Some(Some("date")) => Some(TextFormat::Date),
        Some(Some("date-time")) => Some(TextFormat::DateTime),
        _ => return Err(UNSUPPORTED),
    };
    let kind = match value["type"].as_str().ok_or(INVALID)? {
        "string" if value.get("enum").is_some() || value.get("oneOf").is_some() => choices(value, Choose::One)?,
        "string" => {
            let (min_length, max_length) = limits(value, "minLength", "maxLength")?;
            FieldKind::Text { default: read(value, "default")?, format, min_length, max_length }
        }
        "boolean" => FieldKind::YesOrNo { default: read(value, "default")? },
        "integer" | "number" => {
            let minimum = read::<Number>(value, "minimum")?;
            let maximum = read::<Number>(value, "maximum")?;
            if let (Some(lo), Some(hi)) = (&minimum, &maximum)
                && lo.as_f64() > hi.as_f64()
            {
                return Err(INVALID);
            }
            FieldKind::Number {
                default: read(value, "default")?,
                integer: value["type"] == "integer",
                minimum,
                maximum,
            }
        }
        "array" => choices(value, Choose::Several)?,
        _ => return Err(UNSUPPORTED),
    };
    let field = Field {
        key: key.into(),
        title: read::<String>(value, "title")?.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| key.into()),
        description: read(value, "description")?,
        required: if required { Required::Yes } else { Required::No },
        kind,
    };
    if let Some(default) = value.get("default")
        && !matches!(field.check(Some(default)), Ok(()) | Err(FieldError::Required))
    {
        return Err(INVALID);
    }
    Ok(field)
}

fn choices(field: &Value, choose: Choose) -> Parsed<FieldKind> {
    let (value, titled, min_items, max_items) = if choose == Choose::Several {
        let (min, max) = limits(field, "minItems", "maxItems")?;
        (&field["items"], "anyOf", min, max)
    } else {
        (field, "oneOf", None, None)
    };
    let mut options = Vec::new();
    let mut seen = HashSet::new();
    let mut add = |value: &str, label: &str| {
        if options.len() >= MAX_CHOICES {
            return Err(TOO_LARGE);
        }
        if label.trim().is_empty() || !seen.insert(value.to_owned()) {
            return Err(INVALID);
        }
        let default = &field["default"];
        let selected = default == value || default.as_array().is_some_and(|set| set.iter().any(|v| v == value));
        options.push(FieldOption { value: value.into(), label: label.into(), selected });
        Ok(())
    };
    if let Some(offered) = value.get(titled) {
        if value.get("enum").is_some() || value.get("enumNames").is_some() {
            return Err(INVALID);
        }
        for choice in offered.as_array().ok_or(INVALID)? {
            add(choice["const"].as_str().ok_or(INVALID)?, choice["title"].as_str().ok_or(INVALID)?)?;
        }
    } else {
        if value["type"] != "string" {
            return Err(UNSUPPORTED);
        }
        let values = value["enum"].as_array().ok_or(INVALID)?;
        let labels = value.get("enumNames").unwrap_or(&value["enum"]).as_array().ok_or(INVALID)?;
        if values.len() != labels.len() {
            return Err(INVALID);
        }
        for (option, label) in values.iter().zip(labels) {
            add(option.as_str().ok_or(INVALID)?, label.as_str().ok_or(INVALID)?)?;
        }
    }
    if options.is_empty() {
        return Err(INVALID);
    }
    Ok(FieldKind::Choice { options, choose, min_items, max_items })
}
