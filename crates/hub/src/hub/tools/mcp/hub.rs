pub(super) use protocol::worker::CONFIGURE_HUB as CONFIGURE;
use serde_json::{Map, Value, json};

use super::configure::{self, input};
use super::schema::{choices, object, text};
use super::{Called, Caller};
use crate::hub::tools::public_address::STATES;

pub(super) const GET: &str = "get_hub";

pub(super) fn definitions() -> [Value; 2] {
    let settings = object(
        &["name", "public_address"],
        json!({"name":text(), "public_address":object(&["revision", "state"], json!({
            "revision":text(), "state":choices(&STATES), "address":text(), "problem":text()
        }))}),
    );
    [
        json!({
            "name":GET,
            "title":"Get the hub",
            "description":"Reads the hub's name and its settings, which every project on it shares. `public_address` is an HTTPS address on the internet that services such as AWS check the hub's identity at. Use configure_hub with a setting's revision to request a change.",
            "inputSchema":object(&[],json!({})),
            "outputSchema":settings,
            "annotations":{"readOnlyHint":true,"openWorldHint":false}
        }),
        json!({
            "name":CONFIGURE,
            "title":"Request a hub settings change",
            "description":"Ask the person to change one of the hub's settings, which every project shares. Read get_hub first. The call waits for their answer, and returns the settings once the change has taken effect. An address that's still turning on can take a few minutes more, so check get_hub. Only the person can approve this exact change.",
            "inputSchema":input(GET, json!({
                "public_address":{"type":"boolean","const":true,"description":"Turns on the hub's public address."}
            })),
            "outputSchema":settings,
            "annotations":{"readOnlyHint":false,"openWorldHint":true}
        }),
    ]
}

pub(super) async fn get(caller: &Caller<'_>) -> Called {
    Called::record(json!(caller.hub.settings_for_agent().await))
}

pub(super) async fn configure(caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
    configure::once(caller, params, CONFIGURE, async |change| {
        caller.hub.configure_hub(caller.session, caller.from, change).await?;
        Ok(json!(caller.hub.settings_for_agent().await))
    })
    .await
}
