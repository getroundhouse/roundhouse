use gpui_kit::{Context, Window};
use protocol::client::github_apps::{GithubAppInstallationsConnect, GithubAppRemove};
use protocol::model::GithubAppId;

use super::kept::{Asked, Kept};
use super::{app_words, words};
use crate::asking::{self, Question};

impl Kept {
    pub(super) fn connect_installations(&mut self, app: GithubAppId, at: Asked, cx: &mut Context<Self>) {
        let Some(asking) = self.asking.clone() else {
            self.failed = Some((at, words::NO_HUB.to_string()));
            cx.notify();
            return;
        };
        self.failed = None;
        let looking = asking.hub.ask(GithubAppInstallationsConnect { id: app });
        cx.spawn(async move |this, cx| {
            let answer = looking.recv().await;
            let _ = this.update(cx, |this, cx| {
                if let Err(e) = answer {
                    this.failed = Some((at, app_words::not_looked(&e)));
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn ask_to_remove_app(
        &mut self,
        app: GithubAppId,
        name: &str,
        default: bool,
        at: Asked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.failed = None;
        let asked = Question {
            id: "remove-github-app",
            title: app_words::remove_asks(name).into(),
            says: app_words::remove_says(default).into(),
            keep: "Cancel",
            act: "Remove",
            removes: true,
        };
        let (id, this) = (app, cx.weak_entity());
        asking::ask(asked, window, cx, move |_, cx| {
            let _ = this.update(cx, |this, cx| this.remove_app(id, at.clone(), cx));
        });
    }

    /// Its answer is the app as it last was, and the feed says it's been removed.
    fn remove_app(&mut self, id: GithubAppId, at: Asked, cx: &mut Context<Self>) {
        let Some(asking) = self.asking.clone() else {
            self.failed = Some((at, words::NO_HUB.to_string()));
            cx.notify();
            return;
        };
        let removing = asking.hub.ask(GithubAppRemove { id });
        cx.spawn(async move |this, cx| {
            if let Err(e) = removing.recv().await {
                let _ = this.update(cx, |this, cx| {
                    this.failed = Some((at, app_words::couldnt("remove it", &e)));
                    cx.notify();
                });
            }
        })
        .detach();
    }
}
