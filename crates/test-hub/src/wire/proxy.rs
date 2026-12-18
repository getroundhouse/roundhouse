use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use hub::Hub;
use protocol::client::listed::Listed;
use protocol::client::{ClientFrame, ClientRequest, HubFrame, ReplyOutcome};
use protocol::frame;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf};
use tokio::sync::mpsc;

use super::handles::HeldList;
use super::rules::{WireAction, WireRules};
use crate::pipe::{AsyncPipeReader, AsyncPipeWriter};

const DUPLEX_BYTES: usize = 64 * 1024;
/// The key each connection's client is admitted by, which the hub lists under the name, as a client on the hub's
/// machine lists itself.
pub(crate) const CLIENT_KEY: &str = "a-test-key";
pub(crate) const CLIENT_NAME: &str = "test";
static NEXT_CONNECTION: AtomicU64 = AtomicU64::new(1);

/// Connects `(client_read, client_write)` to `hub::serve_stream` through the `rules` interceptor, as a client the hub
/// admitted by `key`.
pub(crate) fn serve(
    hub: Arc<Hub>,
    rules: WireRules,
    key: String,
    client_read: AsyncPipeReader,
    client_write: AsyncPipeWriter,
) {
    let conn_id = NEXT_CONNECTION.fetch_add(1, Ordering::Relaxed);
    let (proxy_side, hub_side) = tokio::io::duplex(DUPLEX_BYTES);
    let (hub_read, hub_write) = tokio::io::split(hub_side);
    let (from_hub, to_hub) = tokio::io::split(proxy_side);
    let (out_tx, out_rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let (hub_tx, hub_rx) = mpsc::unbounded_channel::<String>();

    tokio::spawn(async move { hub::serve_stream(hub, &key, hub_read, hub_write).await });
    tokio::spawn(write_to_client(client_write, out_rx));
    tokio::spawn(write_to_hub(to_hub, hub_rx));
    tokio::spawn(forward_from_hub(from_hub, out_tx.clone(), rules.clone()));
    tokio::spawn(forward_from_client(conn_id, client_read, hub_tx, out_tx, rules));
}

/// Ends the hub's side of the connection once the client's has ended, whatever is still held.
async fn write_to_hub(mut to_hub: WriteHalf<DuplexStream>, mut rx: mpsc::UnboundedReceiver<String>) {
    while let Some(line) = rx.recv().await {
        if send_line(&mut to_hub, &line).await.is_err() {
            break;
        }
    }
    let _ = to_hub.shutdown().await;
}

async fn write_to_client(mut write: AsyncPipeWriter, mut rx: mpsc::UnboundedReceiver<Vec<u8>>) {
    while let Some(bytes) = rx.recv().await {
        if write.write_all(&bytes).await.is_err() {
            break;
        }
    }
    let _ = write.shutdown().await;
}

async fn forward_from_client(
    conn_id: u64,
    client_read: AsyncPipeReader,
    to_hub: mpsc::UnboundedSender<String>,
    out_tx: mpsc::UnboundedSender<Vec<u8>>,
    rules: WireRules,
) {
    let mut lines = BufReader::new(client_read).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(ClientFrame { id, request }) = frame::decode::<ClientFrame>(line.as_bytes()) else {
            let _ = to_hub.send(line);
            continue;
        };
        rules.asked.heard(&request);
        if is_file_or_folder_read(&request) && rules.hangs_up_reading.now() {
            rules.held_list.hold();
            break;
        }
        if let ClientRequest::Subscribe(subscribe) = &request {
            rules.following.note_subscribe(conn_id, subscribe);
        }
        match rules.intercept(&request) {
            WireAction::HoldForever => {}
            WireAction::Reply(outcome) => spawn_reply(id, *outcome, out_tx.clone(), rules.clone()),
            WireAction::Forward => {
                if to_hub.send(line).is_err() {
                    break;
                }
            }
            WireAction::Hold(gate) => hold_request(&gate, line, &to_hub),
        }
    }
    rules.following.ended(conn_id);
}

/// Sends `line` on once `gate` lets go, unless the connection has ended by then.
fn hold_request(gate: &HeldList, line: String, to_hub: &mpsc::UnboundedSender<String>) {
    if !gate.holds_back() {
        let _ = to_hub.send(line);
        return;
    }
    let (gate, to_hub) = (gate.clone(), to_hub.downgrade());
    tokio::spawn(async move {
        gate.wait().await;
        if let Some(to_hub) = to_hub.upgrade() {
            let _ = to_hub.send(line);
        }
    });
}

fn spawn_reply(id: u64, outcome: ReplyOutcome, out_tx: mpsc::UnboundedSender<Vec<u8>>, rules: WireRules) {
    let reply = HubFrame::Reply { id, outcome };
    let Ok(encoded) = frame::encode(&reply) else { return };
    if rules.held_replies.holds_back() {
        tokio::spawn(async move {
            rules.held_replies.wait().await;
            let _ = out_tx.send(encoded);
        });
    } else {
        let _ = out_tx.send(encoded);
    }
}

async fn forward_from_hub(from_hub: ReadHalf<DuplexStream>, out_tx: mpsc::UnboundedSender<Vec<u8>>, rules: WireRules) {
    let mut lines = BufReader::new(from_hub).lines();
    let (flush_tx, mut flush_rx) = mpsc::unbounded_channel::<u64>();
    let mut held_hub_sub: Option<(u64, Vec<Vec<u8>>)> = None;

    loop {
        tokio::select! {
            biased;
            Some(sub_id) = flush_rx.recv() => {
                if let Some((_, buffered)) = held_hub_sub.take_if(|(id, _)| *id == sub_id) {
                    for frame in buffered {
                        if out_tx.send(frame).is_err() {
                            return;
                        }
                    }
                }
            }
            read = lines.next_line() => {
                let Ok(Some(line)) = read else { break };
                if !handle_hub_line(&line, &rules, &out_tx, &flush_tx, &mut held_hub_sub) {
                    break;
                }
            }
        }
    }
}

fn handle_hub_line(
    line: &str,
    rules: &WireRules,
    out_tx: &mpsc::UnboundedSender<Vec<u8>>,
    flush_tx: &mpsc::UnboundedSender<u64>,
    held_hub_sub: &mut Option<(u64, Vec<Vec<u8>>)>,
) -> bool {
    let Ok(mut frame) = frame::decode::<HubFrame>(line.as_bytes()) else {
        return out_tx.send(format!("{line}\n").into_bytes()).is_ok();
    };
    if rules.mask_switches.load(Ordering::Relaxed) {
        mask_switches(&mut frame);
    }
    if rules.omit_updates.load(Ordering::Relaxed) && omit_update(&mut frame) {
        return true;
    }
    if rules.omit_providers.load(Ordering::Relaxed) && omit_provider(&mut frame) {
        return true;
    }
    if let HubFrame::Listed { listed: Listed::Hub(records), .. } = &mut frame
        && rules.older_tool_servers.load(std::sync::atomic::Ordering::Relaxed)
        && let Some(settings) = &mut records.hub_settings
    {
        settings.project_tool_servers = false;
    }
    if rules.omit_models.load(Ordering::Relaxed) && omit_models(&mut frame) {
        return true;
    }
    let Ok(encoded) = frame::encode(&frame) else { return true };

    let gate = match &frame {
        HubFrame::Reply { .. } => Some(&rules.held_replies),
        HubFrame::Notice { notice: protocol::client::HubNotice::Workspace(_), .. } => Some(&rules.held_workspaces),
        _ => None,
    };
    if let Some(held) = gate.filter(|gate| gate.holds_back()) {
        let (out_tx, held) = (out_tx.clone(), held.clone());
        tokio::spawn(async move {
            held.wait().await;
            let _ = out_tx.send(encoded);
        });
        return true;
    }

    if let Some((held_id, buffered)) = held_hub_sub.as_mut()
        && frame_subscription(&frame) == Some(*held_id)
    {
        buffered.push(encoded);
        return true;
    }

    if let HubFrame::Listed { subscription_id, listed: Listed::Hub(_) } = &frame
        && rules.held_list.holds_back()
    {
        let sub_id = *subscription_id;
        *held_hub_sub = Some((sub_id, vec![encoded]));
        let (held, flush_tx) = (rules.held_list.clone(), flush_tx.clone());
        tokio::spawn(async move {
            held.wait().await;
            let _ = flush_tx.send(sub_id);
        });
        return true;
    }

    out_tx.send(encoded).is_ok()
}

fn mask_switches(frame: &mut HubFrame) {
    use protocol::client::{ClientResponse, HubNotice};

    let settings = match frame {
        HubFrame::Listed { listed: Listed::Hub(records), .. } => records.hub_settings.as_mut(),
        HubFrame::Notice { notice: HubNotice::HubSettings(settings), .. }
        | HubFrame::Reply { outcome: ReplyOutcome::Response(ClientResponse::HubSettings(settings)), .. } => {
            Some(settings)
        }
        _ => None,
    };
    if let Some(s) = settings {
        s.keep_awake = !s.keep_awake;
        s.browser_on = None;
        s.auto_update = None;
        s.computer_on = None;
        s.codex_apps_on = None;
        s.allow_asked_in_full_access = None;
    }
}

fn omit_update(frame: &mut HubFrame) -> bool {
    use protocol::client::HubNotice;
    use protocol::model::{Observation, ObservationKey, RecordKey};

    if let HubFrame::Listed { listed: Listed::Hub(records), .. } = frame {
        records.hub_update = None;
        records.observations.retain(|o| !matches!(o, Observation::ReleaseOffered { .. }));
    }
    matches!(
        frame,
        HubFrame::Notice {
            notice: HubNotice::HubUpdate(_)
                | HubNotice::Removed { record: RecordKey::HubUpdate, .. }
                | HubNotice::Observation(Observation::ReleaseOffered { .. })
                | HubNotice::ObservationRemoved { observation: ObservationKey::ReleaseOffered, .. },
            ..
        }
    )
}

fn omit_provider(frame: &mut HubFrame) -> bool {
    use protocol::client::HubNotice;
    use protocol::model::{Observation, ObservationKey, RecordKey};

    if let HubFrame::Listed { listed: Listed::Hub(records), .. } = frame {
        records.providers.clear();
        records.observations.retain(|o| !matches!(o, Observation::ProviderDeclared { .. }));
    }
    matches!(
        frame,
        HubFrame::Notice {
            notice: HubNotice::Provider(_)
                | HubNotice::Removed { record: RecordKey::Provider { .. }, .. }
                | HubNotice::Observation(Observation::ProviderDeclared { .. })
                | HubNotice::ObservationRemoved { observation: ObservationKey::ProviderDeclared { .. }, .. },
            ..
        }
    )
}

fn omit_models(frame: &mut HubFrame) -> bool {
    use protocol::client::{ClientResponse, HubNotice};
    use protocol::model::{ModelLookup, Observation, ObservationKey, RecordKey};

    if let HubFrame::Listed { listed: Listed::Hub(records), .. } = frame {
        records.model_lists.clear();
        records.observations.retain(|o| !matches!(o, Observation::ModelCatalog { .. }));
    }
    if let HubFrame::Reply { outcome: ReplyOutcome::Response(ClientResponse::ModelList(list)), .. } = frame {
        list.lookup = ModelLookup::Failed { message: "used the old discovery reply".into() };
    }
    matches!(
        frame,
        HubFrame::Notice {
            notice: HubNotice::ModelList(_)
                | HubNotice::Removed { record: RecordKey::ModelList(_), .. }
                | HubNotice::Observation(Observation::ModelCatalog { .. })
                | HubNotice::ObservationRemoved { observation: ObservationKey::ModelCatalog { .. }, .. },
            ..
        }
    )
}

fn frame_subscription(frame: &HubFrame) -> Option<u64> {
    match frame {
        HubFrame::Event { subscription_id, .. }
        | HubFrame::Tail { subscription_id, .. }
        | HubFrame::Delta { subscription_id, .. }
        | HubFrame::Notice { subscription_id, .. }
        | HubFrame::Terminal { subscription_id, .. }
        | HubFrame::TerminalPicture { subscription_id, .. }
        | HubFrame::Listed { subscription_id, .. } => Some(*subscription_id),
        HubFrame::Reply { .. } => None,
    }
}

fn is_file_or_folder_read(request: &ClientRequest) -> bool {
    matches!(
        request,
        ClientRequest::AttachmentRead(_)
            | ClientRequest::NewWorkspaceDraftFileRead(_)
            | ClientRequest::WorkspaceFileRead(_)
            | ClientRequest::WorkspaceFolderRead(_)
    )
}

async fn send_line(write: &mut WriteHalf<DuplexStream>, line: &str) -> std::io::Result<()> {
    write.write_all(line.as_bytes()).await?;
    write.write_all(b"\n").await?;
    write.flush().await
}
