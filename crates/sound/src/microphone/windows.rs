use windows::Security::Authorization::AppCapabilityAccess::{AppCapability, AppCapabilityAccessStatus};
use windows::core::h;

use crate::Permission;

/// What Settings > Privacy & security > Microphone has for this app, which for one that isn't packaged is "Let desktop
/// apps access your microphone". While it's off, Windows refuses to open the microphone rather than record silence, so
/// where the system won't say, or would ask the person itself, opening it finds out.
pub fn microphone_permission() -> Permission {
    match AppCapability::Create(h!("microphone")).and_then(|microphone| microphone.CheckAccess()) {
        Ok(AppCapabilityAccessStatus::Allowed | AppCapabilityAccessStatus::UserPromptRequired) | Err(_) => {
            Permission::Allowed
        }
        Ok(_) => Permission::Denied,
    }
}

/// Answers at once with what Settings has, since Windows asks nothing of an app that isn't packaged.
pub fn ask_for_microphone(answered: impl FnOnce(bool) + Send + 'static) {
    answered(microphone_permission() == Permission::Allowed);
}
