use std::sync::Arc;

use client_core::records::Snapshot;
use client_core::{ClientError, refusals};
use client_ui::model_selection::Choices;
use client_ui::model_selection::settings::{Editor, Event, Preview};
use client_ui::use_subscription;
use gpui_kit::{
    AnyElement, App, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Subscription, Window, div,
};
use protocol::client::agent_catalog::{AgentCatalogClient, Catalog};
use protocol::model::{ProviderName, SessionId};
use protocol::model_scale::ScaleLevelId;

use super::panel::Closes;
use super::{Asking, PageId, Within, layout};

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum ModelPage {
    All,
    Chat(SessionId, Option<ScaleLevelId>),
    Workspace(ProviderName, Option<ScaleLevelId>),
}

struct Kept {
    editor: Entity<Editor>,
    asking: Asking,
    focus: FocusHandle,
    _events: Subscription,
    _refocus: Subscription,
}

impl ModelPage {
    fn preview(
        &self,
        within: &Within,
        records: &Snapshot,
        catalog: &Arc<Catalog>,
        window: &mut Window,
        cx: &mut App,
    ) -> Preview {
        let (provider, session) = match self {
            Self::All => return Preview::default(),
            Self::Workspace(provider, _) => (provider, None),
            Self::Chat(id, _) => {
                let Some(chat) = records.session(id) else { return Preview::default() };
                let Some(workspace) = records.workspace(&chat.workspace_id) else { return Preview::default() };
                (&workspace.provider, Some(chat))
            }
        };
        let name = if provider.is_local() {
            if within.here { crate::names::HERE.to_owned() } else { within.hub_name.clone() }
        } else {
            let list = within.configurations(records, window, cx).ok();
            crate::names::provider(list.as_ref().map(|v| v.value.as_ref()), provider).to_owned()
        };
        let workspace = Choices::new(catalog.clone(), provider, None, None, |kind| records.agents().of(kind).is_some());
        let chat = session.map(|chat| Choices::for_chat(catalog.clone(), provider, chat, records));
        Preview { workspace: Some((name, workspace)), chat }
    }

    pub(super) fn draw(
        &self,
        within: &Within,
        records: &Snapshot,
        asking: Option<&Asking>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let chosen = within.chosen.clone();
        let focus = within.focus.clone();
        let back = move |window: &mut Window, cx: &mut App| {
            chosen.update(cx, |page, cx| {
                *page = Some(PageId::Agents);
                cx.notify();
            });
            window.focus(&focus, cx);
        };
        within.open_panel.drawn(&Closes::new(back.clone()));
        let Some(asking) = asking else { return div().child("Waiting for the hub…").into_any_element() };
        let owner = within.chosen.entity_id();
        let catalog = use_subscription(
            format!("model-catalog-{owner}"),
            &within.linked,
            |api: AgentCatalogClient| api.current(),
            window,
            cx,
        );
        let catalog = match catalog.fresh() {
            Ok(Some(catalog)) => catalog,
            Ok(None) => return div().child("Loading models…").into_any_element(),
            Err(error) => return div().child(ClientError::from(error).to_string()).into_any_element(),
        };
        let level = match self {
            Self::All => None,
            Self::Chat(_, level) | Self::Workspace(_, level) => *level,
        };
        let width = within.width.min(layout::FORM);
        let preview = self.preview(within, records, &catalog, window, cx);
        let state = window.use_keyed_state(format!("models-{owner}"), cx, |window, cx| {
            let editor = Editor::open(catalog.clone(), preview.clone(), level, width, window, cx)?;
            let events = listen(&editor, back, window, cx);
            // When a search field disappears, Escape should still reach the page underneath it.
            let focus = cx.focus_handle();
            let refocus = cx.on_focus_lost(window, |kept, w, cx| {
                if let Some(kept) = kept
                    && w.focus_lost_restore_target(cx).as_ref() == Some(&kept.focus)
                {
                    w.focus(&kept.focus, cx);
                }
            });
            Some(Kept { editor, asking: asking.clone(), focus, _events: events, _refocus: refocus })
        });
        let form = state.update(cx, |kept, _| {
            let kept = kept.as_mut()?;
            kept.asking = asking.clone();
            Some((kept.editor.clone(), kept.focus.clone()))
        });
        let Some((editor, focus)) = form else { return div().child("Model settings unavailable.").into_any_element() };
        editor.update(cx, |t, cx| t.update(catalog, preview, width, cx));
        let target = editor.clone();
        within.open_panel.drawn(&Closes::new(move |_, cx| target.update(cx, Editor::back)));
        layout::page(layout::FORM).track_focus(&focus).child(editor).into_any_element()
    }
}

fn listen(
    editor: &Entity<Editor>,
    back: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut Context<Option<Kept>>,
) -> Subscription {
    cx.subscribe_in(editor, window, move |kept, editor, event, window, cx| {
        let Some(Kept { asking, .. }) = kept else { return };
        let editor = editor.downgrade();
        match event {
            Event::Save(prefs) => {
                let prefs = prefs.clone();
                let save = asking.hub.send(|api: AgentCatalogClient| api.save_preferences(prefs));
                cx.spawn(async move |_, cx| {
                    let result = save.await.map_err(|e| refusals::couldnt("save model settings", &e.into()));
                    let _ = editor.update(cx, |t, cx| t.saved(result, cx));
                })
                .detach();
            }
            Event::Back => back(window, cx),
        }
    })
}
