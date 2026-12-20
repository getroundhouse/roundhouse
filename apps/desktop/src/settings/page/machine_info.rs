use client_core::Hub;
use gpui_kit::{App, Context, Entity, Window};
use protocol::client::machines::{ChooseLocalCli, MachineInfo, ReadMachineInfo};

/// The hub's computer can be different from the one drawing Settings.
#[derive(Default)]
pub(super) struct Machine {
    pub info: Option<MachineInfo>,
    pub saving: bool,
    pub error: Option<String>,
}

impl Machine {
    pub(super) fn read(key: &str, hub: Option<&Hub>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        // Goes at client protocol 7 if it streams machine info. On 6, Settings reads a snapshot on opening.
        window.use_keyed_state(format!("machine-info-{key}-{}", hub.is_some()), cx, |_, cx| {
            let mut state = Self::default();
            if let Some(hub) = hub {
                state.request(hub, None, cx);
            }
            state
        })
    }

    pub(super) fn request(&mut self, hub: &Hub, change: Option<ChooseLocalCli>, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        self.saving = true;
        self.error = None;
        let reply = match change {
            Some(change) => hub.ask(change),
            None => hub.ask(ReadMachineInfo {}),
        };
        cx.spawn(async move |this, cx| {
            let answer = reply.recv().await;
            let _ = this.update(cx, |state, cx| {
                state.saving = false;
                match answer {
                    Ok(info) => state.info = Some(info),
                    // Goes at client protocol 7 with the guide’s update advice. Some hubs on 6 lack this request.
                    Err(e) if change.is_none() && e.is_unsupported() => {}
                    Err(e) => state.error = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
