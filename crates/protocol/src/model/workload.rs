crate::tokens!(
    /// What a hub signs to prove to another service which project a workspace is in. Until it expires, it's all it
    /// takes to be that workspace there.
    #[rrpc::message(transparent)]
    WorkloadToken,
);
