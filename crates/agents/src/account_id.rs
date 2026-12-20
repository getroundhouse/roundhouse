//! An account's ID where a CLI names its login only by what a person would recognize, such as an email.

use protocol::model::AccountId;

/// `agent`, then a hash of `named`, so what names the account doesn't hold an email. FNV-1a written out so it's the
/// same in every build, since the hub keeps limits under it across updates.
pub(crate) fn hashed(agent: &str, named: &str) -> AccountId {
    let hash = named
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    AccountId::from(format!("{agent}-{hash:016x}"))
}
