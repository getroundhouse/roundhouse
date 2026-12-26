use protocol::attachment::AttachmentFile;
use protocol::capability::Control;
use protocol::capability::prompts::Extras;
use protocol::model::Seq;
use protocol::prompt::Prompt;

use crate::{AgentError, AgentProcess};

/// A shell script that records its PID and blocks until signalled. On macOS, cancelling during an
/// `exec` can leave the group visible to `kill` after reaping, so the shell waits on a pipe itself.
#[cfg(unix)]
pub fn wait_for_cancellation(pid_file: &std::path::Path) -> String {
    let pid = crate::conformance::quoted(pid_file);
    format!(
        r#"mkfifo {pid}.pipe || exit 1
printf '%s\n' "$$" > {pid}
read -r line < {pid}.pipe"#
    )
}

/// An agent whose process can exit while the worker still holds its handle and has yet to forward the exit.
#[derive(Default)]
pub struct Process {
    gone: std::sync::atomic::AtomicBool,
    cli: Option<crate::CliProcess>,
}

impl Process {
    pub fn with_cli(cli: crate::CliProcess) -> Self {
        Self { cli: Some(cli), ..Self::default() }
    }
}

#[async_trait::async_trait]
impl AgentProcess for Process {
    fn capabilities(&self) -> protocol::capability::Capabilities {
        crate::claude::description().capabilities
    }

    async fn control(&self, _: &Control) -> Result<(), AgentError> {
        Err(AgentError::UnknownRequest("the stand-in takes no controls".into()))
    }

    fn cli(&self) -> Option<crate::CliProcess> {
        self.cli.clone()
    }

    fn is_gone(&self) -> bool {
        self.gone.load(std::sync::atomic::Ordering::SeqCst)
    }

    async fn stop(&self) {
        self.gone.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Each is sent as the control the hub sends for it, so a test goes through the run's claims too.
#[async_trait::async_trait]
pub trait Asking {
    async fn prompt(&self, seq: Seq, prompt: &Prompt<AttachmentFile>) -> Result<(), AgentError>;
    async fn cancel(&self) -> Result<(), AgentError>;
    async fn compact(&self, asked: Seq, keeping: Option<&str>) -> Result<(), AgentError>;
}

#[async_trait::async_trait]
impl<T: AgentProcess + ?Sized> Asking for T {
    async fn prompt(&self, seq: Seq, prompt: &Prompt<AttachmentFile>) -> Result<(), AgentError> {
        self.control(&Control::Prompt { seq, prompt: prompt.clone(), extras: Extras::default() }).await
    }

    async fn cancel(&self) -> Result<(), AgentError> {
        self.control(&Control::Cancel).await
    }

    async fn compact(&self, asked: Seq, keeping: Option<&str>) -> Result<(), AgentError> {
        self.control(&Control::Compact { asked, keeping: keeping.map(str::to_string) }).await
    }
}

#[cfg(test)]
pub(crate) fn attachment_file(
    dir: &tempfile::TempDir,
    name: &str,
    media_type: protocol::attachment::MediaType,
    bytes: &[u8],
) -> AttachmentFile {
    use protocol::attachment::Attachment;
    use protocol::model::AttachmentId;

    let path = dir.path().join(name);
    std::fs::write(&path, bytes).unwrap();
    let size_bytes = u64::try_from(bytes.len()).unwrap();
    let attachment = Attachment { id: AttachmentId::from(name), name: name.to_string(), media_type, size_bytes };
    AttachmentFile { attachment, path: path.to_string_lossy().into_owned() }
}
