use super::*;

#[test]
fn reads_reject_arguments_their_schema_does_not_allow() {
    assert!(read_arguments(json!({"arguments":{"pull_requests":[7],"until":"merged"}}).as_object().unwrap()).is_err());
}
