protocol::tokens!(
    AccessToken,
    /// An authorization server may take each only once, so only the hub uses it.
    RefreshToken,
    AuthorizationCode,
    Verifier,
    SignInState,
    /// The address of the page the person approves on, which has the sign-in's state in it.
    AuthorizationPage,
);
