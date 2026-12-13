/// Each account's reserve, from 1 to 100 percent, or `NULL` for none. Only an account whose login a person added has
/// one.
pub(super) const RESERVES: &str = r"
    ALTER TABLE accounts ADD COLUMN reserve_percent INTEGER;
";

/// Nothing of it is carried to the cache file: a worker reads it again after the next launch on the account's login.
pub(super) const IDENTITY_OBSERVED: &str = r"
    ALTER TABLE accounts DROP COLUMN model_provider;
    ALTER TABLE accounts DROP COLUMN plan;
    ALTER TABLE accounts DROP COLUMN login;
    ALTER TABLE accounts DROP COLUMN email;
";

/// Nothing of it is carried to the cache file: each account's limits are known again once an agent under it next says
/// them.
pub(super) const LIMITS_OBSERVED: &str = r"
    DROP TABLE account_limits;
";

/// The issued client and verified identity survive disconnect so the next sign-in can use the same registration.
/// The renewable session lives only in the private file that `login_file` names.
pub(super) const CHATGPT: &str = r"
    ALTER TABLE accounts ADD COLUMN chatgpt_registration TEXT;
";
