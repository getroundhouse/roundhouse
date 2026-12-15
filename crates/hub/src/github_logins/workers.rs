//! Each connected workspace follows the account it picked, including while another account is
//! the hub default. The login lock orders initial reads with renewal, revocation and reassignment.
use std::collections::HashMap;

use protocol::model::WorkspaceId;
use protocol::worker::GithubCredential;
use tokio::sync::watch;
use tracing::error;

use super::{DefaultCredential, GithubLogin, GithubLogins};
use crate::login_files::Locked;
use crate::store::{StoreError, WorkerLogin};

pub(super) type Workers = HashMap<WorkspaceId, watch::Sender<GithubCredential>>;

impl GithubLogins {
    pub(crate) fn follow_worker(
        &self,
        id: WorkspaceId,
        managed: bool,
        reconnect: bool,
        now_ms: i64,
    ) -> Result<watch::Receiver<GithubCredential>, StoreError> {
        let files = self.files.lock();
        let login = self.store.worker_login(&id, managed, reconnect)?;
        let initial = self.for_worker(&files, &login, now_ms);
        let mut workers = self.workers.lock();
        workers.retain(|_, s| s.receiver_count() != 0);
        let (sender, receiver) = watch::channel(initial);
        workers.insert(id, sender);
        Ok(receiver)
    }

    pub(super) fn publish_workers(&self, files: &Locked<'_, GithubLogin>, now_ms: i64) {
        let mut workers = self.workers.lock();
        workers.retain(|_, s| s.receiver_count() != 0);
        if workers.is_empty() {
            return;
        }
        let choices = self.store.worker_logins().unwrap_or_else(|e| {
            error!(name:"github.assignments_unreadable",error=%e,"Couldn’t read workspace logins");
            HashMap::new()
        });
        // Read each login once, however many workspaces use it.
        let mut credentials = HashMap::new();
        for (id, sender) in workers.iter() {
            let login = choices.get(id);
            let next = credentials.entry(login).or_insert_with(|| match login {
                Some(choice) => self.for_worker(files, choice, now_ms),
                None => GithubCredential::Blocked {
                    reason: "Roundhouse couldn’t read the workspace’s GitHub login.".into(),
                },
            });
            sender.send_if_modified(|current| {
                if current == next {
                    return false;
                }
                current.clone_from(next);
                true
            });
        }
    }

    fn for_worker(&self, files: &Locked<'_, GithubLogin>, login: &WorkerLogin, now_ms: i64) -> GithubCredential {
        let WorkerLogin::Hub(chosen) = login else {
            return GithubCredential::MachineLogin;
        };
        // Most workers share the current default, whose token we already read under the same lock.
        let default = self.credential.borrow();
        match (&*default, chosen) {
            (DefaultCredential::NoAccount { .. }, None) => return default.for_workers(),
            (
                DefaultCredential::Account { account, .. }
                | DefaultCredential::Blocked { account: Some(account), .. }
                | DefaultCredential::Unnamed { account, .. },
                Some(id),
            ) if account == id => return default.for_workers(),
            _ => {}
        }
        let Some(id) = chosen else {
            return GithubCredential::Blocked {
                reason: "This workspace started without a GitHub account. Restart it to use the project’s account."
                    .into(),
            };
        };
        let credential = self.credential_of(files, now_ms, id).for_workers();
        if matches!(credential, GithubCredential::Blocked { .. }) {
            if matches!(*default, DefaultCredential::NoAccount { .. })
                && !self.store.has_github_accounts().unwrap_or(true)
            {
                return default.for_workers();
            }
            return GithubCredential::Blocked{reason:"This workspace’s GitHub account is unavailable. Check its login in Settings or restart the workspace to use the project’s current account.".into()};
        }
        credential
    }
}
