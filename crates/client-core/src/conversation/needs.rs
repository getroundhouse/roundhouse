#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Dictation,
    Speech,
}

impl Part {
    pub const ALL: [Self; 2] = [Self::Dictation, Self::Speech];

    pub fn name(self) -> &'static str {
        match self {
            Self::Dictation => "Dictation",
            Self::Speech => "Speech",
        }
    }

    fn called(self) -> &'static str {
        match self {
            Self::Dictation => "dictation",
            Self::Speech => "speech",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Readiness {
    NotOn,
    /// From 0 to 1, once that's known.
    Downloading(Option<f32>),
    Preparing,
    Ready,
    Failed(String),
}

impl Readiness {
    pub fn says(&self) -> String {
        match self {
            Self::NotOn => "Not on".into(),
            Self::Downloading(None) => "Downloading".into(),
            Self::Downloading(Some(done)) => format!("Downloading, {}", percent(*done)),
            Self::Preparing => "Preparing".into(),
            Self::Ready => "Ready".into(),
            Self::Failed(why) => format!("Couldn't get it ready: {why}"),
        }
    }

    fn getting_ready(&self) -> bool {
        matches!(self, Self::Downloading(_) | Self::Preparing)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Needs {
    pub dictation: Readiness,
    pub speech: Readiness,
}

impl Needs {
    pub const READY: Self = Self { dictation: Readiness::Ready, speech: Readiness::Ready };

    pub fn of(&self, part: Part) -> &Readiness {
        match part {
            Part::Dictation => &self.dictation,
            Part::Speech => &self.speech,
        }
    }

    pub fn ready(&self) -> bool {
        Part::ALL.into_iter().all(|part| *self.of(part) == Readiness::Ready)
    }

    pub fn not_on(&self) -> Vec<Part> {
        self.parts(|readiness| *readiness == Readiness::NotOn)
    }

    pub fn turn_on(&self) -> Option<String> {
        match self.not_on().as_slice() {
            [] => None,
            [part] => Some(format!("Turn on {}", part.called())),
            [..] => Some("Turn on both".into()),
        }
    }

    pub fn failed(&self) -> Option<Part> {
        Part::ALL.into_iter().find(|part| matches!(self.of(*part), Readiness::Failed(_)))
    }

    pub fn says(&self) -> Option<String> {
        if let Some(part) = self.failed()
            && let Readiness::Failed(why) = self.of(part)
        {
            return Some(format!("Couldn't get {} ready: {why}", part.called()));
        }
        match self.not_on().as_slice() {
            [] => {}
            [Part::Speech] => return Some("Turn on speech to hear replies".into()),
            [Part::Dictation] => return Some("Turn on dictation to talk".into()),
            [..] => return Some("Turn on dictation and speech to talk".into()),
        }
        match self.parts(Readiness::getting_ready).as_slice() {
            [] => None,
            [part] => Some(match self.of(*part) {
                Readiness::Downloading(Some(done)) => format!("Getting {} ready, {}", part.called(), percent(*done)),
                Readiness::Downloading(None)
                | Readiness::Preparing
                | Readiness::NotOn
                | Readiness::Ready
                | Readiness::Failed(_) => format!("Getting {} ready", part.called()),
            }),
            [..] => Some("Getting dictation and speech ready".into()),
        }
    }

    fn parts(&self, which: impl Fn(&Readiness) -> bool) -> Vec<Part> {
        Part::ALL.into_iter().filter(|part| which(self.of(*part))).collect()
    }
}

fn percent(done: f32) -> String {
    format!("{:.0}%", done * 100.0)
}
