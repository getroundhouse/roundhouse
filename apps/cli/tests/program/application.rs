#![cfg(test)]

use std::fs::{File, TryLockError};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use hub_endpoint::{Clients, HubEndpoint, LOOPBACK_PORTS, Relays, address_file, client_list};
use process::testing::WholeEnvironment;
use protocol::client::updates::{Check, Reading, UpdateAttempt};
use protocol::dialing::ClientProtocol::{self, V6, V7};
use protocol::paths::{self, ENV_CLIENT_KEYS, ENV_HOME, LOOPBACK_WORKER_ADDRESS_FILE, Paths};
use test_hub::{HubBuild, PAIRING_CODE, TestHub};
use tokio::process::Command;
use tokio::task::JoinSet;
use tokio::time::timeout;

// Includes starting the command and releasing the last connection on a busy runner.
pub(super) const WITHIN: Duration = Duration::from_secs(5);

pub(super) struct Local {
    pub(super) hub: TestHub,
    paths: Paths,
    env: WholeEnvironment,
    cli: PathBuf,
    lock: File,
    _dir: tempfile::TempDir,
}

impl Local {
    pub(super) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut env = WholeEnvironment::for_a_test(dir.path());
        env.set(ENV_HOME, dir.path().join("data")).set(ENV_CLIENT_KEYS, dir.path().join("keys"));
        let paths = paths::resolve(|key| env.get(key).map(|v| v.to_string_lossy().into_owned())).unwrap();
        std::fs::create_dir_all(&paths.data_dir).unwrap();
        let lock = File::create(&paths.lock).unwrap();
        lock.try_lock().unwrap();
        let hub = TestHub::builder().build_info(HubBuild::as_service()).runs_no_browser().build();
        Self { hub, paths, env, cli: env!("CARGO_BIN_EXE_roundhouse").into(), lock, _dir: dir }
    }

    // The CLI can launch this program, which exits immediately. The test supplies the listener.
    fn with_daemon() -> Self {
        let mut local = Self::new();
        let cli = local.paths.data_dir.join(paths::cli_file());
        std::fs::copy(&local.cli, &cli).unwrap();
        let daemon = cli.with_file_name(paths::daemon_file());
        std::fs::copy(env!("CARGO_BIN_FILE_ENVIRONMENT_PRINTER_environment_printer"), daemon).unwrap();
        local.cli = cli;
        local
    }

    fn try_lock_on_startup(&self) -> bool {
        if !self.paths.log.exists() {
            return false;
        }
        // After opening the log, the CLI briefly takes a shared lock each time it checks for the hub.
        match self.lock.try_lock() {
            Ok(()) => true,
            Err(TryLockError::WouldBlock) => false,
            Err(TryLockError::Error(e)) => panic!("taking the hub lock: {e}"),
        }
    }

    pub(super) async fn bind(&self, protocols: &'static [ClientProtocol]) -> HubEndpoint {
        let clients = Clients { protocols, list: self.paths.authorized_clients.clone(), pairing: false };
        let key = self.paths.data_dir.join("hub.key");
        let endpoint = HubEndpoint::bind(&key, Relays::None, LOOPBACK_PORTS, Some(&clients)).await.unwrap();
        address_file::write(
            &self.paths.data_dir.join(LOOPBACK_WORKER_ADDRESS_FILE),
            &endpoint.address().await.unwrap(),
        )
        .unwrap();
        endpoint
    }

    pub(super) fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::from(self.env.command(&self.cli));
        command.args(args).kill_on_drop(true);
        command
    }

    pub(super) fn list_client(&self) {
        let clients = client_list::read(&self.paths.authorized_clients).unwrap();
        let [cli] = clients.as_slice() else { panic!("expected one local key") };
        assert_eq!(cli.name, "cli");
        self.hub.list_client(&cli.key, &cli.name);
    }

    /// Pairs a phone once `device pair` is waiting for one.
    async fn pair_once_waited_for(&self) {
        waiting::task::until(WITHIN, "no pairing watch", || self.hub.hub().pairing_watchers() == 1).await;
        self.hub.hub().pair_device(&PAIRING_CODE.into(), "Phone", "test-phone").await.unwrap();
    }

    pub(super) async fn run(&self, endpoint: &HubEndpoint, args: &[&str], expected: &[ClientProtocol]) -> String {
        let output = timeout(WITHIN, self.command(args).output());
        tokio::pin!(output);
        let mut serving = JoinSet::new();
        let mut protocols = Vec::new();
        let result = loop {
            tokio::select! {
                incoming = endpoint.accept() => {
                    let wire = incoming.unwrap().await.unwrap();
                    let selected = ClientProtocol::selected(wire.alpn()).unwrap();
                    protocols.push(selected);
                    assert!(expected.starts_with(&protocols), "{args:?} dialed {protocols:?}");
                    self.list_client();
                    serving.spawn(self.hub.hub().clone().serve_loopback(wire));
                }
                result = &mut output => break result.unwrap().unwrap(),
            }
        };
        assert!(result.status.success(), "{args:?} failed: {}", String::from_utf8_lossy(&result.stderr));
        assert_eq!(protocols, expected);
        timeout(WITHIN, serving.join_all()).await.unwrap();
        String::from_utf8(result.stdout).unwrap()
    }
}

#[test]
fn pairing_still_uses_one_connection_when_it_has_to_start_the_hub() {
    let local = Local::with_daemon();
    local.hub.pairing().allow();
    local.lock.unlock().unwrap();

    test_hub::block_on(async {
        let endpoint = local.bind(&[V7]).await;
        let starting = async {
            waiting::task::until(WITHIN, "the starting hub never took its lock", || local.try_lock_on_startup()).await;
            local.pair_once_waited_for().await;
        };
        let (pair, ()) = tokio::join!(local.run(&endpoint, &["device", "pair"], &[V7]), starting);
        assert!(pair.ends_with("Paired with Phone\n"), "{pair}");
        endpoint.close().await;
    });
}

#[test]
fn status_reads_the_update_on_the_same_connection_even_if_the_address_disappears() {
    let local = Local::with_daemon();
    local.hub.offer_hub_update("1.2.3");
    let status_without_address = async |stop_after_inspection: bool| {
        let endpoint = local.bind(&[V7]).await;
        let mut held = stop_after_inspection.then(|| local.hub.hub().hold_update_status());
        let inspect = async {
            let wire = endpoint.accept().await.unwrap().await.unwrap();
            assert_eq!(wire.alpn(), V7.alpn());
            local.list_client();
            // The inspection can finish, but another dial can no longer find this service.
            std::fs::remove_file(local.paths.data_dir.join(LOOPBACK_WORKER_ADDRESS_FILE)).unwrap();
            local.hub.hub().clone().serve_loopback(wire).await;
        };
        let status = async {
            let mut command = local.command(&["hub", "status"]);
            let child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
            if let Some(read) = &mut held {
                read.changed().await.unwrap();
                local.lock.unlock().unwrap();
            }
            let output = tokio::select! {
                output = child.wait_with_output() => output.unwrap(),
                () = waiting::task::until(WITHIN, "status hung", || local.paths.log.exists()) => {
                    panic!("status started a replacement")
                }
            };
            drop(held);
            output
        };
        let ((), output) = tokio::join!(inspect, status);
        assert!(!local.paths.log.exists(), "status started a replacement");
        let status = String::from_utf8_lossy(&output.stdout);
        assert!(status.lines().next().is_some_and(|line| line.contains("installed as a service")), "{output:?}");
        endpoint.close().await;
        output
    };

    let check = async {
        let output = status_without_address(false).await;
        assert!(output.status.success(), "{output:?}");
        let status = String::from_utf8(output.stdout).unwrap();
        assert!(status.ends_with("it would update to 1.2.3\n"), "{status}");

        let output = status_without_address(true).await;
        assert!(!output.status.success(), "{output:?}");
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains("the connection to the hub was lost"), "{error}");
    };
    test_hub::block_on(async { timeout(WITHIN, check).await.unwrap() });
}

#[test]
fn pairing_and_service_status_need_no_control_connection_on_seven() {
    let local = Local::new();
    local.hub.offer_hub_update("1.2.3");
    local.hub.pairing().allow();

    test_hub::block_on(async {
        let endpoint = local.bind(&[V7]).await;
        let status = local.run(&endpoint, &["hub", "status"], &[V7]).await;
        assert!(
            status.contains("installed as a service") && status.ends_with("it would update to 1.2.3\n"),
            "{status}"
        );

        let offered = Check::Checked(Reading { at_ms: 1, version: Some("1.2.3".into()) });
        local.hub.set_hub_update(offered, Some(UpdateAttempt::UnderWay { to: "1.2.3".into() }));
        let update = local.run(&endpoint, &["hub", "update"], &[V7]).await;
        assert_eq!(update, "the hub is updating to 1.2.3\n");

        let (pair, ()) = tokio::join!(local.run(&endpoint, &["device", "pair"], &[V7]), local.pair_once_waited_for());
        assert!(pair.contains("Pairing link:") && pair.ends_with("Paired with Phone\n"));
        let restart = local.run(&endpoint, &["hub", "restart"], &[V7]).await;
        assert_eq!(restart, "hub restart requested\n");
        endpoint.close().await;
    });
}

#[test]
fn listing_and_revoking_by_name_or_prefix_each_use_one_connection_on_seven() {
    let local = Local::new();
    local.hub.pairing().allow();
    test_hub::block_on(async {
        let endpoint = local.bind(&[V7]).await;
        for selector in ["Phone", "test-pho"] {
            let (pair, ()) =
                tokio::join!(local.run(&endpoint, &["device", "pair"], &[V7]), local.pair_once_waited_for());
            assert!(pair.ends_with("Paired with Phone\n"));
            let list = local.run(&endpoint, &["device", "list"], &[V7]).await;
            assert!(list.starts_with("test-pho  Phone  paired ") && list.contains("last seen"), "{list}");
            let revoked = local.run(&endpoint, &["device", "revoke", selector], &[V7]).await;
            assert!(revoked.starts_with("revoked Phone."), "{revoked}");
            let empty = local.run(&endpoint, &["device", "list"], &[V7]).await;
            assert!(empty.starts_with("no device has paired."), "{empty}");
        }
        endpoint.close().await;
    });
}

#[test]
fn application_commands_report_a_client_six_hub_as_incompatible() {
    let local = Local::with_daemon();
    test_hub::block_on(async {
        let endpoint = local.bind(&[V6]).await;
        for args in [
            ["hub", "status"],
            ["hub", "stop"],
            ["hub", "restart"],
            ["hub", "update"],
            ["hub", "running"],
            ["device", "list"],
        ] {
            let reject = async {
                assert!(endpoint.accept().await.unwrap().await.is_err(), "{args:?} dialed Client 6");
            };
            let (output, ()) =
                timeout(WITHIN, async { tokio::join!(local.command(&args).output(), reject) }).await.unwrap();
            let output = output.unwrap();
            assert!(!output.status.success(), "{args:?} succeeded");
            let stderr = String::from_utf8(output.stderr).unwrap();
            assert!(stderr.contains("no application protocol in common"), "{args:?}: {stderr}");
            assert!(output.stdout.is_empty(), "{args:?} printed a successful result");
        }
        assert!(!local.paths.log.exists(), "a replacement was attempted");
        endpoint.close().await;
    });
}

#[test]
fn losing_the_first_status_read_during_startup_negotiates_again_without_forcing_six() {
    let local = Local::with_daemon();
    local.hub.pairing().allow();
    local.lock.unlock().unwrap();
    test_hub::block_on(async {
        let endpoint = local.bind(ClientProtocol::SUPPORTED).await;
        let serve = async {
            waiting::task::until(WITHIN, "the starting hub never took its lock", || local.try_lock_on_startup()).await;
            let first = endpoint.accept().await.unwrap().await.unwrap();
            assert_eq!(first.alpn(), V7.alpn());
            let _opening = first.accept_bi().await.unwrap();
            first.close(0u32.into(), b"lost admission");

            let next = endpoint.accept().await.unwrap().await.unwrap();
            assert_eq!(next.alpn(), V7.alpn());
            assert_eq!(next.remote_id(), first.remote_id());
            local.list_client();
            tokio::join!(local.hub.hub().clone().serve_loopback(next), local.pair_once_waited_for());
        };
        let output = local.command(&["device", "pair"]).output();
        let ((), result) = timeout(WITHIN, async { tokio::join!(serve, output) }).await.unwrap();
        let output = result.unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8(output.stdout).unwrap().ends_with("Paired with Phone\n"));
        endpoint.close().await;
    });
}

#[test]
fn pairing_never_redials_on_refusal_or_on_losing_the_wait_after_issuing_a_link() {
    let local = Local::new();
    local.hub.pairing().allow();
    test_hub::block_on(async {
        let endpoint = local.bind(ClientProtocol::SUPPORTED).await;
        for admitted in [false, true] {
            let mut command = local.command(&["device", "pair"]);
            let child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
            let wire = timeout(WITHIN, async { endpoint.accept().await.unwrap().await.unwrap() }).await.unwrap();
            assert_eq!(wire.alpn(), V7.alpn());
            // The endpoint checked the file. On the first attempt the hub no longer lists the same key.
            if admitted {
                local.list_client();
            }
            let serving = tokio::spawn(local.hub.hub().clone().serve_loopback(wire.clone()));
            let disconnect = async {
                if admitted {
                    waiting::task::until(WITHIN, "no pairing watch", || local.hub.hub().pairing_watchers() == 1).await;
                    wire.close(0u32.into(), b"lost wait");
                }
            };
            let finish = async {
                tokio::select! {
                    result = child.wait_with_output() => result.unwrap(),
                    _ = endpoint.accept() => panic!("pairing dialed again"),
                }
            };
            let ((), output) = timeout(WITHIN, async { tokio::join!(disconnect, finish) }).await.unwrap();
            assert!(!output.status.success());
            let error = String::from_utf8(output.stderr).unwrap();
            let expected = if admitted { "waiting for a device to pair" } else { "was revoked" };
            assert!(error.contains(expected), "{error}");
            assert_eq!(
                String::from_utf8(output.stdout).unwrap().matches("Pairing link:").count(),
                usize::from(admitted)
            );
            timeout(WITHIN, serving).await.unwrap().unwrap();
        }
        endpoint.close().await;
    });
}
