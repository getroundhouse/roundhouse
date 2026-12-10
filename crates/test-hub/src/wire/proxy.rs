use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use hub::Hub;
use protocol::client::listed::Listed;
use protocol::client::{ClientFrame, ClientRequest, ClientResponse, HubFrame, ReplyOutcome};
use protocol::frame;
use protocol::model::Level;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf};
use tokio::sync::mpsc;

use super::rules::{WireAction, WireRules};
use crate::pipe::{AsyncPipeReader, AsyncPipeWriter};

const DUPLEX_BYTES: usize = 64 * 1024;
static NEXT_CONNECTION: AtomicU64 = AtomicU64::new(1);

/// Connects `(client_read, client_write)` to `hub::serve_stream` through the `rules` interceptor.
pub(crate) fn serve(hub: Arc<Hub>, rules: WireRules, client_read: AsyncPipeReader, client_write: AsyncPipeWriter) {
    let conn_id = NEXT_CONNECTION.fetch_add(1, Ordering::Relaxed);
    let (proxy_side, hub_side) = tokio::io::duplex(DUPLEX_BYTES);
    let (hub_read, hub_write) = tokio::io::split(hub_side);
    let (from_hub, to_hub) = tokio::io::split(proxy_side);
    let (out_tx, out_rx) = mpsc::unbounded_channel::<Vec<u8>>();

    tokio::spawn(hub::serve_stream(hub, hub_read, hub_write));
    tokio::spawn(write_to_client(client_write, out_rx));
    tokio::spawn(forward_from_hub(from_hub, out_tx.clone(), rules.clone()));
    tokio::spawn(forward_from_client(conn_id, client_read, to_hub, out_tx, rules));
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
    mut to_hub: WriteHalf<DuplexStream>,
    out_tx: mpsc::UnboundedSender<Vec<u8>>,
    rules: WireRules,
) {
    let mut lines = BufReader::new(client_read).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(ClientFrame { id, request }) = frame::decode::<ClientFrame>(line.as_bytes()) else {
            let _ = send_line(&mut to_hub, &line).await;
            continue;
        };
        rules.asked.heard(&request);
        if is_file_read(&request) && rules.hangs_up_reading.now() {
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
                if send_line(&mut to_hub, &line).await.is_err() {
                    break;
                }
            }
        }
    }
    rules.following.ended(conn_id);
    let _ = to_hub.shutdown().await;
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
                if let Some((held_id, buffered)) = held_hub_sub.take_if(|(id, _)| *id == sub_id) {
                    let _ = held_id;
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
    if rules.older_hub_build
        && let HubFrame::Reply { outcome: ReplyOutcome::Response(ClientResponse::HubStatus(status)), .. } = &mut frame
    {
        status.keeps_workers = false;
    }
    let extra = extra_feed_frames(rules, &frame);
    let Ok(encoded) = frame::encode(&frame) else { return true };

    if matches!(frame, HubFrame::Reply { .. }) && rules.held_replies.holds_back() {
        let (out_tx, held) = (out_tx.clone(), rules.held_replies.clone());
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
        buffered.extend(extra);
        return true;
    }

    if let HubFrame::Listed { subscription_id, listed: Listed::Hub(_) } = &frame
        && rules.held_list.holds_back()
    {
        let sub_id = *subscription_id;
        let mut buffered = vec![encoded];
        buffered.extend(extra);
        *held_hub_sub = Some((sub_id, buffered));
        let (held, flush_tx) = (rules.held_list.clone(), flush_tx.clone());
        tokio::spawn(async move {
            held.wait().await;
            let _ = flush_tx.send(sub_id);
        });
        return true;
    }

    if out_tx.send(encoded).is_err() {
        return false;
    }
    extra.into_iter().all(|bytes| out_tx.send(bytes).is_ok())
}

fn extra_feed_frames(rules: &WireRules, frame: &HubFrame) -> Vec<Vec<u8>> {
    let HubFrame::Listed { subscription_id, listed } = frame else { return Vec::new() };
    let level = match listed {
        Listed::Hub(_) => Level::Hub,
        Listed::Workspace(ws) => Level::Workspace { id: ws.workspace_id.clone() },
        Listed::Session(s) => Level::Session { id: s.session_id.clone() },
        Listed::Reference(r) => Level::Reference { reference: r.reference.clone() },
        Listed::Unknown => return Vec::new(),
    };
    rules
        .feed_for(&level)
        .into_iter()
        .filter_map(|notice| {
            frame::encode(&HubFrame::Notice { subscription_id: *subscription_id, notice: notice.into() }).ok()
        })
        .collect()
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

fn is_file_read(request: &ClientRequest) -> bool {
    matches!(
        request,
        ClientRequest::AttachmentRead(_)
            | ClientRequest::NewWorkspaceDraftFileRead(_)
            | ClientRequest::WorkspaceFileRead(_)
    )
}

async fn send_line(write: &mut WriteHalf<DuplexStream>, line: &str) -> std::io::Result<()> {
    write.write_all(line.as_bytes()).await?;
    write.write_all(b"\n").await?;
    write.flush().await
}
