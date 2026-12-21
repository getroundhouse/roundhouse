use std::ops::RangeInclusive;

use super::address::Address;

fn target(url: &str, root: &str, folder: Option<&str>) -> Option<(String, Option<RangeInclusive<u32>>)> {
    let Address::File(file) = Address::read(url) else { return None };
    let lines = file.lines.as_ref().map(|lines| lines.start().get()..=lines.end().get());
    Some((file.in_worktree(Some(root), folder)?, lines))
}

#[test]
fn paths_are_relative_to_the_markdown_file_or_to_the_chat_s_worktree() {
    let target = |url, folder| target(url, "/workspaces/ledger", folder);
    let from = Some("docs/guide");
    assert_eq!(target("../the%20guide.md#reading", from), Some(("docs/the guide.md".into(), None)));
    assert_eq!(target("/guide.md", from), Some(("guide.md".into(), None)));
    assert_eq!(target("src/main.rs:42", None), Some(("src/main.rs".into(), Some(42..=42))));
    assert_eq!(target("file:///workspaces/ledger/a%23b%3A2", None), Some(("a#b:2".into(), None)));
    assert_eq!(target("/workspaces/ledger/work/../file", None), Some(("file".into(), None)));
    assert_eq!(target("./file:7?raw#signal", from), Some(("docs/guide/file".into(), Some(7..=7))));
    for address in ["/workspaces/ledger-copy/file", "/elsewhere", "/workspaces/ledger/%2e%2e/file"] {
        assert_eq!(target(address, None), None, "{address}");
    }
    assert_eq!(target("../../../file", from), None);
    assert_eq!(target("/../file", from), None);
    assert_eq!(target("file:///elsewhere/file", from), None);
    assert_eq!(target(":42", from), None);
    for url in
        ["notes.md:12", "notes.md:12:8", "notes.md:12-12", "notes.md:12-3", "notes.md:12-0", "notes.md:12-4294967296"]
    {
        assert_eq!(target(url, None), Some(("notes.md".into(), Some(12..=12))));
    }
    assert_eq!(target("notes.md:12-18", None), Some(("notes.md".into(), Some(12..=18))));
    assert_eq!(target("src/notes.md:12-18?raw#top", from), Some(("docs/guide/src/notes.md".into(), Some(12..=18))));
    assert_eq!(target("src/a%3A12-18", None), Some(("src/a:12-18".into(), None)));
    assert_eq!(target("./Makefile:2", None), Some(("Makefile".into(), Some(2..=2))));
    assert_eq!(target("src/notes.md:12:8", None), Some(("src/notes.md".into(), Some(12..=12))));
    assert_eq!(target("notes.md:0", None), Some(("notes.md:0".into(), None)));
    for top in ["./", "/workspaces/ledger", "/workspaces/ledger/"] {
        assert_eq!(target(top, None), Some((String::new(), None)), "{top}");
    }
    assert_eq!(target("../..", from), Some((String::new(), None)));
}

#[test]
fn a_windows_worker_s_paths_are_read_on_any_desktop() {
    for url in [r"C:\workspaces\ledger\src\a.rs:12", "file:///C:/WORKSPACES/ledger/src/a.rs:12"] {
        assert_eq!(target(url, r"c:\workspaces\ledger", None), Some(("src/a.rs".into(), Some(12..=12))));
    }
    assert_eq!(
        target(r"C:\workspaces\ledger\src\a.rs:12-18", r"C:\workspaces\ledger", None),
        Some(("src/a.rs".into(), Some(12..=18)))
    );
    assert_eq!(target(r"D:\elsewhere\a.rs", r"C:\workspaces\ledger", None), None);
}

#[test]
fn a_web_address_keeps_its_query_and_fragment_and_a_bare_fragment_opens_no_file() {
    let web = "https://example.org:8080/docs/main.rs?edition=1#reading";
    assert!(matches!(Address::read(web), Address::External(url) if url == web));
    assert!(
        matches!(Address::read("//example.org/guide"), Address::External(url) if url == "https://example.org/guide")
    );
    for url in ["tel:5551234", "sms:12345", "custom:42", "example.app://host:42"] {
        assert!(matches!(Address::read(url), Address::External(target) if target == url), "{url}");
    }
    assert!(matches!(Address::read("#reading"), Address::Fragment));
    assert_eq!(target("file://LOCALHOST/doc", "/", None), Some(("doc".into(), None)));
    assert_eq!(target("/doc", "", None), None);
    assert_eq!(target("file://another-machine/guide", "/", None), None);
}

#[test]
fn only_a_local_absolute_file_can_open_outside_in_chat() {
    let outside = |url, root| {
        let Address::File(file) = Address::read(url) else { return None };
        file.outside_file(Some(root))
    };
    let unix = "/work/repo";
    assert_eq!(outside("file:///tmp/my%20notes.md:12", unix).as_deref(), Some("/tmp/my notes.md"));
    for url in ["../file", "/work/repo/../file", "/tmp/", "//host/share", "file://elsewhere/name", "file:////host/path"]
    {
        assert_eq!(outside(url, unix), None, "{url}");
    }
    let windows = r"C:\repo";
    for address in [r"D:\shared\a.rs:12", "file:///D:/shared/a.rs"] {
        assert_eq!(outside(address, windows).as_deref(), Some("D:/shared/a.rs"));
    }
    for url in [r"\\server\share\file", r"D:\dir\..\name", r"D:\folder\", "/x"] {
        assert_eq!(outside(url, windows), None);
    }
}
