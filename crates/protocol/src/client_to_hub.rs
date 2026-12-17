use std::time::Duration;

// Short local calls read memory or wait for the hub’s local writer.
pub const RPC_TIMEOUT: Duration = Duration::from_secs(3);

// Allow two seconds after registration for the remaining pages of an interactive read.
pub(crate) const OPEN: Duration = Duration::from_secs(3);
pub const INITIAL_READ: Duration = Duration::from_secs(5);

// Goes at client protocol 8. Clients on 6 negotiate just Projects. Keep the service and timeouts shared with 7.
#[rrpc::protocol(subscription_open_timeout = OPEN, subscription_read_timeout = INITIAL_READ)]
pub trait ClientToHub: crate::client::projects::Projects {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_negotiated_project_methods_use_the_new_connection() {
        let spec = ClientToHub::spec();
        assert_eq!(spec.direction, "ClientToHub");
        assert_eq!(spec.method("Projects.rename").unwrap().timeout, Some(Duration::from_secs(3)));
        assert_eq!(spec.open_timeout, Duration::from_secs(3));
        assert_eq!(spec.read_timeout, Duration::from_secs(5));
        let methods = spec.methods.iter().map(|m| (m.name, m.kind)).collect::<Vec<_>>();
        assert_eq!(
            methods,
            [
                ("Projects.summaries", rrpc::Kind::State),
                ("Projects.rename", rrpc::Kind::Command(rrpc::Retry::Deduplicated)),
            ]
        );
        assert_eq!(rrpc::RETENTION, crate::rpc::RETRY_WINDOW);
    }
}
