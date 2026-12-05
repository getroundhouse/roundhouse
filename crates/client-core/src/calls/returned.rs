use protocol::attachment::Attachment;
use protocol::capability::calls::CallOutput;
use protocol::capability::calls::output::{CommandOutput, Ended, McpContent};
use protocol::event::{ContentBlock, Denied, FileChange};

use super::{Failure, ResultForm, typed};

#[derive(Clone, Debug)]
pub struct Returned<'a> {
    pub is_error: bool,
    pub denied: Option<&'a Denied>,
    pub text: String,
    pub output: &'a CallOutput,
    /// `None` unless the call changed one file and its agent said how.
    pub change: Option<&'a FileChange>,
    /// What the call is about, such as an image it read, comes first, then any beside it.
    pub images: Vec<&'a Attachment>,
    /// What came back is only for the model, so `text` holds none of it.
    pub encrypted: bool,
    form: ResultForm,
}

impl<'a> Returned<'a> {
    pub fn of(block: &'a ContentBlock) -> Option<Self> {
        let form = ResultForm::of(block)?;
        let ContentBlock::CallResult { output, is_error, denied, images, .. } = block else { return None };
        Some(Self {
            is_error: *is_error,
            denied: denied.as_ref(),
            text: typed::output(output),
            output,
            change: change_of(output),
            images: images_of(output).chain(images).collect(),
            encrypted: matches!(output, CallOutput::Encrypted),
            form,
        })
    }

    pub fn form(&self) -> ResultForm {
        self.form
    }

    /// `None` for a call the person denied, which never ran, so what came back is what they said.
    pub fn failure(&self) -> Option<Failure<'_>> {
        (self.is_error && self.denied.is_none()).then(|| Failure::read(&self.text, self.form))
    }

    pub fn in_the_background(&self) -> bool {
        in_the_background(self.output)
    }
}

/// The call goes on as a task the hub lists, so what came back is only what it had by then.
pub fn in_the_background(output: &CallOutput) -> bool {
    matches!(
        output,
        CallOutput::Backgrounded { .. } | CallOutput::Command(CommandOutput { ended: Ended::Backgrounded { .. }, .. })
    )
}

fn images_of(output: &CallOutput) -> impl Iterator<Item = &Attachment> {
    let (image, content) = match output {
        CallOutput::Image { image, .. } => (Some(image), [].as_slice()),
        CallOutput::Mcp { content, .. } => (None, content.as_slice()),
        CallOutput::Command(_)
        | CallOutput::Lines(_)
        | CallOutput::Document { .. }
        | CallOutput::Changed { .. }
        | CallOutput::Found(_)
        | CallOutput::Paths(_)
        | CallOutput::Page { .. }
        | CallOutput::WebResults { .. }
        | CallOutput::Report { .. }
        | CallOutput::Words { .. }
        | CallOutput::Encrypted
        | CallOutput::Backgrounded { .. }
        | CallOutput::Unknown => (None, [].as_slice()),
    };
    let sent = content.iter().filter_map(|content| match content {
        McpContent::Image { image } => Some(image),
        McpContent::Text { .. } | McpContent::Resource { .. } | McpContent::Other { .. } | McpContent::Unknown => None,
    });
    image.into_iter().chain(sent)
}

fn change_of(output: &CallOutput) -> Option<&FileChange> {
    let CallOutput::Changed { files } = output else { return None };
    let [file] = files.as_slice() else { return None };
    file.change.as_ref()
}

#[cfg(test)]
mod tests {
    use protocol::capability::calls::Call;
    use protocol::capability::calls::CallOutput;
    use protocol::capability::calls::output::{Ended, FileOutcome, McpContent};
    use protocol::event::{ContentBlock, FileChange};
    use protocol::fixtures::{self, image};

    use super::Returned;

    fn words(text: &str) -> CallOutput {
        CallOutput::Words { text: text.into() }
    }

    #[spec_link::spec("chats/tool-calls.md", "a-call-that-failed-says-so-before-you-open-it")]
    #[test]
    fn only_a_result_is_one() {
        let failure = |block: &ContentBlock| {
            Returned::of(block).and_then(|returned| returned.failure().map(|f| (f.ended, f.output.to_string())))
        };

        assert_eq!(failure(&fixtures::typed_result("c", words("a.rs"), false)), None, "it didn't fail");
        assert_eq!(failure(&fixtures::typed_denied("c", "Not that", Some("Not that"))), None, "it was denied");
        let call = fixtures::typed_call("c", Call::Command(fixtures::typed_command("ls")));
        assert!(Returned::of(&call).is_none(), "not a result");
    }

    #[spec_link::spec("chats/tool-calls/commands.md", "only-commands")]
    #[test]
    fn a_typed_command_that_failed_says_how_it_ended() {
        let label = |exit_code, ended| {
            let block = fixtures::typed_result(
                "c",
                fixtures::command_output("Exit code 9\nno such file", exit_code, ended),
                true,
            );
            let returned = Returned::of(&block).unwrap();
            let failure = returned.failure().unwrap();
            (failure.label(), failure.output.to_string())
        };

        assert_eq!(label(Some(2), Ended::Exited), ("Exit 2".into(), "Exit code 9\nno such file".into()));
        assert_eq!(label(None, Ended::TimedOut).0, "Timed out");
        assert_eq!(label(None, Ended::Stopped).0, "Stopped");
        assert_eq!(label(Some(130), Ended::Stopped).0, "Stopped", "that it was stopped says more than its code");
        assert_eq!(label(None, Ended::Exited).0, "Error");
    }

    #[spec_link::spec("chats/tool-calls.md", "a-call-that-failed-says-so-before-you-open-it")]
    #[spec_link::spec("chats/tool-calls/file-calls.md", "on-its-line")]
    #[test]
    fn a_typed_result_that_says_no_words_fails_with_no_message() {
        let file = FileOutcome { path: "a.rs".into(), change: None, moved_to: None, diagnostics: Vec::new() };
        let block = fixtures::typed_result("c", CallOutput::Changed { files: vec![file] }, true);

        let returned = Returned::of(&block).unwrap();
        let failure = returned.failure().unwrap();

        assert_eq!((failure.label().as_str(), failure.message, failure.output), ("Error", "", ""));
        assert_eq!(returned.text, "a.rs", "what came back is still there to show");
    }

    #[spec_link::spec("chats/tool-calls.md", "a-call-that-failed-says-so-before-you-open-it")]
    #[test]
    fn a_typed_call_the_person_denied_did_not_fail() {
        let block = fixtures::typed_denied("c", "The user said no", Some("Not that"));

        let returned = Returned::of(&block).unwrap();

        assert!(returned.failure().is_none());
        assert_eq!(returned.denied.and_then(|denied| denied.said.as_deref()), Some("Not that"));
    }

    #[spec_link::spec("chats/tool-calls/image-calls.md", "only-images")]
    #[test]
    fn a_typed_result_has_its_own_images_then_those_beside_it() {
        let content = vec![McpContent::Text { text: "two".into() }, McpContent::Image { image: image("sent") }];
        let mcp = fixtures::typed_result("c", CallOutput::Mcp { content, structured: None }, false);
        let block = fixtures::with_images(mcp, vec![image("beside")]);

        let returned = Returned::of(&block).unwrap();

        let ids: Vec<&str> = returned.images.iter().map(|image| image.id.as_str()).collect();
        assert_eq!(ids, ["sent", "beside"]);
        assert_eq!(returned.text, "two");
    }

    #[spec_link::spec("chats/tool-calls/advisor-calls.md", "only-the-advisor")]
    #[test]
    fn a_result_for_the_model_alone_is_encrypted() {
        let encrypted = |block: ContentBlock| Returned::of(&block).unwrap().encrypted;

        assert!(encrypted(fixtures::typed_result("c", CallOutput::Encrypted, false)));
        assert!(!encrypted(fixtures::typed_result("c", words("a"), false)));
    }

    /// What came back is the API's word for why, which is all the line under the call has to say.
    #[spec_link::spec("chats/tool-calls/advisor-calls.md", "only-the-advisor")]
    #[test]
    fn a_call_to_the_advisor_that_failed_says_why() {
        let block = fixtures::typed_result("srvtoolu-1", words("overloaded"), true);

        let returned = Returned::of(&block).unwrap();
        let failure = returned.failure().unwrap();

        assert_eq!((failure.label().as_str(), failure.message), ("Error", "overloaded"));
    }

    #[spec_link::spec("chats/tool-calls/file-calls.md", "on-its-line")]
    #[test]
    fn a_typed_result_that_changed_one_file_says_how() {
        let file = |path: &str| FileOutcome {
            path: path.into(),
            change: Some(FileChange::Created),
            moved_to: None,
            diagnostics: Vec::new(),
        };
        let changed = |files| fixtures::typed_result("c", CallOutput::Changed { files }, false);

        assert_eq!(Returned::of(&changed(vec![file("a.rs")])).unwrap().change, Some(&FileChange::Created));
        assert_eq!(Returned::of(&changed(vec![file("a.rs"), file("b.rs")])).unwrap().change, None);
    }

    #[spec_link::spec("chats/tool-calls/commands.md", "only-commands")]
    #[test]
    fn a_command_that_goes_on_in_the_background_says_so() {
        let ended = Ended::Backgrounded { task: "t".into() };
        let backgrounded = fixtures::typed_result("c", fixtures::command_output("", None, ended), false);
        let exited = fixtures::typed_result("c", fixtures::command_output("", Some(0), Ended::Exited), false);
        let any_other = fixtures::typed_result("c", CallOutput::Backgrounded { task: Some("t".into()) }, false);

        assert!(Returned::of(&backgrounded).unwrap().in_the_background());
        assert!(Returned::of(&any_other).unwrap().in_the_background());
        assert!(!Returned::of(&exited).unwrap().in_the_background());
        assert!(!Returned::of(&fixtures::typed_result("c", words(""), false)).unwrap().in_the_background());
    }
}
