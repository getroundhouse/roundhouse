use tracing_subscriber::EnvFilter;

/// Logged at `info`, and what they're built on at `warn`. A policy test holds the list to the crates that log.
pub(crate) const OURS: &[&str] = &[
    "agents",
    "agents_managed",
    "browser",
    "certificate_function",
    "client_telemetry",
    "client_ui",
    "computer",
    "computer_helper",
    "computer_host",
    "desktop",
    "device_key",
    "dictation",
    "dictation_ui",
    "gateway",
    "github",
    "hub",
    "hub_endpoint",
    "hub_public",
    "hub_telemetry",
    "mobile",
    "model_asr_nemotron",
    "process",
    "providers",
    "roundhouse_microsandbox",
    "sound",
    "telemetry_sdk",
    "worker",
    "worker_app",
    "worker_endpoint",
    "worker_execution",
];

pub(crate) struct Levels {
    filter: EnvFilter,
    unread: Option<String>,
}

impl Levels {
    /// The levels `directives` gives, written as `ROUNDHOUSE_LOG` has them, such as `info,hub=debug`. The usual ones
    /// where `directives` gives none, or can't be read, which the log then says.
    pub(crate) fn new(directives: Option<&str>) -> Self {
        let given = directives.filter(|given| !given.trim().is_empty());
        match given.map(|given| EnvFilter::try_new(given).map_err(|_| given)) {
            Some(Ok(filter)) => Self { filter, unread: None },
            Some(Err(given)) => Self { filter: EnvFilter::new(usual()), unread: Some(given.to_owned()) },
            None => Self { filter: EnvFilter::new(usual()), unread: None },
        }
    }

    pub(crate) fn filter(self) -> EnvFilter {
        self.filter
    }

    pub(crate) fn unread(&self) -> Option<&str> {
        self.unread.as_deref()
    }
}

fn usual() -> String {
    let ours = OURS.iter().map(|target| format!("{target}=info"));
    std::iter::once("warn".to_owned()).chain(ours).collect::<Vec<_>>().join(",")
}
