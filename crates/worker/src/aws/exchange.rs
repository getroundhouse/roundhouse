use std::error::Error;
use std::sync::Arc;
use std::time::Duration;

use http_body_util::{BodyExt as _, Full, Limited};
use hyper::body::Bytes;
use hyper::header::CONTENT_TYPE;
use hyper::{Request, StatusCode, Uri};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::Connect;
use hyper_util::rt::TokioExecutor;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use protocol::client::error_chain;
use protocol::model::{AwsRole, WorkloadToken};
use protocol::worker::aws::{SIGN_WITHIN, SignedForAws};
use roxmltree::Document;
use serde_json::json;
use tool_server_http::Tls;

use super::command;
use super::credentials::Credentials;
use crate::tools::HubCalls;

/// AWS took 0.4 s when it was measured, reading the hub's key included. The hub can be far slower to reach.
const AWS_WITHIN: Duration = Duration::from_secs(20);
const _: () = assert!(SIGN_WITHIN.as_secs() + AWS_WITHIN.as_secs() < command::WITHIN.as_secs());
const LARGEST_ANSWER: usize = 64 * 1024;

/// Gets credentials for the project's role: a token from the hub, and then what AWS gives for it.
pub(super) struct Exchange {
    hub: Arc<HubCalls>,
    tls: Tls,
    /// Asked in place of AWS.
    #[cfg(test)]
    stand_in: Option<Uri>,
}

/// Each is told to whoever ran the tool, so none has a token in it.
#[derive(thiserror::Error, Debug)]
pub(super) enum NoCredentials {
    /// In the hub's words, as when the project has no role.
    #[error("{0}")]
    Refused(String),
    #[error("Roundhouse’s hub isn’t answering, so it can’t sign in to AWS. Try again.")]
    NoHub,
    #[error("Couldn’t reach AWS at {host}: {why}")]
    Unreachable { host: String, why: String },
    #[error("AWS refused {role} ({code}): {message}{hint}", hint = hint(code))]
    Aws { role: String, code: String, message: String },
    #[error("AWS answered with {0}, and no credentials.")]
    Unreadable(StatusCode),
}

/// AWS says only that it's not authorized, whichever of these is wrong.
fn hint(code: &str) -> &'static str {
    if code == "AccessDenied" {
        ". The role has to exist, and its trust policy has to name this project and allow both \
         sts:AssumeRoleWithWebIdentity and sts:TagSession."
    } else {
        ""
    }
}

impl Exchange {
    pub(super) fn new(hub: Arc<HubCalls>) -> Self {
        Self {
            hub,
            tls: Tls::default(),
            #[cfg(test)]
            stand_in: None,
        }
    }

    #[cfg(test)]
    pub(super) fn with(hub: Arc<HubCalls>, stand_in: Uri) -> Self {
        Self { stand_in: Some(stand_in), ..Self::new(hub) }
    }

    /// With the role they're for, which only the hub knows for certain.
    pub(super) async fn credentials(&self) -> Result<(AwsRole, Credentials), NoCredentials> {
        let signed = self.hub.sign_for_aws().await.map_err(|_| NoCredentials::NoHub)?;
        let SignedForAws { token, role } = signed.map_err(|refused| NoCredentials::Refused(refused.message))?;
        // AWS recommends a region's endpoint over the global one.
        let host = format!("sts.{}.amazonaws.com", role.region.as_str());
        let unreachable = |why| NoCredentials::Unreachable { host: host.clone(), why };
        let answered = tokio::time::timeout(AWS_WITHIN, self.ask(&host, form(&token, &role))).await;
        let answered = answered.map_err(|_| unreachable(format!("no answer within {} s", AWS_WITHIN.as_secs())))?;
        let (status, body) = answered.map_err(|e| unreachable(error_chain(&*e)))?;
        let credentials = read(status, &body, &role)?;
        Ok((role, credentials))
    }

    async fn ask(&self, host: &str, form: String) -> Result<(StatusCode, Bytes), Box<dyn Error + Send + Sync>> {
        #[cfg(test)]
        if let Some(to) = &self.stand_in {
            return post(tool_server_http::http_connector(), to.clone(), form).await;
        }
        let to = Uri::builder().scheme("https").authority(host).path_and_query("/").build()?;
        post(self.tls.connector().await?, to, form).await
    }
}

async fn post<C>(over: C, to: Uri, form: String) -> Result<(StatusCode, Bytes), Box<dyn Error + Send + Sync>>
where
    C: Connect + Clone + Send + Sync + 'static,
{
    let client = Client::builder(TokioExecutor::new()).build::<_, Full<Bytes>>(over);
    let request = Request::post(to)
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Full::new(Bytes::from(form)))?;
    let answer = client.request(request).await?;
    let status = answer.status();
    let body = Limited::new(answer.into_body(), LARGEST_ANSWER).collect().await?.to_bytes();
    Ok((status, body))
}

/// The token names the session and says how long it lasts, so this doesn't.
fn form(token: &WorkloadToken, role: &AwsRole) -> String {
    let encoded = |text| utf8_percent_encode(text, NON_ALPHANUMERIC);
    format!(
        "Action=AssumeRoleWithWebIdentity&Version=2011-06-15&RoleArn={}&WebIdentityToken={}",
        encoded(&role.arn),
        encoded(token.as_str())
    )
}

fn read(status: StatusCode, body: &[u8], role: &AwsRole) -> Result<Credentials, NoCredentials> {
    let unreadable = || NoCredentials::Unreadable(status);
    let text = str::from_utf8(body).map_err(|_| unreadable())?;
    let answer = Document::parse(text).map_err(|_| unreadable())?;
    let within = |parent: &str, name: &str| {
        let parent = answer.descendants().find(|node| node.tag_name().name() == parent)?;
        parent.children().find(|node| node.tag_name().name() == name)?.text().map(str::to_owned)
    };
    if !status.is_success() {
        let code = within("Error", "Code").ok_or_else(unreadable)?;
        let message = within("Error", "Message").unwrap_or_default();
        return Err(NoCredentials::Aws { role: role.arn.clone(), code, message });
    }
    let credential = |name| within("Credentials", name).ok_or_else(unreadable);
    // The form of a credential command's answer, whose version is 1.
    let printed = json!({
        "Version": 1,
        "AccessKeyId": credential("AccessKeyId")?,
        "SecretAccessKey": credential("SecretAccessKey")?,
        "SessionToken": credential("SessionToken")?,
        "Expiration": credential("Expiration")?,
    });
    Ok(Credentials::new(printed.to_string()))
}
