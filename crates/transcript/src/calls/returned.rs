use std::rc::Rc;

use protocol::attachment::Attachment;
use protocol::capability::calls::CallOutput;
use protocol::capability::calls::output::{CommandOutput, Ended, McpContent};
use protocol::client::reader::{Item, ItemId};
use protocol::event::{ContentBlock, FileChange};
use protocol::model::ToolUseId;

use super::{Answer, Prepared};

impl<'a, Image> Answer<'a, Image> {
    /// The cache key belongs to the result, even when its call is on another page.
    pub fn for_item(
        item: &'a Item,
        structured: bool,
        prepare: impl FnOnce(ItemId, &'a CallOutput) -> Rc<Prepared<'a>>,
        image: impl FnMut(&'a Attachment) -> Image,
    ) -> Option<Self> {
        let block = item.block()?;
        if let ContentBlock::Call { .. } = block {
            let reply = item.reply.as_ref()?;
            let prepared = prepare(reply.source, &reply.output);
            let images = images_of(&reply.output, &reply.images).map(image).collect();
            return Some(Self::new(reply.is_error, reply.denied.as_ref(), structured, prepared, images));
        }
        Self::from_block(block, structured, |_, output| prepare(item.order.id, output), image)
    }

    /// A live subagent result can outlive the block the client prepared it from.
    pub fn from_block<'b>(
        block: &'b ContentBlock,
        structured: bool,
        prepare: impl FnOnce(&'b ToolUseId, &'b CallOutput) -> Rc<Prepared<'a>>,
        image: impl FnMut(&'b Attachment) -> Image,
    ) -> Option<Self> {
        let ContentBlock::CallResult { tool_use_id, output, is_error, denied, images } = block else { return None };
        let images = images_of(output, images).map(image).collect();
        Some(Self::new(*is_error, denied.as_ref(), structured, prepare(tool_use_id, output), images))
    }
}

/// The call goes on as a task the hub lists, so what came back is only what it had by then.
pub fn in_the_background(output: &CallOutput) -> bool {
    matches!(
        output,
        CallOutput::Backgrounded { .. } | CallOutput::Command(CommandOutput { ended: Ended::Backgrounded { .. }, .. })
    )
}

/// Images in the result come first, then the attachments beside it.
fn images_of<'a>(output: &'a CallOutput, beside: &'a [Attachment]) -> impl Iterator<Item = &'a Attachment> {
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
    image.into_iter().chain(sent).chain(beside)
}

pub(super) fn change_of(output: &CallOutput) -> Option<&FileChange> {
    let CallOutput::Changed { files } = output else { return None };
    let [file] = files.as_slice() else { return None };
    file.change.as_ref()
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use protocol::attachment::Attachment;
    use protocol::capability::calls::output::{Ended, FileOutcome, McpContent};
    use protocol::capability::calls::{Call, CallOutput};
    use protocol::event::{ContentBlock, FileChange};
    use protocol::fixtures::{self, image};

    use super::{Answer, Prepared, Rc};
    use crate::calls::Outcome;

    fn answer(block: &ContentBlock) -> Option<Answer<'_, &Attachment>> {
        Answer::from_block(
            block,
            true,
            |_, output| Rc::new(Prepared::new(Cow::Borrowed(output))),
            std::convert::identity,
        )
    }

    fn words(text: &str) -> CallOutput {
        CallOutput::Words { text: text.into() }
    }

    #[test]
    fn only_a_result_is_one() {
        let failure = |block: &ContentBlock| {
            answer(block).and_then(|returned| returned.failure().map(|f| (f.label(), f.output.to_string())))
        };

        assert_eq!(failure(&fixtures::typed_result("c", words("a.rs"), false)), None, "it didn't fail");
        assert_eq!(failure(&fixtures::typed_denied("c", "Not that", Some("Not that"))), None, "it was denied");
        let call = fixtures::typed_call("c", Call::Command(fixtures::typed_command("ls")));
        assert!(answer(&call).is_none(), "not a result");
    }

    #[test]
    fn a_typed_command_that_failed_says_how_it_ended() {
        let label = |exit_code, ended| {
            let block = fixtures::typed_result(
                "c",
                fixtures::command_output("Exit code 9\nno such file", exit_code, ended),
                true,
            );
            let returned = answer(&block).unwrap();
            let failure = returned.failure().unwrap();
            (failure.label(), failure.output.to_string())
        };

        assert_eq!(label(Some(2), Ended::Exited), ("Exit 2".into(), "Exit code 9\nno such file".into()));
        assert_eq!(label(None, Ended::TimedOut).0, "Timed out");
        assert_eq!(label(None, Ended::Stopped).0, "Stopped");
        assert_eq!(label(Some(130), Ended::Stopped).0, "Stopped", "that it was stopped says more than its code");
        assert_eq!(label(None, Ended::Exited).0, "Error");
    }

    #[test]
    fn a_typed_result_that_says_no_words_fails_with_no_message() {
        let file = FileOutcome { path: "a.rs".into(), change: None, moved_to: None, diagnostics: Vec::new() };
        let block = fixtures::typed_result("c", CallOutput::Changed { files: vec![file] }, true);

        let returned = answer(&block).unwrap();
        let failure = returned.failure().unwrap();

        assert_eq!((failure.label().as_str(), failure.message, failure.output), ("Error", "", ""));
        assert_eq!(crate::calls::typed::text(returned.output()), "a.rs", "what came back is still there to show");
    }

    #[test]
    fn a_typed_call_the_person_denied_did_not_fail() {
        let block = fixtures::typed_denied("c", "The user said no", Some("Not that"));

        let returned = answer(&block).unwrap();

        assert!(returned.failure().is_none());
        let Outcome::Denied(denied) = returned.outcome() else { panic!("expected denial") };
        assert_eq!(denied.said.as_deref(), Some("Not that"));
    }

    /// Its summary is said as its call's line, so it's not in its text.
    #[test]
    fn a_typed_result_has_its_own_images_then_those_beside_it() {
        let content = vec![McpContent::Text { text: "two".into() }, McpContent::Image { image: image("sent") }];
        let output = CallOutput::Mcp { content, summary: Some("Did one".into()), structured: None };
        let mcp = fixtures::typed_result("c", output, false);
        let block = fixtures::with_images(mcp, vec![image("beside")]);

        let returned = answer(&block).unwrap();

        let ids: Vec<&str> = returned.images.iter().map(|image| image.id.as_str()).collect();
        assert_eq!(ids, ["sent", "beside"]);
        assert_eq!(returned.success(), Some("two"));
    }

    #[test]
    fn a_result_for_the_model_alone_is_encrypted() {
        let encrypted = |block: ContentBlock| answer(&block).unwrap().encrypted();

        assert!(encrypted(fixtures::typed_result("c", CallOutput::Encrypted, false)));
        assert!(!encrypted(fixtures::typed_result("c", words("a"), false)));
    }

    /// What came back is the API's word for why, which is all the line under the call has to say.
    #[test]
    fn a_call_to_the_advisor_that_failed_says_why() {
        let block = fixtures::typed_result("srvtoolu-1", words("overloaded"), true);

        let returned = answer(&block).unwrap();
        let failure = returned.failure().unwrap();

        assert_eq!((failure.label().as_str(), failure.message), ("Error", "overloaded"));
    }

    #[test]
    fn a_typed_result_that_changed_one_file_says_how() {
        let file = |path: &str| FileOutcome {
            path: path.into(),
            change: Some(FileChange::Created),
            moved_to: None,
            diagnostics: Vec::new(),
        };
        let changed = |files| CallOutput::Changed { files };

        assert_eq!(super::change_of(&changed(vec![file("a.rs")])), Some(&FileChange::Created));
        assert_eq!(super::change_of(&changed(vec![file("a.rs"), file("b.rs")])), None);
    }

    #[test]
    fn a_command_that_goes_on_in_the_background_says_so() {
        let ended = Ended::Backgrounded { task: "t".into() };
        let backgrounded = fixtures::typed_result("c", fixtures::command_output("", None, ended), false);
        let exited = fixtures::typed_result("c", fixtures::command_output("", Some(0), Ended::Exited), false);
        let any_other = fixtures::typed_result("c", CallOutput::Backgrounded { task: Some("t".into()) }, false);

        assert!(answer(&backgrounded).unwrap().in_the_background());
        assert!(answer(&any_other).unwrap().in_the_background());
        assert!(!answer(&exited).unwrap().in_the_background());
        assert!(!answer(&fixtures::typed_result("c", words(""), false)).unwrap().in_the_background());
    }
}
