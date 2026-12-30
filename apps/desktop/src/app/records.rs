use std::sync::Arc;
use std::time::Duration;

use client_core::RecordsFeed;
use gpui_kit::{Context, Task};
use protocol::model::{WorkspaceId, WorkspaceStatus};

use super::AppView;
use crate::prompt_cache;
use crate::workspace_pane::WorkspacePane;

impl AppView {
    /// A command's answer and the corresponding list update can arrive in either order.
    pub(super) fn read_records(&mut self, cx: &mut Context<Self>) {
        let Some(feed) = self.feed() else { return };
        self.refresh(&feed, cx);
    }

    pub(super) fn refresh(&mut self, feed: &RecordsFeed, cx: &mut Context<Self>) {
        let records = feed.snapshot();
        if self.is_connected() {
            self.tool_sign_in.update(cx, |signing_in, cx| signing_in.follow(&records, cx));
        }
        // An incomplete directory says nothing about which panes or saved selection still belong here.
        if !records.workspaces_loaded() {
            return;
        }
        self.opening.follow(&records);
        self.drop_hidden_panes(&records);
        self.archive_failures.follow(&records, &mut self.notices);
        let changes = records.changes_since(&self.records);
        for (id, pane) in &self.panes {
            let retained = pane.read(cx);
            let reading = retained.needs_chat_reads();
            if !(reading || retained.follows_terminals() && changes.terminals(id)) {
                continue;
            }
            let Some(mut shown) = self.opening.pane(&records, id) else { continue };
            if !reading {
                shown.release_directory();
            }
            pane.update(cx, |p, cx| p.set_records(shown, cx));
        }
        let directory_changed = changes.workspaces();
        self.records = records;
        if directory_changed {
            self.telling.badge = self
                .records
                .workspaces()
                .iter()
                .filter(|row| client_core::marking::needs_notification_badge(row))
                .count();
            self.wind_cache_clock(cx);
        }
        self.refresh_history(cx);
        if let Some(id) = self.restored() {
            self.select(id, cx);
        } else {
            self.keep_or_replace_selection(cx);
        }
        // Once the selection has fallen back, so the workspace it falls back to is followed at its own level.
        self.say_what_shows();
        self.show_kept_in_draft(cx);
        self.show_records_in_add_project(cx);
        // After a reconnect, the pane on screen catches up once the records have, and the rest when they're shown.
        if let Some(pane) = self.selected_pane()
            && pane.read(cx).drawn()
        {
            pane.update(cx, WorkspacePane::catch_up);
        }
        self.read_on_screen_now(cx);
        cx.notify();
    }

    fn keep_or_replace_selection(&mut self, cx: &mut Context<Self>) {
        if self.archived.is_some() {
            return;
        }
        let still_there = self.selected().and_then(|id| self.workspace_to_show(id)).is_some_and(crate::sidebar::lists);
        if !still_there {
            self.select_a_fall_back(cx);
            self.keep_selected(cx);
        }
        if !still_there || !self.selected().is_some_and(|id| self.panes.contains_key(id)) {
            self.show_selected(cx);
        }
    }

    pub(super) fn follow_conversations(hub: &client_core::Hub, cx: &mut Context<Self>) -> Task<()> {
        let hub = hub.clone();
        let rounds = hub.rounds();
        let watch = hub.active_conversations();
        cx.spawn(async move |this, cx| {
            loop {
                let active = match watch.current() {
                    // A closed chat can need an end command on this connection.
                    Ok(Some(list)) if list.fresh && !hub.caught_up() => {
                        if rounds.recv_async().await.is_err() {
                            break;
                        }
                        continue;
                    }
                    Ok(Some(list)) if list.fresh => Some(list.value),
                    Ok(Some(_)) => None,
                    Ok(None) | Err(_) => Some(Arc::default()),
                };
                if let Some(active) = active {
                    let updated = this.update(cx, |app, cx| {
                        let Some(voices) = crate::conversing::voices(cx).cloned() else { return };
                        app.conversations.update(cx, |conversations, _| conversations.follow(active, &voices));
                        cx.refresh_windows();
                    });
                    if updated.is_err() {
                        break;
                    }
                }
                if watch.changed().recv_async().await.is_err() {
                    break;
                }
            }
        })
    }

    pub(crate) fn expiring_in_ms(&self, id: &WorkspaceId, now_ms: i64) -> Option<i64> {
        let row = self.records.workspace(id)?;
        if row.status != WorkspaceStatus::Ready {
            return None;
        }
        prompt_cache::soonest_expiring(&row.activity.expirations, now_ms)
    }

    /// The pane on screen keeps the line above its composer up to date itself.
    fn wind_cache_clock(&mut self, cx: &mut Context<Self>) {
        let ready = self.records.workspaces().iter().filter(|row| row.status == WorkspaceStatus::Ready);
        let expirations = ready.flat_map(|row| &row.activity.expirations);
        let Some(wait_ms) = prompt_cache::next_change_in_ms(expirations, look::now_ms(cx)) else {
            self.cache_clock = None;
            return;
        };
        self.cache_clock = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(wait_ms.unsigned_abs())).await;
            let _ = this.update(cx, |t, cx| {
                t.wind_cache_clock(cx);
                cx.notify();
            });
        }));
    }
}
