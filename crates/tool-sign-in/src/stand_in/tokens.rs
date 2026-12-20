use std::collections::HashMap;

use base64::Engine as _;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use protocol::model::ToolScopes;
use ring::digest::{SHA256, digest};
use serde_json::json;

use super::Asked;
use super::replies::{Reply, oauth_error, said, status};
use super::script::{Refreshing, SaysAllowed, Script};

#[derive(Default)]
pub(super) struct Tokens {
    given: usize,
    /// Each registered client, with its redirects.
    clients: HashMap<String, Vec<String>>,
    codes: HashMap<String, Approved>,
    access: HashMap<String, ToolScopes>,
    refresh: HashMap<String, Grant>,
}

fn has_document(client: &str) -> bool {
    client.starts_with("https://")
}

pub(super) struct Approved {
    pub(super) challenge: String,
    pub(super) redirect: String,
    pub(super) grant: Grant,
}

#[derive(Clone)]
pub(super) struct Grant {
    pub(super) client: String,
    pub(super) resource: String,
    pub(super) scopes: ToolScopes,
}

impl Tokens {
    pub(super) fn register(&mut self, redirects: Vec<String>) -> String {
        let client = self.next("client");
        self.clients.insert(client.clone(), redirects);
        client
    }

    pub(super) fn forget_clients(&mut self) {
        self.clients.clear();
    }

    fn knows(&self, client: &str) -> bool {
        has_document(client) || self.clients.contains_key(client)
    }

    pub(super) fn sends_back(&self, client: &str, redirect: &str, script: &Script) -> bool {
        if has_document(client) {
            return script.client_documents;
        }
        self.clients.get(client).is_some_and(|redirects| redirects.iter().any(|one| one == redirect))
    }

    pub(super) fn approve(&mut self, approved: Approved) -> String {
        let code = self.next("code");
        self.codes.insert(code.clone(), approved);
        code
    }

    pub(super) fn allowed(&self, access: &str) -> Option<ToolScopes> {
        self.access.get(access).cloned()
    }

    pub(super) fn end_access(&mut self) {
        self.access.clear();
    }

    pub(super) fn answer(&mut self, asked: &Asked, script: &Script) -> Reply {
        if let Some(answer) = &script.token_answer {
            return said(200, answer);
        }
        match asked.form("grant_type").as_deref() {
            Some("authorization_code") => self.for_code(asked, script),
            Some("refresh_token") => self.for_refresh(asked, script),
            _ => oauth_error("unsupported_grant_type"),
        }
    }

    fn for_code(&mut self, asked: &Asked, script: &Script) -> Reply {
        let said = |name: &str| asked.form(name).unwrap_or_default();
        if !self.knows(&asked.client_id().unwrap_or_default()) {
            return oauth_error("invalid_client");
        }
        let Some(approved) = self.codes.remove(&said("code")) else { return oauth_error("invalid_grant") };
        let hash = BASE64_URL_SAFE_NO_PAD.encode(digest(&SHA256, said("code_verifier").as_bytes()));
        let same = hash == approved.challenge && said("redirect_uri") == approved.redirect;
        if !same || asked.client_id().unwrap_or_default() != approved.grant.client {
            return oauth_error("invalid_grant");
        }
        if said("resource") != approved.grant.resource {
            return oauth_error("invalid_target");
        }
        let refresh = self.new_refresh(approved.grant.clone());
        self.give(approved.grant.scopes, Some(refresh), script)
    }

    fn for_refresh(&mut self, asked: &Asked, script: &Script) -> Reply {
        match script.refreshing {
            Refreshing::Works => {}
            Refreshing::Refused(error) => return oauth_error(error),
            Refreshing::Answers(answered) => return status(answered),
        }
        let said = |name: &str| asked.form(name).unwrap_or_default();
        let used = said("refresh_token");
        let Some(grant) = self.refresh.get(&used).cloned() else { return oauth_error("invalid_grant") };
        if asked.client_id().unwrap_or_default() != grant.client || !self.knows(&grant.client) {
            return oauth_error("invalid_client");
        }
        if said("resource") != grant.resource {
            return oauth_error("invalid_target");
        }
        let refresh = script.rotates.then(|| {
            self.refresh.remove(&used);
            self.new_refresh(grant.clone())
        });
        self.give(grant.scopes, refresh, script)
    }

    fn new_refresh(&mut self, grant: Grant) -> String {
        let refresh = self.next("refresh");
        self.refresh.insert(refresh.clone(), grant);
        refresh
    }

    fn give(&mut self, scopes: ToolScopes, refresh: Option<String>, script: &Script) -> Reply {
        let access = self.next("access");
        let allowed = script.allows.map_or(scopes, |allows| ToolScopes::of(allows.split(' ')));
        let mut given = json!({"access_token": &access, "token_type": "Bearer"});
        if let Some(refresh) = refresh {
            given["refresh_token"] = refresh.into();
        }
        if let Some(lasts) = script.lasts {
            given["expires_in"] = lasts.into();
        }
        match &script.says_allowed {
            SaysAllowed::Nothing => {}
            SaysAllowed::WhatItAllows => given["scope"] = allowed.to_string().into(),
            SaysAllowed::Else(said) => given["scope"] = said.clone(),
        }
        self.access.insert(access, allowed);
        said(200, &given)
    }

    fn next(&mut self, kind: &str) -> String {
        self.given += 1;
        format!("made-up-{kind}-{}", self.given)
    }
}
