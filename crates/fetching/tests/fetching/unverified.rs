use std::time::Duration;

use fetching::serving::{Reply, serve};
use fetching::{FetchError, Fetcher};

fn fetcher() -> Fetcher {
    Fetcher::for_big_files(Duration::from_secs(10))
}

#[test]
fn a_file_with_nothing_to_check_is_put_in_place_once_whole() {
    let server = serve(vec![("chrome.zip".to_string(), vec![Reply::file("12345")])]).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("chrome.zip");

    let fetched = fetcher().unverified_file(&format!("{}/chrome.zip", server.base), &to, 5);

    assert_eq!(fetched.unwrap(), 5);
    assert_eq!(std::fs::read(&to).unwrap(), b"12345");
    assert!(!dir.path().join("chrome.zip.part").exists());
}

#[test]
fn a_file_with_nothing_to_check_that_is_cut_off_or_too_long_leaves_nothing() {
    let server = serve(vec![
        ("cut".to_string(), vec![Reply::cut_off("12345", 10)]),
        ("long".to_string(), vec![Reply::file("123456")]),
    ])
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("chrome.zip");

    let cut = fetcher().unverified_file(&format!("{}/cut", server.base), &to, 100);
    let long = fetcher().unverified_file(&format!("{}/long", server.base), &to, 5);
    let missing = fetcher().unverified_file(&format!("{}/missing", server.base), &to, 5);

    assert!(matches!(cut, Err(FetchError::Read { .. })), "{cut:?}");
    assert!(matches!(long, Err(FetchError::TooLong { limit_bytes: 5, .. })), "{long:?}");
    assert!(matches!(missing, Err(FetchError::Status { status: 404, .. })), "{missing:?}");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "neither the file nor its .part");
}
