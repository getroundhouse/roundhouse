use crate::Permission;

/// Linux asks no one before an app records. A person who mayn't use the sound device can't open it, which
/// [`crate::Microphone::open`] says.
pub fn microphone_permission() -> Permission {
    Permission::Allowed
}

/// Answers at once, since there's nothing to ask.
pub fn ask_for_microphone(answered: impl FnOnce(bool) + Send + 'static) {
    answered(true);
}
