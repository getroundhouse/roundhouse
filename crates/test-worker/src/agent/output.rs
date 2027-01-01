//! In-order delivery of scripted output and barriers for tests waiting on publication.
use agent_interface::{AgentOutput, ExecutionReport};
use tokio::sync::{mpsc, oneshot};

pub(super) enum Saying {
    Output(Box<AgentOutput>),
    /// Sent once the chat has read everything before it.
    Read(oneshot::Sender<()>),
}

pub(super) async fn pass_on(mut saying: mpsc::UnboundedReceiver<Saying>, output: mpsc::Sender<AgentOutput>) {
    let mut repeat = None;
    while let Some(next) = saying.recv().await {
        match next {
            Saying::Read(read) => {
                // The worker reads one at a time. Repeat only a level, never a boundary or a prompt answer.
                if let Some(report) = repeat.clone() {
                    let _over = output.send(AgentOutput::Execution(report)).await;
                    let _over = output.reserve().await;
                }
                let _over = read.send(());
            }
            Saying::Output(next) => {
                if let AgentOutput::Execution(report) = &*next {
                    match report {
                        ExecutionReport::Begin { activity, takes_input, selection } => {
                            repeat = Some(ExecutionReport::During {
                                activity: activity.clone(),
                                takes_input: *takes_input,
                                selection: selection.clone(),
                            });
                        }
                        ExecutionReport::During { .. } | ExecutionReport::Between { .. } => {
                            repeat = Some(report.clone());
                        }
                        ExecutionReport::Handoff { .. } => {}
                    }
                }
                let last = matches!(*next, AgentOutput::Exited { .. });
                if output.send(*next).await.is_err() || last {
                    output.closed().await;
                    return;
                }
            }
        }
    }
}
