use protocol::client::terminals::{TerminalClose, TerminalOpen};
use protocol::client::{ClientFrame, ClientRequest, ClientResponse, HubFrame, HubNotice, HubStatus, ReplyOutcome};
use protocol::frame;
use protocol::model::{RecordKey, Records, Rev, Terminal};
use protocol::terminal::{
    CellColor, CellStyle, Numbering, RowJson, RowNumber, RowRun, Span, TerminalExit, TerminalPicture, TerminalRow,
    TerminalSize, TerminalUpdate,
};

use crate::keeps_its_form;

const SIZE: TerminalSize = TerminalSize { cols: 80, rows: 24 };

fn terminal() -> Terminal {
    Terminal { id: "t".into(), workspace_id: "w".into(), opened_at_ms: 5, rev: Rev::new(9) }
}

#[test]
fn every_request_a_client_makes_of_a_terminal_keeps_its_form() {
    let client_asked = |request: ClientRequest, form: &str| {
        keeps_its_form(&ClientFrame { id: 7, request }, &format!(r#"{{"id":7,"request":{form}}}"#));
    };

    let open = TerminalOpen { workspace_id: "w".into(), id: "t".into(), size: SIZE };
    client_asked(
        ClientRequest::TerminalOpen(open),
        r#"{"method":"terminal_open","workspace_id":"w","id":"t","size":{"cols":80,"rows":24}}"#,
    );
    client_asked(
        ClientRequest::TerminalClose(TerminalClose { id: "t".into() }),
        r#"{"method":"terminal_close","id":"t"}"#,
    );
}

#[test]
fn a_terminals_record_keeps_its_form_as_a_reply_a_notice_and_a_removal() {
    let record = r#""id":"t","workspace_id":"w","opened_at_ms":5,"rev":9"#;

    let reply = HubFrame::Reply { id: 7, outcome: ReplyOutcome::Response(ClientResponse::Terminal(terminal())) };
    keeps_its_form(&reply, &format!(r#"{{"frame":"reply","id":7,"response":{{"result":"terminal",{record}}}}}"#));
    let notice = HubFrame::Notice { subscription_id: 1, notice: HubNotice::Terminal(terminal()) };
    keeps_its_form(
        &notice,
        &format!(r#"{{"frame":"notice","subscription_id":1,"notice":{{"notice":"terminal",{record}}}}}"#),
    );
    let removed = HubNotice::Removed { record: RecordKey::Terminal { id: "t".into() }, rev: Rev::new(10) };
    keeps_its_form(&removed, r#"{"notice":"removed","record":{"kind":"terminal","id":"t"},"rev":10}"#);
}

#[test]
fn what_a_hub_sends_a_client_that_watches_keeps_its_form() {
    let span = Span { text: "hi".into(), style: Some(0), ..Span::default() };
    let style = CellStyle { foreground: Some(CellColor::Palette(2)), ..CellStyle::default() };
    let row = TerminalRow { spans: vec![span], styles: vec![style], wraps: true };
    let picture = TerminalPicture {
        numbering: Numbering::new(3),
        size: SIZE,
        top: RowNumber::new(900),
        first: RowNumber::new(30),
        rows: vec![RowRun { from: RowNumber::new(901), rows: vec![RowJson::new(&row).unwrap()] }],
        kept_from: RowNumber::new(800),
        whole: false,
        fresh: false,
        cursor: None,
        state: None,
    };
    keeps_its_form(
        &HubFrame::TerminalPicture { subscription_id: 4, picture },
        concat!(
            r#"{"frame":"terminal_picture","subscription_id":4,"picture":{"numbering":3,"size":{"cols":80,"rows":24},"#,
            r#""top":900,"first":30,"rows":[{"from":901,"rows":[{"s":[{"t":"hi","y":0}],"w":true,"y":[{"f":2}]}]}],"#,
            r#""kept_from":800}}"#,
        ),
    );
}

#[test]
fn a_list_of_records_has_its_terminals_and_reads_without_them() {
    let before: Records =
        serde_json::from_str(r#"{"repos":[],"workspaces":[],"sessions":[],"comments":[],"rev":4}"#).unwrap();
    assert_eq!(before.terminals, Vec::new());
    assert!(!serde_json::to_string(&before).unwrap().contains("terminals"));

    let with = Records { terminals: vec![terminal()], ..Records::default() };
    let line = serde_json::to_string(&with).unwrap();
    assert!(line.contains(r#""terminals":[{"id":"t","workspace_id":"w","opened_at_ms":5,"rev":9}]"#), "{line}");
    assert_eq!(serde_json::from_str::<Records>(&line).unwrap(), with);
}

#[test]
fn every_update_a_hub_sends_a_client_of_a_terminal_keeps_its_form() {
    let sent = |update: TerminalUpdate, form: &str| {
        let frame = HubFrame::Terminal { subscription_id: 3, update };
        keeps_its_form(&frame, &format!(r#"{{"frame":"terminal","subscription_id":3,"update":{form}}}"#));
    };

    sent(TerminalUpdate::Exited(TerminalExit { code: Some(0) }), r#"{"update":"exited","code":0}"#);
    sent(TerminalUpdate::Exited(TerminalExit { code: None }), r#"{"update":"exited","code":null}"#);
}

#[test]
fn an_update_this_build_doesnt_know_still_reads() {
    let line = br#"{"frame":"terminal","subscription_id":3,"update":{"update":"title","title":"vim"}}"#;
    let frame: HubFrame = frame::decode(line).unwrap();
    assert_eq!(frame, HubFrame::Terminal { subscription_id: 3, update: TerminalUpdate::Unknown });
}

/// A hub from before terminals has none to count.
#[test]
fn a_hubs_status_counts_its_open_terminals() {
    let fields = r#""pid":7,"hub_version":"a","protocol_version":4,"started_at_ms":1,"workers":1,"running_sessions":0,"clients":1,"on_demand":true"#;
    let now: HubStatus = serde_json::from_str(&format!(r#"{{{fields},"open_terminals":2}}"#)).unwrap();
    let before: HubStatus = serde_json::from_str(&format!("{{{fields}}}")).unwrap();

    assert_eq!(now.open_terminals, 2);
    assert!(!now.is_idle(), "stopping it would end their shells");
    assert_eq!(before.open_terminals, 0, "from a hub from before terminals");
    assert!(before.is_idle());
}
