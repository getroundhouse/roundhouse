use super::*;

fn ticket() -> Ticket {
    Ticket {
        hub: HubAddress {
            key: "ae58ff8833241ac82d6ff7611046ed67b5072d142c588d0063e942d9a75502b6".into(),
            relay: Some("https://relay.example/".into()),
            direct: vec!["192.168.1.20:7868".parse().unwrap()],
        },
        secret: TicketSecret::from("c2VjcmV0".to_string()),
    }
}

#[test]
fn a_ticket_is_one_word_that_reads_back_as_itself() {
    let ticket = ticket();
    let given = WorkerTicket::from(&ticket);

    assert!(given.as_str().chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'), "{}", given.as_str());
    assert_eq!(given.read(), Ok(ticket));
}

#[test]
fn what_isnt_a_ticket_says_so() {
    assert_eq!(WorkerTicket::from("not a ticket!".to_string()).read(), Err(TicketError::NotBase64));
    let json_of_another = WorkerTicket::from(base64_of(r#"{"hub":"elsewhere"}"#));
    assert!(matches!(json_of_another.read(), Err(TicketError::NotATicket(_))), "{:?}", json_of_another.read());
}

#[test]
fn a_ticket_and_its_secret_are_never_in_what_debug_writes() {
    let ticket = ticket();

    assert!(!format!("{ticket:?}").contains(ticket.secret.as_str()));
    assert_eq!(format!("{:?}", WorkerTicket::from(&ticket)), "WorkerTicket(..)");
}

fn base64_of(text: &str) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(text)
}

#[test]
fn client_protocols_keep_their_names_across_releases() {
    assert_eq!(crate::client::CLIENT_PROTOCOL_VERSION, 6);
    assert!(crate::client::HUB_SPEAKS.speaks(6));
    assert_eq!(ClientProtocol::V6.alpn(), b"roundhouse/client/6");
    assert_eq!(ClientProtocol::selected(b"roundhouse/admin/1"), None);
    assert_eq!(ClientProtocol::Legacy.alpn(), b"roundhouse/client");
    assert_eq!(ClientProtocol::selected(PAIR_ALPN), None);
    assert_eq!(ClientProtocol::selected(WorkerProtocol::V7.alpn()), None);
}

#[test]
fn client_seven_needs_a_listed_key_and_cannot_be_selected_by_json() {
    assert_eq!(ClientProtocol::V7.alpn(), b"roundhouse/client/7/rrpc/2");
    assert_eq!(ClientProtocol::selected(b"roundhouse/client/7"), None);
    assert_eq!(ClientProtocol::selected(b"roundhouse/client/7/rrpc/1"), None);
    assert_eq!(HubProtocol::selected(ClientProtocol::V7.alpn()), Some(HubProtocol::Listed(ClientProtocol::V7)));
    assert_eq!(ClientProtocol::SUPPORTED, [ClientProtocol::V7, ClientProtocol::V6, ClientProtocol::Legacy]);
    assert!(!crate::client::HUB_SPEAKS.speaks(7));
}

#[test]
fn only_the_worker_and_pairing_protocols_can_start_without_a_listed_key() {
    assert_eq!(crate::worker::RETIRES, Some(7));
    assert_eq!(WorkerProtocol::V7.alpn(), b"roundhouse/worker/7/rrpc/2");
    assert_eq!(HubProtocol::selected(b"roundhouse/worker"), None);
    assert_eq!(HubProtocol::selected(b"roundhouse/worker/7/rrpc/1"), None);
    assert_eq!(HubProtocol::selected(WorkerProtocol::V7.alpn()), Some(HubProtocol::Worker(WorkerProtocol::V7)));
    assert_eq!(HubProtocol::selected(WorkerProtocol::V8.alpn()), Some(HubProtocol::Worker(WorkerProtocol::V8)));
    assert_eq!(HubProtocol::selected(PAIR_ALPN), Some(HubProtocol::Pair));
    for &client in ClientProtocol::SUPPORTED {
        assert_eq!(HubProtocol::selected(client.alpn()), Some(HubProtocol::Listed(client)));
    }
    for unknown in ["", "roundhouse/client/unknown", "roundhouse/pair/2", "roundhouse/worker-extra"] {
        assert_eq!(HubProtocol::selected(unknown.as_bytes()), None);
    }
}
