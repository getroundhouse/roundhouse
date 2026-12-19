use client_core::unsaved_edit::ReadIn;
use protocol::model::FileVersion;

use crate::review::Held;

#[derive(Debug, Default)]
pub(in crate::file_view) struct Following {
    /// What the newest summary known says is at the path. `None` while none is known.
    held: Option<Held>,
    /// What a summary said is at the path as what shows was last known to be what's there: as the last read was asked
    /// for, or as a summary's version was the version of what shows.
    followed: Option<Held>,
    /// The version of what shows, from the read or the save it's from. `None` where nothing gave one.
    version: Option<FileVersion>,
    /// The read that's out, by the file tab's count of reads.
    out: Option<u64>,
    /// A read was asked for while one was out, so another goes once it lands.
    again: bool,
    since: SinceSummary,
    in_front: bool,
    /// A turn ended, or the workspace showed again, while the tab wasn't in front.
    behind: bool,
}

/// How the file's reads stand since the newest summary came.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SinceSummary {
    /// None was asked for.
    NotRead,
    #[default]
    Read,
    /// And once more, as one found another version than the summary's.
    ReadAgain,
}

impl Following {
    pub(in crate::file_view) fn changed(&self) -> bool {
        matches!(self.held, Some(Held::Changed(_)))
    }

    /// Another file shows, which is read now, so nothing is known of it but what the summary says.
    pub(in crate::file_view) fn showing(&mut self, held: Option<Held>) {
        *self = Self { followed: held.clone(), held, in_front: self.in_front, ..Self::default() };
    }

    /// A summary, or `None` once none is known. Says whether to read the file now.
    pub(in crate::file_view) fn summary(&mut self, held: Option<Held>, merging: Option<&ReadIn>) -> bool {
        self.held = held;
        if self.held.is_none() {
            return false;
        }
        self.since = SinceSummary::NotRead;
        self.vouch();
        self.in_front && self.out.is_none() && self.stale_by(self.incoming(merging))
    }

    /// Whether the read `read` can go now. One out holds it until that one lands.
    pub(in crate::file_view) fn ask(&mut self, read: u64) -> bool {
        if self.out.is_some() {
            self.again = true;
            return false;
        }
        self.out = Some(read);
        self.followed.clone_from(&self.held);
        (self.again, self.behind) = (false, false);
        if self.since == SinceSummary::NotRead {
            self.since = SinceSummary::Read;
        }
        true
    }

    /// What shows is of the version given, as read or saved.
    pub(in crate::file_view) fn shows(&mut self, version: Option<FileVersion>) {
        self.version = version;
        self.vouch();
    }

    /// The read `read` landed, and what's typed is taking in its text, `merging`, if it is, which shows once that merge
    /// lands. Says whether to read the file again now.
    pub(in crate::file_view) fn landed(&mut self, read: u64, merging: Option<&ReadIn>) -> bool {
        if self.out != Some(read) {
            return false;
        }
        self.out = None;
        if std::mem::take(&mut self.again) {
            return true;
        }
        if !self.in_front {
            return false;
        }
        let showing = self.incoming(merging);
        if (self.behind && !self.vouched_by(showing)) || (self.since == SinceSummary::NotRead && self.stale_by(showing))
        {
            return true;
        }
        if self.differs_by(showing) && self.since == SinceSummary::Read {
            self.since = SinceSummary::ReadAgain;
            return true;
        }
        false
    }

    /// A turn ended, or the workspace shows again. Says whether to read the file now.
    pub(in crate::file_view) fn refresh(&mut self, merging: Option<&ReadIn>) -> bool {
        if self.vouched_by(self.incoming(merging)) {
            return false;
        }
        if !self.in_front {
            self.behind = true;
            return false;
        }
        if self.out.is_some() {
            self.again = true;
            return false;
        }
        true
    }

    pub(in crate::file_view) fn in_front(&self) -> bool {
        self.in_front
    }

    /// Says whether to read the file now, as the tab comes in front.
    pub(in crate::file_view) fn set_in_front(&mut self, in_front: bool, merging: Option<&ReadIn>) -> bool {
        let came = in_front && !self.in_front;
        self.in_front = in_front;
        if !came || self.out.is_some() {
            return false;
        }
        let behind = std::mem::take(&mut self.behind);
        let showing = self.incoming(merging);
        (behind && !self.vouched_by(showing)) || self.stale_by(showing)
    }

    /// While a read is merging, compare against what it found, even if it found no version. Only `shows`
    /// commits that version, since a choice or a newer read can replace the merge.
    fn incoming<'a>(&'a self, merging: Option<&'a ReadIn>) -> Option<&'a FileVersion> {
        merging.map_or(self.version.as_ref(), |read| read.version.as_ref())
    }

    /// Where what shows is of the version `showing`.
    fn stale_by(&self, showing: Option<&FileVersion>) -> bool {
        let Some(held) = &self.held else { return false };
        match (held, showing) {
            (Held::Changed(Some(listed)), Some(shown)) => listed != shown,
            (Held::Changed(None), _) => self.since == SinceSummary::NotRead,
            (held, _) => self.followed.as_ref() != Some(held),
        }
    }

    /// The summary gives the file a version, and what shows, at `showing`, has another.
    fn differs_by(&self, showing: Option<&FileVersion>) -> bool {
        matches!((&self.held, showing), (Some(Held::Changed(Some(listed))), Some(shown)) if listed != shown)
    }

    fn vouched_by(&self, showing: Option<&FileVersion>) -> bool {
        matches!((&self.held, showing), (Some(Held::Changed(Some(listed))), Some(shown)) if listed == shown)
    }

    /// What shows is what the summary says is there, so a change from that is a change of the file.
    fn vouch(&mut self) {
        if self.vouched_by(self.version.as_ref()) {
            self.followed.clone_from(&self.held);
        }
    }
}
