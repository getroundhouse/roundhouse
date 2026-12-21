use protocol::capability::settings::ModelCatalog;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AgentKind, CliVersion, ModelList, ModelListKey, Rev};

use super::super::discovery::PreflightAnswer;
use super::super::lookup;
use super::super::model_lists::LookupState;
use crate::hub::Hub;
use crate::store::Store;

pub(in super::super) fn preflight_key(cli_version: Option<&str>) -> ModelListKey {
    let cli_version = cli_version.map(CliVersion::new);
    ModelListKey::Preflight { agent: AgentKind::Codex, provider: "local".into(), account: None, cli_version }
}

impl Hub {
    pub(crate) async fn model_list_answered(&self, key: &ModelListKey, catalog: ModelCatalog) {
        let asked = self.model_list_asking(key).await;
        self.model_list_settled(key, asked, Ok(catalog)).await;
    }

    pub(crate) async fn model_list_not_signed_in(&self, key: &ModelListKey) {
        let asked = self.model_list_asking(key).await;
        self.settle_model_list(key, asked, Ok(PreflightAnswer::NotLoggedIn)).await;
    }

    pub(crate) async fn model_list_asking(&self, key: &ModelListKey) -> Rev {
        let _changing = self.model_lists.changing.lock().await;
        let rev = self.blocking(Store::next_rev).await.unwrap();
        self.model_lists.set(key.clone(), LookupState::Asking, rev);
        rev
    }

    pub(crate) async fn model_list_settled(&self, key: &ModelListKey, asked: Rev, catalog: Result<ModelCatalog, &str>) {
        let answer = catalog
            .map(|catalog| PreflightAnswer::Found { catalog, account: None })
            .map_err(|message| ApiError::new(ErrorCode::Unavailable, message));
        self.settle_model_list(key, asked, answer).await;
    }

    pub(crate) fn model_lookup_ending(&self, key: &ModelListKey) -> tokio::sync::oneshot::Sender<()> {
        let (end, ended) = tokio::sync::oneshot::channel::<()>();
        let work = async move { drop(ended.await) };
        let (kind, limits) = lookup::job(key);
        let started = self.model_lists.lookups.start(kind, key.clone(), limits, work, |_| async {});
        assert_eq!(started, Ok(()), "a lookup's job about {key}");
        end
    }

    pub(crate) fn model_list_held(&self, key: &ModelListKey) -> Option<ModelList> {
        self.model_lists.held.lock().get(key).map(|held| held.entry.borrow().legacy())
    }

    pub(super) fn lookup_state(&self, key: &ModelListKey) -> Option<LookupState> {
        self.model_lists.held.lock().get(key).map(|held| held.entry.borrow().state.clone())
    }
}
