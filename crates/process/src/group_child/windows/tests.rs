use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncReadExt as _;
use tokio::process::Command;

use super::spawn_group;

#[tokio::test]
async fn waiting_for_a_leader_releases_the_folder_its_background_command_holds() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().join("workspace");
    let archived = dir.path().join("archived");
    std::fs::create_dir(&workspace).unwrap();
    let mut command = Command::new("cmd.exe");
    command
        .args(["/d", "/c", "start", "/b", "ping.exe", "-n", "30", "127.0.0.1"])
        .current_dir(&workspace)
        .stdin(Stdio::null())
        .stdout(Stdio::piped());
    let mut leader = spawn_group(&mut command).unwrap();
    let mut pipe = leader.stdout.take().unwrap();
    let mut first = [0];
    pipe.read_exact(&mut first).await.unwrap();
    // The leader exits on its own. Its child still has the working directory and a copy of stdout.
    assert!(leader.child.wait().await.unwrap().success());
    assert!(std::fs::rename(&workspace, &archived).is_err());

    assert!(leader.wait().await.unwrap().success());

    std::fs::rename(&workspace, &archived).unwrap();
    tokio::time::timeout(Duration::from_secs(5), pipe.read_to_end(&mut Vec::new())).await.unwrap().unwrap();
}

#[tokio::test]
async fn dropping_a_group_leaves_another_group_running() {
    let mut command = Command::new("cmd.exe");
    command.args(["/d", "/c", "ping.exe", "-n", "30", "127.0.0.1"]).stdin(Stdio::null()).stdout(Stdio::piped());
    let mut first = spawn_group(&mut command).unwrap();
    let mut other = Command::new("cmd.exe");
    other.args(["/d", "/q"]).stdin(Stdio::piped()).stdout(Stdio::null());
    let mut second = spawn_group(&mut other).unwrap();
    let mut pipe = first.stdout.take().unwrap();
    pipe.read_exact(&mut [0]).await.unwrap();

    drop(first);

    tokio::time::timeout(Duration::from_secs(5), pipe.read_to_end(&mut Vec::new())).await.unwrap().unwrap();
    assert!(second.child.try_wait().unwrap().is_none());
}
