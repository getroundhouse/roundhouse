use std::pin::Pin;

pub struct Config {
    pub build: protocol::Build,
    pub worker_protocol: WorkerProtocol,
    pub worker_timers: worker::Timers,
    /// The program each chat's helper runs. `None` runs this one, in [`computer::HELPER_MODE`].
    pub computer_helper: Option<process::Program>,
    /// Besides being told to stop.
    pub stops_with: StopsWith,
    /// Besides the hub's variables, so nothing in a workspace gets them.
    pub also_forgotten: &'static [&'static str],
}

#[derive(Clone, Copy)]
pub enum WorkerProtocol {
    Current,
    Seven,
}

type StopsWith = Pin<Box<dyn Future<Output = ()> + Send>>;

impl Config {
    pub fn new(build: protocol::Build) -> Self {
        Self {
            build,
            worker_protocol: WorkerProtocol::Current,
            worker_timers: worker::Timers::DEFAULT,
            computer_helper: None,
            stops_with: Box::pin(std::future::pending()),
            also_forgotten: &[],
        }
    }
}
