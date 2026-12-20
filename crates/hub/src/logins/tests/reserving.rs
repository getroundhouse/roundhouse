use protocol::model::Reserve;

use super::super::*;
use super::{connect, logins_in, reserve};

#[test]
fn a_reserve_is_on_the_record_through_a_disconnect_and_the_same_again_or_none_again_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (logins, store) = logins_in(dir.path());
    let id = logins.connect(&connect("Work", "a-made-up-token", None)).unwrap().account.id;
    let quarter = Reserve::new(25);

    let set = reserve(&store, &id, quarter).unwrap();
    let again = reserve(&store, &id, quarter).unwrap();
    logins.disconnect(&id).unwrap();
    let kept = store.account(&id).unwrap().unwrap().reserve;
    let cleared = reserve(&store, &id, None).unwrap();
    let cleared_again = reserve(&store, &id, None).unwrap();

    assert_eq!(set.reserve, quarter);
    assert_eq!(again, set);
    assert_eq!(kept, quarter, "a disconnect keeps the record, and what it reserves");
    assert!(cleared.rev > set.rev);
    assert_eq!(cleared.reserve, None);
    assert_eq!(cleared_again, cleared);
}

#[test]
fn reserving_is_refused_for_no_account_and_an_adapters_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (_, store) = logins_in(dir.path());
    let adapters = AccountId::from("claude-0123456789abcdef");
    store.account_made(&adapters).unwrap();
    let before = store.list_records().unwrap().accounts;

    let nobody = reserve(&store, &"claude-login-nobody".into(), Reserve::new(10));
    let adapter = reserve(&store, &adapters, Reserve::new(10));

    assert_eq!(nobody.unwrap_err().code, ErrorCode::NotFound);
    assert_eq!(adapter.unwrap_err().code, ErrorCode::InvalidRequest);
    assert_eq!(store.list_records().unwrap().accounts, before);
}
