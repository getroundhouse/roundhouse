use protocol::model::{
    GithubAccountId, GithubAppId, GithubRepositoryId, GithubRepositorySaid, GithubUser, Observation, ObservationKey,
    Observed, Reach, RepositoryId, Rev, Unlinked,
};

use super::keepers::Unkept;
use super::kept::Table;
use super::kinds::{Form, Kind};
use super::tables::Tables;

pub(crate) struct RepositoryReach;

impl Kind for RepositoryReach {
    type Of = RepositoryId;
    type Value = Reach;

    const FORM: Form = Form { table: "repository_reach", version: 2 };
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(repo: &RepositoryId, reach: Observed<Reach>, rev: Rev) -> Option<Observation> {
        Some(Observation::RepositoryReach { repo: repo.clone(), reach, rev })
    }

    fn key(repo: &RepositoryId) -> Option<ObservationKey> {
        Some(ObservationKey::RepositoryReach { repo: repo.clone() })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.repository_reach
    }
}

/// What GitHub said of a repository. It's kept of no record, since two repositories can be linked to one on GitHub, so
/// the hub lets go of each that none is linked to.
pub(crate) struct GithubRepository;

impl Kind for GithubRepository {
    type Of = GithubRepositoryId;
    type Value = GithubRepositorySaid;

    const FORM: Form = Form { table: "github_repository", version: 1 };
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(id: &GithubRepositoryId, said: Observed<GithubRepositorySaid>, rev: Rev) -> Option<Observation> {
        Some(Observation::GithubRepository { id: id.clone(), said, rev })
    }

    fn key(id: &GithubRepositoryId) -> Option<ObservationKey> {
        Some(ObservationKey::GithubRepository { id: id.clone() })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.github_repository
    }
}

pub(crate) struct GithubOwnerPicture;

impl Kind for GithubOwnerPicture {
    type Of = protocol::model::GithubUsername;
    type Value = String;

    const FORM: Form = Form { table: "github_owner_picture", version: 1 };
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(owner: &protocol::model::GithubUsername, url: Observed<String>, rev: Rev) -> Option<Observation> {
        Some(Observation::GithubOwnerPicture { owner: owner.clone(), url, rev })
    }

    fn key(owner: &protocol::model::GithubUsername) -> Option<ObservationKey> {
        Some(ObservationKey::GithubOwnerPicture { owner: owner.clone() })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.github_owner_picture
    }
}

/// Forgotten once it's linked.
pub(crate) struct RepositoryUnlinked;

impl Kind for RepositoryUnlinked {
    type Of = RepositoryId;
    type Value = Unlinked;

    const FORM: Form = Form { table: "repository_unlinked", version: 3 };
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(repo: &RepositoryId, why: Observed<Unlinked>, rev: Rev) -> Option<Observation> {
        Some(Observation::RepositoryUnlinked { repo: repo.clone(), why, rev })
    }

    fn key(repo: &RepositoryId) -> Option<ObservationKey> {
        Some(ObservationKey::RepositoryUnlinked { repo: repo.clone() })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.repository_unlinked
    }
}

pub(crate) struct GithubUsername;

impl Kind for GithubUsername {
    type Of = GithubAccountId;
    type Value = protocol::model::GithubUsername;

    const FORM: Form = Form { table: "github_username", version: 1 };
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(account: &GithubAccountId, username: Observed<Self::Value>, rev: Rev) -> Option<Observation> {
        Some(Observation::GithubUsername { account: account.clone(), username, rev })
    }

    fn key(account: &GithubAccountId) -> Option<ObservationKey> {
        Some(ObservationKey::GithubUsername { account: account.clone() })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.github_username
    }
}

pub(crate) struct GithubAppSaid;

impl Kind for GithubAppSaid {
    type Of = GithubAppId;
    type Value = protocol::model::GithubAppSaid;

    const FORM: Form = Form { table: "github_app_said", version: 1 };
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(app: &GithubAppId, said: Observed<Self::Value>, rev: Rev) -> Option<Observation> {
        Some(Observation::GithubAppSaid { app: *app, said, rev })
    }

    fn key(app: &GithubAppId) -> Option<ObservationKey> {
        Some(ObservationKey::GithubAppSaid { app: *app })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.github_app_said
    }
}

/// Apart from [`GithubAppSaid`], since GitHub says it in another call, as of another time.
pub(crate) struct GithubAppBot;

impl Kind for GithubAppBot {
    type Of = GithubAppId;
    type Value = GithubUser;

    const FORM: Form = Form { table: "github_app_bot", version: 1 };
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(app: &GithubAppId, bot: Observed<GithubUser>, rev: Rev) -> Option<Observation> {
        Some(Observation::GithubAppBot { app: *app, bot, rev })
    }

    fn key(app: &GithubAppId) -> Option<ObservationKey> {
        Some(ObservationKey::GithubAppBot { app: *app })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.github_app_bot
    }
}

pub(crate) struct InstalledOn;

impl Kind for InstalledOn {
    type Of = GithubAccountId;
    type Value = protocol::model::GithubUsername;

    const FORM: Form = Form { table: "installed_on", version: 1 };
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(account: &GithubAccountId, on: Observed<Self::Value>, rev: Rev) -> Option<Observation> {
        Some(Observation::InstalledOn { account: account.clone(), on, rev })
    }

    fn key(account: &GithubAccountId) -> Option<ObservationKey> {
        Some(ObservationKey::InstalledOn { account: account.clone() })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.installed_on
    }
}

/// Sent only to workers, in what they give git, and to no client. An app's installation has none, since its bot has no
/// profile.
pub(crate) struct GithubProfile;

impl Kind for GithubProfile {
    type Of = GithubAccountId;
    type Value = github::GithubProfile;

    const FORM: Form = Form { table: "github_profile", version: 1 };
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(_: &GithubAccountId, _: Observed<Self::Value>, _: Rev) -> Option<Observation> {
        None
    }

    fn key(_: &GithubAccountId) -> Option<ObservationKey> {
        None
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.github_profile
    }
}
