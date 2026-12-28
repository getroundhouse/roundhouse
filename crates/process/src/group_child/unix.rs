pub use tokio::process::Child as GroupChild;

pub fn spawn_group(command: &mut tokio::process::Command) -> std::io::Result<GroupChild> {
    crate::own_group(command.as_std_mut());
    command.spawn()
}

/// Lets go of a child that couldn't be waited for. Dropping it would kill whatever has its PID, which is another
/// process if something else reaped the child.
pub fn let_go(child: GroupChild) {
    std::mem::forget(child);
}
