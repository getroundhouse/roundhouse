use std::sync::Arc;

use client_core::records::Snapshot;
use client_core::{ClientError, refusals};
use client_ui::model_selection::Choices;
use client_ui::model_selection::settings::{Editor, Preview, SavePreferences};
use client_ui::use_subscription;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{
    AnyElement, App, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, Subscription, Window, div,
};
use protocol::client::agent_catalog::{AgentCatalogClient, Catalog};
use protocol::model::{ChatId, ProviderName};
use protocol::model_scale::ScaleLevelId;

use super::panel::Closes;
use super::{Body, OfHub, Page, PageId, Within, layout};

const ABOUT: &str = "Intelligence levels and the models at each, by agent and effort. The level new workspaces start \
                     at, the default model and model speeds.";

pub(super) fn page(hub: &OfHub) -> Page {
    let (records, enabled) = (hub.records.clone(), hub.asking.is_some());
    let draw = Box::new(move |within: &Within| {
        ModelsPage { records: records.clone(), enabled, within: within.clone() }.into_any_element()
    });
    let body = Body::Own { about: ABOUT, draw };
    Page { id: PageId::Models(ModelPage::All), name: "Models".into(), icon: Lucide::Brain, body }
}

#[derive(IntoElement)]
struct ModelsPage {
    records: Snapshot,
    enabled: bool,
    within: Within,
}

impl RenderOnce for ModelsPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let page = match self.within.chosen.read(cx) {
            Some(PageId::Models(page)) => page.clone(),
            _ => ModelPage::All,
        };
        page.draw(&self.within, &self.records, self.enabled, window, cx)
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum ModelPage {
    All,
    Chat(ChatId, Option<ScaleLevelId>),
    Workspace(ProviderName, Option<ScaleLevelId>),
}

struct Kept {
    editor: Entity<Editor>,
    api: AgentCatalogClient,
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
        let (provider, chat) = match self {
            Self::All => return Preview::default(),
            Self::Workspace(provider, _) => (provider, None),
            Self::Chat(id, _) => {
                let owner = within.chosen.entity_id();
                let view = use_subscription(
                    format!("model-chat-{owner}-{id}"),
                    within.chat_controls.state(id.clone()),
                    window,
                    cx,
                );
                let Ok(Some(chat)) = view.fresh() else { return Preview::default() };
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
        let chat = chat.map(|chat| Choices::for_chat(catalog.clone(), provider, &chat, records));
        Preview { workspace: Some((name, workspace)), chat }
    }

    fn draw(
        &self,
        within: &Within,
        records: &Snapshot,
        enabled: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        if !enabled {
            return div().child("Waiting for the hub…").into_any_element();
        }
        let owner = within.chosen.entity_id();
        let catalog = use_subscription(format!("model-catalog-{owner}"), within.catalog.current(), window, cx);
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
            let events = listen(&editor, cx);
            // When a search field disappears, Escape should still reach the page underneath it.
            let focus = cx.focus_handle();
            let refocus = cx.on_focus_lost(window, |kept, w, cx| {
                if let Some(kept) = kept
                    && w.focus_lost_restore_target(cx).as_ref() == Some(&kept.focus)
                {
                    w.focus(&kept.focus, cx);
                }
            });
            Some(Kept { editor, api: within.catalog.clone(), focus, _events: events, _refocus: refocus })
        });
        let form = state.update(cx, |kept, _| {
            let kept = kept.as_mut()?;
            kept.api = within.catalog.clone();
            Some((kept.editor.clone(), kept.focus.clone()))
        });
        let Some((editor, focus)) = form else { return div().child("Model settings unavailable.").into_any_element() };
        editor.update(cx, |t, cx| t.update(catalog, preview, width, cx));
        if editor.read(cx).can_go_back() {
            let target = editor.clone();
            within.open_panel.drawn(&Closes::new(move |_, cx| target.update(cx, Editor::back)));
        }
        layout::page(layout::FORM).track_focus(&focus).child(editor).into_any_element()
    }
}

fn listen(editor: &Entity<Editor>, cx: &mut Context<Option<Kept>>) -> Subscription {
    cx.subscribe(editor, |kept, editor, SavePreferences(prefs), cx| {
        let Some(Kept { api, .. }) = kept else { return };
        let editor = editor.downgrade();
        let save = api.save_preferences(prefs.clone()).enqueue().unwrap_or_else(rrpc::CommandReply::failed);
        cx.spawn(async move |_, cx| {
            let result =
                save.await.map(|prefs| prefs.rev).map_err(|e| refusals::couldnt("save model settings", &e.into()));
            let _ = editor.update(cx, |t, cx| t.saved(result, cx));
        })
        .detach();
    })
}
