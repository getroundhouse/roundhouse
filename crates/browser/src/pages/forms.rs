use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::acting::{ActError, NotActed};
use super::arriving::{Acted, AfterAction};
use crate::client::CommandError;
use crate::contexts::{ElementNumber, Tab, unless_dialog};

/// What filling a form did: each field it tried, in the order given, with why one wasn't filled, and what the page
/// did. A dialog that opens stops it, so the fields after aren't tried.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filled {
    pub fields: Vec<(ElementNumber, Result<(), NotActed>)>,
    pub acted: Acted,
}

/// What kind of field an element is, as filling it goes.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Field {
    Text,
    Choice { radio: bool, checked: bool },
    List { disabled: bool },
}

const KIND: &str = "function() {
    if (this instanceof HTMLSelectElement) return { kind: 'list', disabled: this.matches(':disabled') };
    if (this instanceof HTMLInputElement && (this.type === 'checkbox' || this.type === 'radio')) {
        return { kind: 'choice', radio: this.type === 'radio', checked: this.checked };
    }
    const role = this.getAttribute && this.getAttribute('role');
    if (['checkbox', 'switch', 'radio', 'menuitemcheckbox', 'menuitemradio'].includes(role)) {
        return { kind: 'choice', radio: role.endsWith('radio'), checked: this.getAttribute('aria-checked') === 'true' };
    }
    return { kind: 'text' };
}";

/// Chooses the option whose label, text or value is `wanted`, and tells the page as a choice of a person's does. Chrome
/// draws no list for a `select` that's clicked without a window, so a click can't choose one.
const CHOOSES: &str = "function(wanted) {
    const option = [...this.options].find((option) =>
        option.label === wanted || option.text.trim() === wanted || option.value === wanted);
    if (!option) return false;
    option.selected = true;
    this.dispatchEvent(new Event('input', { bubbles: true }));
    this.dispatchEvent(new Event('change', { bubbles: true }));
    return true;
}";

impl Tab {
    /// Fills each field `number` numbers with its value, in turn, as a person would: text is typed in place of what's
    /// there, a box is ticked with `true` and cleared with `false` by clicking it if it needs to change, and a list's
    /// option is chosen by its label. Then says what that did.
    pub async fn fill(
        &self,
        fields: &[(ElementNumber, String)],
        after: AfterAction,
        until: Instant,
    ) -> Result<Filled, CommandError> {
        self.following(until, async || {
            let before = self.ready_to_act(until).await?;
            let mut filled = Vec::new();
            for (number, value) in fields {
                if self.dialog().is_some() {
                    break;
                }
                let outcome = match self.fill_one(*number, value, until).await {
                    Ok(()) => Ok(()),
                    Err(ActError::Not(not)) => Err(not),
                    // It opened before the field was filled, as one the click on a text field opens.
                    Err(ActError::Command(CommandError::DialogOpen)) => break,
                    Err(ActError::Command(e)) => return Err(e),
                };
                filled.push((*number, outcome));
            }
            Ok(Filled { fields: filled, acted: self.after_acting(&before, after, until).await? })
        })
        .await
    }

    async fn fill_one(&self, number: ElementNumber, value: &str, until: Instant) -> Result<(), ActError> {
        let found = self.element(number, until).await?;
        let field = serde_json::from_value(self.call_on(&found, KIND, until).await?)
            .map_err(|_| CommandError::Unexpected { method: "Runtime.callFunctionOn".to_string() })?;
        match field {
            Field::Text => {
                self.text_field(&found, until).await?;
                self.type_into(&found, value, until).await
            }
            Field::Choice { radio, checked } => {
                let wanted = match value.trim().to_ascii_lowercase().as_str() {
                    "true" => true,
                    "false" => false,
                    _ => return Err(NotActed::NotTrueOrFalse.into()),
                };
                if wanted == checked {
                    return Ok(());
                }
                if radio && !wanted {
                    return Err(NotActed::RadioCleared.into());
                }
                let at = self.point_at(&found, until).await?;
                Ok(self.click_at(at, until).await?)
            }
            Field::List { disabled: true } => Err(NotActed::Disabled.into()),
            Field::List { disabled: false } => {
                // A dialog the choice opens holds the page with the option chosen.
                let chosen = unless_dialog(self.call_with(&found, CHOOSES, &[json!(value)], until).await)?;
                if chosen.is_none_or(|chosen| chosen == Value::Bool(true)) {
                    Ok(())
                } else {
                    Err(NotActed::NoOption.into())
                }
            }
        }
    }
}
