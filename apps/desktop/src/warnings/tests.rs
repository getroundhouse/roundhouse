use protocol::model::{GithubLoginKind, GithubRepositoryName, InstalledApp, RepositoryUnseen};

use super::{Answer, Warning, separate_sentence};

const APPROVE_AT: &str = "https://github.com/settings/connections/applications/an-app";

fn unseen(login: GithubLoginKind) -> RepositoryUnseen {
    RepositoryUnseen {
        account: None,
        repository: GithubRepositoryName::named("railworks/roundhouse"),
        username: "ada".into(),
        login,
        installation: None,
        said: "Could not resolve to a Repository with the name 'railworks/roundhouse'".into(),
        approve_at: (login == GithubLoginKind::SignIn).then(|| APPROVE_AT.to_string()),
    }
}

#[test]
fn what_to_do_goes_by_how_the_default_s_login_is_held() {
    let signed_in = Warning::unseen(&unseen(GithubLoginKind::SignIn));
    let token = Warning::unseen(&unseen(GithubLoginKind::Token));
    let gh = Warning::unseen(&unseen(GithubLoginKind::Gh));

    assert_eq!(signed_in.wrong, "Roundhouse can't see railworks/roundhouse on GitHub as ada.");
    assert!(
        signed_in.then.starts_with(
            "So it can't show this workspace's pull request or its checks. GitHub says: Could not resolve to a \
             Repository with the name 'railworks/roundhouse'. If railworks limits which apps can reach it, approve \
             Roundhouse for railworks."
        ),
        "{}",
        signed_in.then
    );
    let approve = Answer::OnGithub { label: "Approve on GitHub", page: APPROVE_AT.to_string() };
    assert_eq!(signed_in.answers, [approve, Answer::OpenGit]);
    assert!(
        token.then.ends_with(
            "Give the token access to it, ask railworks to give ada access, or connect an account that can see it."
        ),
        "{}",
        token.then
    );
    assert!(gh.then.contains("Log gh in as someone who can see it"), "{}", gh.then);
    for warning in [&token, &gh] {
        assert_eq!(warning.answers, [Answer::OpenGit], "nothing to approve but a sign-in's app");
    }
}

#[test]
fn a_github_app_is_given_the_repository_where_it_s_installed() {
    let installed_on = |on: &str| RepositoryUnseen {
        installation: Some(InstalledApp { slug: "railworks-roundhouse".into(), on: on.into() }),
        ..unseen(GithubLoginKind::App)
    };

    let on_owner = Warning::unseen(&installed_on("Railworks"));
    let elsewhere = Warning::unseen(&installed_on("ada"));

    let install = "https://github.com/apps/railworks-roundhouse/installations/new".to_string();
    assert_eq!(on_owner.answers, [Answer::OnGithub { label: "Install on GitHub", page: install }, Answer::OpenGit]);
    assert!(
        on_owner.then.ends_with(
            "Install the app on railworks with access to railworks/roundhouse, or connect an account that can see it."
        ),
        "{}",
        on_owner.then
    );
    assert!(elsewhere.then.contains("Its app is installed only on ada"), "{}", elsewhere.then);
    assert_eq!(elsewhere.answers, [Answer::OpenGit]);
}

#[test]
fn what_another_system_said_reads_as_a_separate_sentence() {
    let keychain = "the Keychain is locked or refused the app: User canceled the operation.";
    assert_eq!(separate_sentence(keychain), "The Keychain is locked or refused the app: User canceled the operation.");
    assert_eq!(separate_sentence("the Secret Service isn't working "), "The Secret Service isn't working.");
}

#[test]
fn push_and_read_offer_each_destination_once() {
    let app = InstalledApp { slug: "railworks-roundhouse".into(), on: "railworks".into() };
    let read = RepositoryUnseen { installation: Some(app), ..unseen(GithubLoginKind::App) };
    let install = "https://github.com/apps/railworks-roundhouse/installations/new";
    let both = |read| Warning::blocked("Push blocked".into(), "Denied".into(), Some(install.into()), Some(read));
    assert_eq!(both(&read).answers, Warning::unseen(&read).answers);
    let sign_in = unseen(GithubLoginKind::SignIn);
    let both = both(&sign_in);
    assert!(both.read.unwrap().contains("railworks/roundhouse for ada"));
    assert_eq!(
        both.answers,
        [
            Answer::OnGithub { label: "Install on GitHub", page: install.into() },
            Answer::OnGithub { label: "Approve on GitHub", page: APPROVE_AT.into() },
            Answer::OpenGit,
        ]
    );
}
