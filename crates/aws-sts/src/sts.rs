use std::error::Error;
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
use roxmltree::Document;
use tool_server_http::Tls;

use crate::NotAssumed;

/// AWS took 0.4 s when it was measured, reading the hub's key included. The hub can be far slower to reach.
pub const ANSWERS_WITHIN: Duration = Duration::from_secs(20);
const LARGEST_ANSWER: usize = 64 * 1024;

#[derive(Default)]
pub struct Sts {
    tls: Tls,
    /// Asked in place of AWS.
    #[cfg(feature = "testing")]
    stand_in: Option<Uri>,
}

/// It has no `Debug`, so nothing logs it.
pub struct Session {
    pub access_key_id: String,
    pub secret_access_key: String,
    pub session_token: String,
    pub expiration: String,
}

impl Sts {
    #[cfg(feature = "testing")]
    pub fn at(stand_in: Uri) -> Self {
        Self { stand_in: Some(stand_in), ..Self::default() }
    }

    pub async fn assume(&self, role: &AwsRole, token: &WorkloadToken) -> Result<Session, NotAssumed> {
        // AWS recommends a region's endpoint over the global one.
        let host = format!("sts.{}.amazonaws.com", role.region.as_str());
        let unreachable = |why| NotAssumed::Unreachable { host: host.clone(), why };
        let answered = tokio::time::timeout(ANSWERS_WITHIN, self.ask(&host, form(token, role))).await;
        let answered = answered.map_err(|_| unreachable(format!("no answer within {} s", ANSWERS_WITHIN.as_secs())))?;
        let (status, body) = answered.map_err(|e| unreachable(error_chain(&*e)))?;
        read(status, &body, role)
    }

    async fn ask(&self, host: &str, form: String) -> Result<(StatusCode, Bytes), Box<dyn Error + Send + Sync>> {
        #[cfg(feature = "testing")]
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

fn read(status: StatusCode, body: &[u8], role: &AwsRole) -> Result<Session, NotAssumed> {
    let unreadable = || NotAssumed::Unreadable(status);
    let text = str::from_utf8(body).map_err(|_| unreadable())?;
    let answer = Document::parse(text).map_err(|_| unreadable())?;
    let within = |parent: &str, name: &str| {
        let parent = answer.descendants().find(|node| node.tag_name().name() == parent)?;
        parent.children().find(|node| node.tag_name().name() == name)?.text().map(str::to_owned)
    };
    if !status.is_success() {
        let code = within("Error", "Code").ok_or_else(unreadable)?;
        let message = within("Error", "Message").unwrap_or_default();
        return Err(NotAssumed::Refused { role: role.arn.clone(), code, message });
    }
    let credential = |name| within("Credentials", name).ok_or_else(unreadable);
    Ok(Session {
        access_key_id: credential("AccessKeyId")?,
        secret_access_key: credential("SecretAccessKey")?,
        session_token: credential("SessionToken")?,
        expiration: credential("Expiration")?,
    })
}
