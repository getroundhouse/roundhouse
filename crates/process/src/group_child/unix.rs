pub use tokio::process::Child as GroupChild;

pub fn spawn_group(command: &mut tokio::process::Command) -> std::io::Result<GroupChild> {
    crate::own_group(command.as_std_mut());
    command.spawn()
}
