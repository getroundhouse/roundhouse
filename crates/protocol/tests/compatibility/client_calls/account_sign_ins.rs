use protocol::client::account_sign_ins::{
    AccountSignInBegun, AccountSignInCancel, AccountSignInEnded, AccountSignInFinish, AccountSignInPage,
    AccountSignInReturned, AccountSignInStart,
};
use protocol::client::{ClientRequest, ClientResponse};
use protocol::model::AgentKind;

use super::{answered, asked};

#[test]
fn a_browser_on_the_client_can_start_finish_and_cancel_a_hub_account_sign_in() {
    asked(
        ClientRequest::AccountSignInStart(AccountSignInStart {
            id: "i".into(),
            agent: AgentKind::Codex,
            account: None,
            port: 17867,
        }),
        r#"{"method":"account_sign_in_start","id":"i","agent":"codex","port":17867}"#,
    );
    answered(
        ClientResponse::AccountSignInBegun(AccountSignInBegun {
            page: AccountSignInPage::new("https://example.invalid/"),
        }),
        r#"{"result":"account_sign_in_begun","page":"https://example.invalid/"}"#,
    );
    asked(
        ClientRequest::AccountSignInFinish(AccountSignInFinish {
            id: "i".into(),
            returned: AccountSignInReturned::new("code=a&state=b"),
        }),
        r#"{"method":"account_sign_in_finish","id":"i","returned":"code=a&state=b"}"#,
    );
    answered(
        ClientResponse::AccountSignInEnded(AccountSignInEnded::Declined),
        r#"{"result":"account_sign_in_ended","status":"declined"}"#,
    );
    asked(
        ClientRequest::AccountSignInCancel(AccountSignInCancel { id: "i".into() }),
        r#"{"method":"account_sign_in_cancel","id":"i"}"#,
    );
}
