use std::process::Command;

/// On Windows, keeps a console program started from one without a console, such as the app, from opening a console
/// window. It replaces the command's creation flags, so it can't be combined with [`own_group`].
///
/// [`own_group`]: crate::own_group
pub fn without_window(command: &mut Command) {
    crate::sys::without_window(command);
}
