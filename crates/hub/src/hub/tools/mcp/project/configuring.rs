use protocol::client::ApiError;
pub(in super::super) use protocol::worker::CONFIGURE_PROJECT as CONFIGURE;
use serde_json::{Map, Value, json};

use super::super::schema::object;
use super::super::{Called, Caller, configure};
use super::reading::{output, read};

/// Before it was [`CONFIGURE`]. A chat's agent can call it until the chat's worker is one from this build.
pub(in super::super) const FORMERLY: &str = "update_project";

pub(in super::super) fn changing() -> Value {
    json!({
        "name":CONFIGURE,
        "title":"Request a project settings change",
        "description":"Ask the person to change one of this project's settings. Read get_project first. The call waits for their answer, and returns the project once the change is saved. Give one setting in each call. `image` replaces the image script on one provider and starts a build. `aws` sets the role that every agent in the project can use, except on Local. Only the person can approve this exact change.",
        "inputSchema":configure::input(super::NAME, json!({
            "image":object(&["provider","script"],json!({
                "provider":{"type":"string","description":"The configured name from get_project."},
                "script":{"type":"string","description":"The complete replacement shell script, empty to remove it. It runs once in the parent folder containing all repository worktrees. Include no secrets."}
            })),
            "aws":object(&["arn","region"],json!({
                "arn":{"type":"string","description":"The IAM role's ARN."},
                "region":{"type":"string","description":"The region tools use when they name none, such as us-west-2."}
            }))
        })),
        "outputSchema":output(),
        "annotations":{"readOnlyHint":false,"openWorldHint":true}
    })
}

pub(in super::super) async fn configure(caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
    configure::once(caller, params, CONFIGURE, async |change| {
        caller.hub.configure_project(caller.session, caller.from, change).await?;
        read(caller).await.map_err(|error| {
            ApiError::new(error.code, format!("The change is saved, but reading the project failed. {}", error.message))
        })
    })
    .await
}

pub(in super::super) fn renamed() -> Called {
    Called::error(
        "renamed",
        "This tool is now configure_project. If you don't have it yet, this chat gets it a few minutes after your turn \
         ends, once its worker updates.",
    )
}
