//! Keep the hub's response distinct from the credential command's delivery. The two
//! reports travel independently and may arrive in either order.

use std::collections::BTreeMap;

use protocol::capability::Capabilities;
use protocol::event::diagnostic::{Completion, LoginExpiry, LoginSource, Report, Route, SuppliedLogin};
use protocol::model::Seq;

use super::{Coverage, CoverageLevel, Entry, Fact, Launch};

impl Launch {
    pub fn for_run(login: SuppliedLogin, claims: Option<&Capabilities>) -> Self {
        let requests = claims.and_then(|c| c.account.credential_requests);
        let coverage = |claimed| match login.source {
            LoginSource::Machine => CoverageLevel::NotApplicable,
            LoginSource::Unknown => CoverageLevel::Unknown,
            LoginSource::HubToken | LoginSource::HubChatgpt => {
                if claims.is_none() {
                    CoverageLevel::Unknown
                } else if claimed {
                    CoverageLevel::Complete
                } else {
                    CoverageLevel::Unsupported
                }
            }
        };
        let helper = coverage(requests.is_some());
        let delivery = coverage(requests.is_some() && claims.is_some_and(|c| c.account.credential_delivery.is_some()));
        // The hub observes plan replacements even when the adapter can't confirm delivery.
        let replacement = match login.source {
            LoginSource::HubChatgpt => CoverageLevel::Complete,
            LoginSource::HubToken | LoginSource::Machine => CoverageLevel::NotApplicable,
            LoginSource::Unknown => CoverageLevel::Unknown,
        };
        Self {
            source: login.source,
            expires_at_ms: login.expires_at_ms,
            refresh_interval_ms: requests
                .filter(|_| helper == CoverageLevel::Complete)
                .and_then(|r| r.refresh_interval_ms),
            coverage: Coverage { helper, delivery, replacement, ..Coverage::default() },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Access {
    pub at_ms: i64,
    pub seq: Seq,
    pub supply: u64,
    pub expires_at_ms: Option<i64>,
}

#[derive(Default, Debug)]
pub struct LoginHistory {
    pub launch: Option<Launch>,
    pub as_of_ms: Option<i64>,
    pub coverage: Coverage,
    pub last_supplied: Option<Access>,
    pub last_sent: Option<Access>,
    pub last_helper: Option<Seq>,
    helper_calls: u32,
    replacement_requests: u32,
    pending: BTreeMap<u32, Attempt>,
    latest_attempt: u32,
    closed_through: u32,
}

#[derive(Default, Debug)]
struct Attempt {
    route: Option<Route>,
    answers: Vec<Access>,
    refused: bool,
    completed: Option<(Completion, Option<u64>)>,
}

impl LoginHistory {
    /// Zero is meaningful only when this run reported the whole interval.
    pub fn helper_calls(&self) -> Option<u32> {
        self.count(self.helper_calls, self.coverage.helper)
    }

    pub fn replacement_requests(&self) -> Option<u32> {
        self.count(self.replacement_requests, self.coverage.replacement)
    }

    fn count(&self, observed: u32, coverage: CoverageLevel) -> Option<u32> {
        let complete = coverage == CoverageLevel::Complete && self.coverage.replay != CoverageLevel::Partial;
        (observed > 0 || (self.pending() == 0 && complete)).then_some(observed)
    }

    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    pub(super) fn gap(&mut self) {
        self.helper_gap();
        self.coverage.replacement.interrupt();
    }

    fn helper_gap(&mut self) {
        self.coverage.helper.interrupt();
        self.coverage.delivery.interrupt();
    }

    fn started(&mut self, launch: Launch, row: &Entry) {
        if self.launch.is_some() {
            return;
        }
        self.launch = Some(launch);
        self.as_of_ms = Some(row.at_ms);
        // The first reports can arrive before the launch reply. Preserve losses on either path.
        let earlier = self.coverage;
        self.coverage = launch.coverage;
        if earlier.helper == CoverageLevel::Partial {
            self.helper_gap();
        }
        if earlier.replacement == CoverageLevel::Partial {
            self.coverage.replacement.interrupt();
        }
        if self.last_supplied.is_none() && launch.source == LoginSource::HubChatgpt {
            self.last_supplied =
                Some(Access { seq: row.seq, at_ms: row.at_ms, supply: 1, expires_at_ms: launch.expires_at_ms });
        }
        for number in self.pending.keys().copied().collect::<Vec<_>>() {
            self.reconcile(number);
        }
    }

    #[expect(clippy::wildcard_enum_match_arm, reason = "only launch and credential reports affect the supplied access")]
    pub(super) fn record(&mut self, row: &Entry) {
        let seq = row.seq;
        let number = match row.fact {
            Fact::AgentStarted { login: Some(launch), .. } => {
                self.started(launch, row);
                return;
            }
            Fact::Report(Report::HelperGap {} | Report::RecordingGap {}) => {
                self.as_of_ms = Some(row.at_ms);
                if matches!(row.fact, Fact::Report(Report::HelperGap {})) {
                    self.helper_gap();
                } else {
                    self.gap();
                }
                return;
            }
            Fact::Report(Report::CredentialRequested { attempt, route, .. }) => {
                self.helper_calls = self.helper_calls.saturating_add(1);
                self.pending.entry(attempt).or_default().route = Some(route);
                attempt
            }
            Fact::Report(Report::CredentialSupplied { attempt, supply, expires_at_ms, .. }) => {
                let access = Access { seq, at_ms: row.at_ms, supply, expires_at_ms };
                self.replacement_requests = self.replacement_requests.saturating_add(1);
                self.last_supplied = Some(access);
                if self.closed(attempt) {
                    self.as_of_ms = Some(row.at_ms);
                    return;
                }
                self.pending.entry(attempt).or_default().answers.push(access);
                attempt
            }
            Fact::Report(Report::CredentialFailed { attempt, .. }) => {
                self.replacement_requests = self.replacement_requests.saturating_add(1);
                if self.closed(attempt) {
                    self.as_of_ms = Some(row.at_ms);
                    return;
                }
                self.pending.entry(attempt).or_default().refused = true;
                attempt
            }
            Fact::Report(Report::HelperCompleted { attempt, result, supply, .. }) => {
                self.last_helper = Some(seq);
                self.pending.entry(attempt).or_default().completed = Some((result, supply));
                attempt
            }
            _ => return,
        };
        self.as_of_ms = Some(row.at_ms);
        self.reconcile(number);
    }

    // One ask can reach the hub again after delivery. Keep the extra decision in the timeline,
    // but only the answer acknowledged by the helper can change the delivered expiry.
    fn closed(&self, number: u32) -> bool {
        number <= self.closed_through && !self.pending.contains_key(&number)
    }

    fn close(&mut self, number: u32) {
        self.pending.remove(&number);
        self.closed_through = self.closed_through.max(number);
    }

    fn reconcile(&mut self, number: u32) {
        if let Some(launch) = self.launch {
            if launch.coverage.helper != CoverageLevel::Complete {
                self.close(number);
                return;
            }
            if launch.coverage.delivery != CoverageLevel::Complete {
                if self.pending.get(&number).is_some_and(|a| {
                    matches!(a.route, Some(Route::LaunchCache))
                        || (a.route.is_some() && (a.refused || !a.answers.is_empty()))
                }) {
                    self.close(number);
                }
                return;
            }
        }
        if number > self.latest_attempt.saturating_add(1) || number < self.latest_attempt {
            self.gap();
        }
        self.latest_attempt = self.latest_attempt.max(number);
        // Overlapping reports can be reconciled for display, but their ordering
        // no longer establishes which supply preceded a refusal.
        if self.pending.len() > 1 {
            self.gap();
        }
        let Some(attempt) = self.pending.get(&number) else { return };
        let (Some(route), Some((result, supply))) = (attempt.route, attempt.completed) else { return };
        let access = match route {
            Route::LaunchCache if self.launch.is_none() => return,
            Route::LaunchCache => self.last_supplied.filter(|access| access.supply == 1),
            Route::Hub if supply.is_some() && result == Completion::Sent => {
                let Some(answer) = attempt.answers.iter().find(|a| Some(a.supply) == supply) else { return };
                Some(*answer)
            }
            Route::Hub | Route::Unknown => None,
        };
        if let Some(access) = access.filter(|a| result == Completion::Sent && Some(a.supply) == supply) {
            self.last_sent = Some(access);
        } else if route == Route::Hub && result == Completion::Failed && supply.is_none() {
            if !attempt.refused {
                return;
            }
        } else {
            self.gap();
        }
        self.close(number);
    }

    pub(super) fn comparison(&self, row: &Entry) -> Option<LoginExpiry> {
        if self.pending() > 0
            || row.timing.is_some_and(|time| time.replayed || time.clock == protocol::event::EventClock::Unknown)
            || row.subagent
            || self.coverage.helper != CoverageLevel::Complete
            || self.coverage.delivery != CoverageLevel::Complete
            || self.coverage.replacement != CoverageLevel::Complete
            || self.coverage.replay == CoverageLevel::Partial
        {
            return None;
        }
        let access = self.last_sent.or_else(|| self.last_supplied.filter(|a| a.supply == 1))?;
        let expires_at_ms = access.expires_at_ms?;
        if let Some(time) = row.timing
            && (time.occurred_at_ms > row.at_ms || (time.occurred_at_ms < expires_at_ms) != (row.at_ms < expires_at_ms))
        {
            return None;
        }
        Some(LoginExpiry {
            last_supply_seq: access.seq,
            supplied_at_ms: access.at_ms,
            refresh_interval_ms: self.launch.and_then(|l| l.refresh_interval_ms),
            expires_at_ms,
            recorded_minus_expiry_ms: row.at_ms.checked_sub(expires_at_ms)?,
        })
    }
}

impl CoverageLevel {
    fn interrupt(&mut self) {
        if matches!(self, Self::Unknown | Self::Complete) {
            *self = Self::Partial;
        }
    }
}
