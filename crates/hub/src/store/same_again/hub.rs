use protocol::client::switches::Switch;
use protocol::model::{
    NewWorkspaceDraftToKeep, Reserve, Rev, SentCredential, ToolServer, ToolServerAuth, ToolServerName, ToolServerUrl,
    ToolSignInStatus,
};

use super::super::{AddingToolServer, EditingToolServer, KnownBy, Store};
use super::rule::Said;
use crate::login_files::LoginFile;

pub(super) fn preferences(store: &Store) -> Rev {
    store.model_preferences().unwrap().rev
}

pub(super) fn starting_level(store: &Store) -> Said {
    let mut prefs = store.model_preferences().unwrap();
    prefs.start_level_id = protocol::model_scale::ScaleLevelId(2);
    Said::record(&store.save_model_preferences(prefs, None, || Ok(())).unwrap().unwrap())
}

pub(super) fn settings(store: &Store) -> Rev {
    store.hub_settings().unwrap().rev
}

pub(super) fn awake(store: &Store) -> Said {
    Said::record(&store.seed_switch(Switch::KeepAwake, false).unwrap())
}

pub(super) fn allow(store: &Store) -> Said {
    Said::record(&store.seed_switch(Switch::AllowAskedInFullAccess, true).unwrap())
}

pub(super) fn browser(store: &Store) -> Said {
    Said::record(&store.seed_switch(Switch::Browser, true).unwrap())
}

pub(super) fn computer(store: &Store) -> Said {
    Said::record(&store.seed_switch(Switch::Computer, true).unwrap())
}

pub(super) fn codex_apps(store: &Store) -> Said {
    Said::record(&store.seed_switch(Switch::CodexApps, true).unwrap())
}

pub(super) fn public_address(store: &Store) -> Said {
    Said::record(&store.seed_switch(Switch::PublicAddress, true).unwrap())
}

pub(super) fn title_updates(store: &Store) -> Said {
    Said::record(&store.seed_switch(Switch::KeepTitlesUpToDate, true).unwrap())
}

pub(super) fn local_project_aws(store: &Store) -> Said {
    Said::record(&store.seed_switch(Switch::LocalProjectAws, true).unwrap())
}

pub(super) fn credit_models(store: &Store) -> Said {
    Said::record(&store.seed_switch(Switch::UsageCreditModels, true).unwrap())
}

pub(super) fn auto_update(store: &Store) -> Said {
    Said::record(&store.seed_switch(Switch::AutomaticUpdates, false).unwrap())
}

pub(super) fn sent(store: &Store) -> Said {
    let sent = SentCredential::NoAccount { reason: "Connect one".into() };
    Said::Changed(store.record_github_sent(&sent).unwrap().is_some())
}

pub(super) fn no_default(store: &Store) -> Said {
    Said::record(&store.set_github_default(None).unwrap())
}

pub(super) fn ada(store: &Store) {
    store
        .connect_login(&crate::store::Connecting {
            account: &"ada".into(),
            agent: protocol::model::AgentKind::Claude,
            name: "Ada",
            file: &LoginFile::new(),
            connected_at_ms: 100,
            ends_at_ms: None,
            registration: None,
        })
        .unwrap();
}

pub(super) fn account(store: &Store) -> Rev {
    store.account(&"ada".into()).unwrap().unwrap().rev
}

pub(super) fn reserve(store: &Store) -> Said {
    let until = std::time::Instant::now() + protocol::client_to_hub::RPC_TIMEOUT;
    Said::record(&store.set_reserve(until, || Ok(()), &"ada".into(), Reserve::new(20)).unwrap().unwrap())
}

pub(super) fn new_draft_rev(store: &Store) -> Rev {
    store.new_workspace_draft().unwrap().rev
}

pub(super) fn new_draft(store: &Store) -> Said {
    let typed = NewWorkspaceDraftToKeep {
        project_id: Some("r".into()),
        text: "fix the login".into(),
        ..NewWorkspaceDraftToKeep::default()
    };
    Said::Changed(store.set_new_workspace_draft(&typed).unwrap().1)
}

pub(super) fn tool_server(store: &Store) {
    let ToolServer { id, name, url, auth, .. } = protocol::fixtures::tool_server("t");
    let adding = AddingToolServer { id: &id, name: &name, url: &url, auth: &auth, secret: None, project: None };
    store.add_tool_server(&adding).unwrap();
}

pub(super) fn edit_name(store: &Store) -> Said {
    let name = ToolServerName::stored("Sentry".into());
    let editing = EditingToolServer { name: Some(&name), ..EditingToolServer::default() };
    Said::Changed(store.edit_tool_server(&"t".into(), &editing).unwrap().is_some())
}

pub(super) fn edit(store: &Store) -> Said {
    let (name, url) = (ToolServerName::stored("Sentry".into()), ToolServerUrl::stored("https://example.com".into()));
    let (auth, file) = (ToolServerAuth::Neither, LoginFile::parse("0b9c7d1e-5a52-4a0e-9d7c-0f6e2f6b8f11").unwrap());
    let known_by = Some(KnownBy { auth: &auth, secret: Some(&file) });
    let editing = EditingToolServer { name: Some(&name), url: Some(&url), known_by };
    Said::Changed(store.edit_tool_server(&"t".into(), &editing).unwrap().is_some())
}

pub(super) fn needs_sign_in(store: &Store) -> Said {
    let auth = ToolServerAuth::SignIn { status: ToolSignInStatus::NeedsSignIn };
    Said::Changed(store.set_tool_server_auth(&"t".into(), &auth).unwrap().is_some())
}

pub(super) fn tool_server_rev(store: &Store) -> Rev {
    store.tool_server(&"t".into()).unwrap().unwrap().0.rev
}

pub(super) fn client(store: &Store) {
    let registration =
        protocol::client::mcp_oauth::Registration { issuer: "https://example.com".into(), client_id: "client".into() };
    let project = "r".into();
    let binding =
        crate::store::Binding::New { project: &project, registration: &registration, name: "Office", file: None };
    let server = protocol::fixtures::tool_server("docs");
    let adding = AddingToolServer {
        id: &server.id,
        name: &server.name,
        url: &server.url,
        auth: &server.auth,
        secret: None,
        project: Some(&project),
    };
    store.add_with_client(&adding, Some(&binding)).unwrap();
}

pub(super) fn rename_client(store: &Store) -> Said {
    let id = store.oauth_clients(&"r".into()).unwrap()[0].id;
    store.edit_oauth_client(id, "Archive", None).unwrap();
    Said::record(&client_rev(store))
}

pub(super) fn client_rev(store: &Store) -> Rev {
    store.oauth_clients(&"r".into()).unwrap()[0].saved.revision
}
