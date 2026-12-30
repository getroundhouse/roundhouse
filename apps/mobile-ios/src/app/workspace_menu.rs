//! Archive asks first, since the phone can't bring a workspace back.

use std::collections::HashMap;
use std::rc::Rc;

use client_core::marking::{self, Mark};
use client_ui::CommandHandle;
use gpui_kit::component::input::InputState;
use gpui_kit::component::v_flex;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, SharedString, Styled as _,
    Window,
};
use look::{ButtonKind, ControlSize, FieldKind, Space};
use protocol::client::chat_lists::{ChatRow, WorkspaceRow};
use protocol::client::workspaces::{WorkspaceArchive, WorkspaceRegenerateTitle, WorkspaceRename, WorkspacesClient};
use protocol::model::{Title, TitleError, WorkspaceId};

use super::MobileApp;
use super::asking::Asking;
use crate::safe_area;

pub(super) struct Renaming {
    id: WorkspaceId,
    field: Entity<InputState>,
}

impl MobileApp {
    pub(super) fn workspace_menu(
        &self,
        workspace: &WorkspaceRow,
        cx: &mut Context<Self>,
    ) -> impl Fn(look::Menu, &mut Window, &mut App) -> look::Menu + 'static {
        let this = cx.weak_entity();
        let (to_mark, to_rename, to_retitle, to_ask) = (this.clone(), this.clone(), this.clone(), this);
        let marking = move |chats: &[ChatRow], _: &App| {
            marking::workspace_marking(chats, ChatRow::unread).map(|(mark, chats)| {
                let to_mark = to_mark.clone();
                let does: client_ui::Choose = Rc::new(move |_, cx| {
                    let _ = to_mark.update(cx, |app, cx| app.mark_chats(mark, chats.clone(), cx));
                });
                (mark, does)
            })
        };
        let (renamed, retitled, archived) = (workspace.id.clone(), workspace.id.clone(), workspace.id.clone());
        let named = SharedString::from(workspace.label().to_string());
        let (retitling, archiving) = self.followed().map_or((false, false), |followed| {
            let waiting = |commands: &HashMap<WorkspaceId, CommandHandle>| {
                commands.get(&workspace.id).is_some_and(|command| command.status(cx).is_waiting())
            };
            (waiting(&followed.retitling), waiting(&followed.archiving))
        });
        client_ui::WorkspaceMenu {
            pin: None,
            rename: Rc::new(move |window, cx| {
                let _ = to_rename.update(cx, |app, cx| app.start_renaming(&renamed, window, cx));
            }),
            retitle: Rc::new(move |_, cx| {
                let _ = to_retitle.update(cx, |app, cx| app.regenerate_title(retitled.clone(), cx));
            }),
            archive: Rc::new(move |_, cx| {
                let asking = Asking::Archive { id: archived.clone(), named: named.clone() };
                let _ = to_ask.update(cx, |app, cx| app.ask(Some(asking), cx));
            }),
            retitling,
            archiving,
        }
        .of(workspace, self.ready_hub(cx), cx.weak_entity(), marking)
    }

    fn mark_chats(&mut self, mark: Mark, chats: Vec<ChatRow>, cx: &mut Context<Self>) {
        let Some(hub) = self.ready_hub(cx) else { return };
        let marking = mark.chats(&hub, chats);
        cx.spawn(async move |this, cx| {
            if let Err(e) = marking.recv().await {
                let said = mark.couldnt_mark_the_workspace(&e);
                let _ = this.update(cx, |app, cx| app.say(said, cx));
            }
        })
        .detach();
    }

    fn regenerate_title(&mut self, id: WorkspaceId, cx: &mut Context<Self>) {
        let (Some(hub), Some(key)) = (self.ready_hub(cx), self.shown_key()) else { return };
        let Some(followed) = self.followed.get_mut(&key) else { return };
        let command = followed.retitling.entry(id.clone()).or_insert_with(|| CommandHandle::new(cx));
        let request = WorkspaceRegenerateTitle { id };
        let this = cx.weak_entity();
        command.start_outcome(
            || hub.send(|api: WorkspacesClient| api.regenerate_title(request)),
            move |answer, cx| {
                let _ = this.update(cx, |app, cx| {
                    if let Err(e) = answer {
                        app.say(client_core::refusals::couldnt("regenerate the title", &e), cx);
                    }
                    cx.notify();
                });
            },
            cx,
        );
    }

    /// With no connection the sheet stays, to be tried again once the hub's back.
    pub(super) fn archive(&mut self, id: WorkspaceId, force: bool, cx: &mut Context<Self>) {
        let (Some(hub), Some(key)) = (self.ready_hub(cx), self.shown_key()) else {
            return self.say(client_core::refusals::couldnt("archive", &rrpc::Error::Disconnected.into()), cx);
        };
        self.ask(None, cx);
        let Some(followed) = self.followed.get_mut(&key) else { return };
        let command = followed.archiving.entry(id.clone()).or_insert_with(|| CommandHandle::new(cx));
        let request = WorkspaceArchive { id: id.clone(), force };
        let this = cx.weak_entity();
        command.start_outcome(
            || hub.send(|api: WorkspacesClient| api.archive(request)),
            move |answer, cx| {
                let _ = this.update(cx, |app, cx| {
                    let Some(followed) = app.followed.get_mut(&key) else { return };
                    if let Err(e) = answer {
                        match e.would_lose().filter(|_| !force) {
                            Some(reason) => {
                                followed.asking = Some(Asking::ArchiveAnyway { id, reason: reason.to_owned().into() });
                            }
                            None => app.say(client_core::refusals::couldnt("archive", &e), cx),
                        }
                    }
                    cx.notify();
                });
            },
            cx,
        );
    }

    fn start_renaming(&mut self, id: &WorkspaceId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(records) = self.link().and_then(|link| link.read(cx).snapshot()) else { return };
        let Some(current) = records.workspace(id).map(|w| w.label().to_string()) else { return };
        let field = cx.new(|cx| InputState::new(window, cx).default_value(current));
        field.update(cx, |field, cx| {
            field.select_all(window, cx);
            field.focus(window, cx);
        });
        if let Some(followed) = self.followed_mut() {
            followed.renaming = Some(Renaming { id: id.clone(), field });
        }
        cx.notify();
    }

    fn rename(&mut self, cx: &mut Context<Self>) {
        let Some(followed) = self.followed_mut() else { return };
        let Some(renaming) = &followed.renaming else { return };
        let title = renaming.field.read(cx).value().to_string();
        if Title::typed(&title) == Err(TitleError::Empty) {
            return;
        }
        let id = renaming.id.clone();
        let Some(hub) = self.hub(cx).filter(client_core::Hub::caught_up) else {
            return self
                .say(client_core::refusals::couldnt("rename the workspace", &rrpc::Error::Disconnected.into()), cx);
        };
        if let Some(followed) = self.followed_mut() {
            followed.renaming = None;
        }
        cx.notify();
        let renaming = hub.send(|api: WorkspacesClient| api.rename(WorkspaceRename { id, title }));
        cx.spawn(async move |this, cx| {
            if let Err(why) = client_core::refusals::worded("rename the workspace", renaming.await) {
                let _ = this.update(cx, |app, cx| app.say(why, cx));
            }
        })
        .detach();
    }

    pub(super) fn renaming_sheet(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let renaming = self.followed()?.renaming.as_ref()?;
        let bottom = safe_area::insets(window, cx).effective().bottom;
        let rename = look::button("rename-confirm", ButtonKind::Main, ControlSize::Large, "Rename")
            .on_click(cx.listener(|app, _, _, cx| app.rename(cx)));
        let holds = v_flex()
            .p(Space::Medium)
            .gap(Space::Medium)
            .child(look::field("rename-field", &renaming.field, FieldKind::Boxed, ControlSize::Large))
            .child(rename);
        let sheet = look::sheet()
            .id("renaming")
            .title("Rename workspace")
            .clear(bottom)
            .on_close(cx.listener(|app, _, _, cx| {
                if let Some(followed) = app.followed_mut() {
                    followed.renaming = None;
                }
                cx.notify();
            }))
            .child(holds);
        Some(sheet.into_any_element())
    }
}
