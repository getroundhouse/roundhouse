use protocol::client::tool_sign_ins::NoToolSignIn;
use url::Url;

use super::answer::{Answered, answered};
use super::{Registration, client_metadata};
use crate::failure::host_of;
use crate::fetch::url_of;
use crate::finding::Takes;
use crate::{ClientId, Failure, RedirectUri, ToolSignIn, Way};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Client {
    Document,
    Supplied(crate::Supplied),
    Registered(Registration),
}

#[derive(Debug)]
pub enum TakenAs {
    Client(Client),
    NoWay(NoToolSignIn),
}

impl ToolSignIn {
    /// Registers a client unless the document is taken or `before` is registered for both `way` and `redirect`, so call
    /// it only once the person has chosen to sign in.
    pub async fn client_for(
        &self,
        way: &Way,
        redirect: &RedirectUri,
        before: Option<&Registration>,
    ) -> Result<TakenAs, Failure> {
        let endpoint = match &way.takes {
            Takes::Manual(reason) => return Ok(TakenAs::NoWay(reason.clone())),
            Takes::Documents => return Ok(TakenAs::Client(Client::Document)),
            Takes::Registered { endpoint } => endpoint,
        };
        match before.filter(|before| before.is_for(&way.issuer, redirect)) {
            Some(before) => Ok(TakenAs::Client(Client::Registered(before.clone()))),
            None => self.register(way, endpoint, redirect).await,
        }
    }

    async fn register(&self, way: &Way, endpoint: &Url, redirect: &RedirectUri) -> Result<TakenAs, Failure> {
        let mut redirect_uris = RedirectUri::listened_at().to_vec();
        if !redirect_uris.contains(redirect) {
            redirect_uris.push(redirect.clone());
        }
        let calls = self.calls_for(&url_of(&way.server)?).await?;
        let answer = calls.post_json(endpoint, &client_metadata(&redirect_uris)).await?;
        let (issuer, host) = (way.issuer.clone(), host_of(way.issuer.as_str()).unwrap_or_default());
        Ok(match answered(answer)? {
            Answered::Registered(client_id) => {
                TakenAs::Client(Client::Registered(Registration { client_id, issuer, redirect_uris }))
            }
            Answered::WithSecret => TakenAs::NoWay(NoToolSignIn::OnlyClientsWithSecrets { host }),
            Answered::Refused(error) => {
                let error = error.map(|error| error.to_string());
                TakenAs::NoWay(NoToolSignIn::NotRegistered { host, error })
            }
        })
    }

    pub(crate) fn id_of<'a>(&'a self, client: &'a Client) -> &'a ClientId {
        match client {
            Client::Document => &self.document,
            Client::Supplied(client) => &client.id,
            Client::Registered(registration) => &registration.client_id,
        }
    }
}

impl Client {
    pub fn registration(&self) -> Option<&Registration> {
        match self {
            Client::Document | Client::Supplied(_) => None,
            Client::Registered(registration) => Some(registration),
        }
    }
}
