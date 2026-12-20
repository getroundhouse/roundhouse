use protocol::client::tool_sign_ins::NoToolSignIn;

use super::Way;

#[derive(Debug)]
pub enum Found {
    NoSignIn,
    /// It takes a sign-in Roundhouse can't make. It may take a key.
    NoWay(NoToolSignIn),
    SignIn(Box<Way>),
}
