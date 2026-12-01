#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct App(i32);

impl App {
    /// `MediaRemote` gives 0 where no app is the Now Playing app.
    pub(crate) fn from_pid(pid: i32) -> Option<Self> {
        (pid > 0).then_some(Self(pid))
    }
}

#[cfg(test)]
mod tests {
    use super::App;

    #[test]
    fn no_process_is_no_app() {
        assert_eq!(App::from_pid(0), None);
        assert_eq!(App::from_pid(501), Some(App(501)));
    }
}
