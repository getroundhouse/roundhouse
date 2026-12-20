use super::listening::ManifestState;
use crate::loopback::page::{escaped, whole};

pub(super) const BACK: &str = "GitHub has made your app. Go back to Roundhouse to install it.";
/// What the page says for a redirect that came after the listener ended.
pub(super) const STOPPED: &str =
    "Roundhouse stopped waiting for GitHub before it sent you back. Go back to Roundhouse to make the app again.";
/// What the page says for a request with no `state`, or another.
pub(super) const NOT_OURS: &str = "This isn't from the app Roundhouse is making. Go back to Roundhouse.";

pub(super) fn making(manifest: &serde_json::Value, form: &str, state: &ManifestState) -> String {
    let body = format!(
        "<form method=\"post\" action=\"{form}?state={state}\">\
         <input type=\"hidden\" name=\"manifest\" value=\"{manifest}\">\
         <p>Taking you to GitHub to make your app.</p>\
         <button type=\"submit\">Continue to GitHub</button>\
         </form>\
         <script>document.forms[0].submit();</script>",
        form = escaped(form),
        state = escaped(state.as_str()),
        manifest = escaped(&manifest.to_string()),
    );
    whole(&body)
}
