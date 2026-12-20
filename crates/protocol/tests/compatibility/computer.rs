use protocol::worker::{Ask as _, AskReply, ComputerAllowed, UseComputer, WorkerAsk};

use super::keeps_its_form;

/// It names nothing yet, and a newer worker's, which names the app the chat uses, reads as this one.
#[test]
fn asking_to_use_the_computer_and_its_answer_keep_their_form() {
    keeps_its_form(&UseComputer {}.into_ask(), r#"{"method":"computer"}"#);
    keeps_its_form(&AskReply::Computer(ComputerAllowed {}), r#"{"result":"computer"}"#);

    let newer: WorkerAsk = serde_json::from_str(r#"{"method":"computer","app":"TextEdit"}"#).unwrap();
    assert_eq!(newer, UseComputer {}.into_ask());
}
