use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use http_body_util::Full;
use hyper::body::Bytes;
use hyper::{Response, StatusCode, Uri};
use parking_lot::Mutex;
use process::Program;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AwsRole, WorkloadToken};
use protocol::worker::aws::SignedForAws;
use tool_server_http::StandIn;

use super::super::environment::{AwsCredentialHelper, AwsEnvironment};
use super::super::exchange::Exchange;
use super::super::print_aws_credentials;
use crate::tools::stand_in_hub::{Answered, Asked, Hub};

pub(crate) fn role(name: &str) -> AwsRole {
    AwsRole {
        arn: format!("arn:aws:iam::123456789012:role/{name}"),
        region: "us-west-2".to_owned().try_into().unwrap(),
    }
}

/// A worker's AWS access, with this standing in for its hub and for AWS.
pub(super) struct Stage {
    pub(super) dir: tempfile::TempDir,
    pub(super) aws: AwsEnvironment,
    pub(super) hub: Hub,
    pub(super) sts: StandIn,
    says: Arc<Mutex<(StatusCode, String)>>,
}

impl Stage {
    pub(super) async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (calls, hub) = Hub::connected();
        let says = Arc::new(Mutex::new((StatusCode::OK, String::new())));
        let answer = says.clone();
        let sts = StandIn::answering(move |_| {
            let (status, body) = answer.lock().clone();
            Response::builder().status(status).body(Full::new(Bytes::from(body))).unwrap()
        });
        let sts = sts.await;
        let at: Uri = format!("http://127.0.0.1:{}/", sts.port).parse().unwrap();
        let helper = AwsCredentialHelper(Program::new("/opt/roundhoused", ["aws-credential", "--"]));
        let aws = AwsEnvironment::exchanging(dir.path(), &helper, Exchange::with(Arc::new(calls), at));
        Self { dir, aws, hub, sts, says }
    }

    /// Whose project has the role `name`.
    pub(super) async fn with(name: &str) -> Self {
        let stage = Self::new().await;
        stage.aws.set(Some(role(name))).await.unwrap();
        stage
    }

    pub(super) fn files(&self) -> PathBuf {
        self.dir.path().join("aws")
    }

    pub(super) async fn hub_signs(&mut self, token: &str, role: AwsRole) {
        let signed = SignedForAws { token: WorkloadToken::new(token), role };
        self.hub_answers(Answered::SignedForAws(signed)).await;
    }

    pub(super) async fn hub_refuses(&mut self, why: &str) {
        self.hub_answers(Answered::Refused(ApiError::new(ErrorCode::Unavailable, why))).await;
    }

    async fn hub_answers(&mut self, answer: Answered) {
        let call = self.hub.next().await;
        assert_eq!(call.asked, Asked::SignForAws);
        call.answer(answer);
    }

    pub(super) fn aws_says(&self, status: StatusCode, body: &str) {
        *self.says.lock() = (status, body.to_owned());
    }

    /// The hub signs a token, and AWS gives credentials whose key is `key`.
    pub(super) async fn signs_in(&mut self, role: AwsRole, key: &str) {
        self.aws_says(StatusCode::OK, &credentials(key));
        self.hub_signs("made.up", role).await;
    }

    /// What a tool that runs the command hears.
    pub(super) fn runs(&self) -> impl Future<Output = Ran> + use<> {
        run(&self.files())
    }
}

/// The parts of AWS's sample answer that say who it's for and what they're given, in its order.
fn credentials(key: &str) -> String {
    format!(
        r#"<AssumeRoleWithWebIdentityResponse xmlns="https://sts.amazonaws.com/doc/2011-06-15/">
  <AssumeRoleWithWebIdentityResult>
    <SubjectFromWebIdentityToken>project:p</SubjectFromWebIdentityToken>
    <Credentials>
      <SessionToken>made+up/session==</SessionToken>
      <SecretAccessKey>made+up/secret</SecretAccessKey>
      <Expiration>2026-12-28T23:00:23Z</Expiration>
      <AccessKeyId>{key}</AccessKeyId>
    </Credentials>
  </AssumeRoleWithWebIdentityResult>
</AssumeRoleWithWebIdentityResponse>"#
    )
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Ran {
    pub(crate) worked: bool,
    pub(crate) printed: String,
    pub(crate) said: String,
}

impl Ran {
    pub(crate) fn failed(said: &str) -> Self {
        Self { worked: false, printed: String::new(), said: said.to_owned() }
    }

    pub(super) fn key(&self) -> String {
        key(&self.printed)
    }
}

/// The access key's ID, in what the command prints.
pub(super) fn key(printed: &str) -> String {
    let printed: serde_json::Value = serde_json::from_str(printed).unwrap_or_else(|_| panic!("{printed}"));
    printed["AccessKeyId"].as_str().unwrap().to_owned()
}

/// Runs the command for the worker whose files are in `files`, from now on.
pub(crate) fn run(files: &Path) -> impl Future<Output = Ran> + use<> {
    let files = files.to_path_buf();
    let ran = tokio::task::spawn_blocking(move || {
        let (mut out, mut said) = (Vec::new(), Vec::new());
        let code = print_aws_credentials(&files, &mut out, &mut said).unwrap();
        let text = |bytes| String::from_utf8(bytes).unwrap();
        Ran { worked: code == ExitCode::SUCCESS, printed: text(out), said: text(said) }
    });
    async { ran.await.unwrap() }
}
