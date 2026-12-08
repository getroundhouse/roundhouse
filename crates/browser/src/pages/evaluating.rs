use serde_json::{Value, json};
use tokio::time::Instant;

use crate::client::CommandError;
use crate::contexts::{Tab, unless_dialog};

/// What a script run in a page came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Evaluated {
    /// Its value, as JSON. A value JSON can't hold, such as an element, comes as what JSON holds of it, often `{}`.
    Value(Value),
    Undefined,
    /// What it threw, as the page describes it, such as `TypeError: x is not a function` with where.
    Threw(String),
    /// A dialog opened, which holds the page until it's answered.
    DialogOpen,
}

impl Tab {
    /// Calls `function`, the source of a JavaScript function, in the page, and awaits what it returns, by `until`. A
    /// script still running then is stopped, so the page isn't left held. Source that's a value rather than a function
    /// comes to that value.
    pub async fn evaluate(&self, function: &str, until: Instant) -> Result<Evaluated, CommandError> {
        let expression = format!(
            "(async () => {{ const given = (\n{function}\n); return typeof given === 'function' ? await given() : given; }})()"
        );
        let timeout = u64::try_from(until.saturating_duration_since(Instant::now()).as_millis()).unwrap_or(u64::MAX);
        let evaluating =
            json!({ "expression": expression, "awaitPromise": true, "returnByValue": true, "timeout": timeout });
        let Some(mut said) = unless_dialog(self.send_by("Runtime.evaluate", evaluating, until).await)? else {
            return Ok(Evaluated::DialogOpen);
        };
        if let Some(thrown) = said.get_mut("exceptionDetails") {
            let described = thrown["exception"]["description"].take();
            let thrown = described.as_str().or_else(|| thrown["text"].as_str()).unwrap_or("an exception");
            return Ok(Evaluated::Threw(thrown.to_string()));
        }
        let result = said["result"].take();
        Ok(if result["type"] == "undefined" { Evaluated::Undefined } else { Evaluated::Value(result["value"].clone()) })
    }
}
