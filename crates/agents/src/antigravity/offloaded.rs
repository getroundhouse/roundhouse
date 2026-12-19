//! `agy` saves an image a tool sent back to a file when it's too large to give the model with the result, and ends
//! the result's text with a line saying where, as `docs/reference/antigravity-cli.md` says. The image is kept as an
//! attachment in that line's place, as an image another CLI sends in its result is.

use std::path::{Path, PathBuf};

use protocol::attachment::NewAttachment;
use protocol::capability::calls::CallOutput;
use protocol::capability::calls::output::McpContent;

use crate::sent_images;

const OPEN: &str = "[Resource offloaded to file://";
const STEPS: &str = "/.system_generated/steps/";

/// Takes each image `output`'s text says was saved under `brain`, the conversation's folder. A line that names
/// anything else, or a file that isn't an image, is left as text.
pub(super) async fn kept(output: &mut CallOutput, brain: Option<&Path>) -> Vec<NewAttachment> {
    let (CallOutput::Mcp { content, .. }, Some(brain)) = (output, brain) else { return Vec::new() };
    let mut kept = Vec::new();
    let mut read = Vec::with_capacity(content.len());
    for block in std::mem::take(content) {
        let McpContent::Text { text } = block else {
            read.push(block);
            continue;
        };
        let mut left = Vec::new();
        let mut images = Vec::new();
        for line in text.split('\n') {
            match image(line, brain).await {
                Some(image) => images.push(image),
                None => left.push(line),
            }
        }
        if !left.is_empty() {
            read.push(McpContent::Text { text: left.join("\n") });
        }
        for image in images {
            read.push(McpContent::Image { image: image.attachment.clone() });
            kept.push(image);
        }
    }
    *content = read;
    kept
}

async fn image(line: &str, brain: &Path) -> Option<NewAttachment> {
    sent_images::kept(tokio::fs::read(saved(line, brain)?).await.ok()?)
}

/// Where under `brain` the line says a file was saved. Only the step and the file's name are taken from the line, so
/// it can name nothing outside the conversation's folder, whatever a tool wrote in its result.
fn saved(line: &str, brain: &Path) -> Option<PathBuf> {
    let said = line.strip_prefix(OPEN)?.strip_suffix(']')?.replace('\\', "/");
    let (_, within) = said.rsplit_once(STEPS)?;
    let (step, name) = within.split_once('/')?;
    let numbered = !step.is_empty() && step.bytes().all(|byte| byte.is_ascii_digit());
    let named = !name.is_empty() && !name.contains('/') && name != "." && name != "..";
    (numbered && named).then(|| brain.join(".system_generated").join("steps").join(step).join(name))
}

#[cfg(test)]
mod tests {
    use protocol::attachment::MediaType;

    use super::*;

    /// As far as says what it is.
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

    fn result(text: &str) -> CallOutput {
        CallOutput::Mcp { content: vec![McpContent::Text { text: text.into() }], summary: None, structured: None }
    }

    /// A conversation's folder with `files` saved at its steps, and the line `agy` writes for each.
    fn brain(files: &[(&str, &[u8])]) -> (tempfile::TempDir, Vec<String>) {
        let home = tempfile::tempdir().unwrap();
        let lines = files.iter().map(|(within, bytes)| {
            let path = home.path().join(".system_generated").join("steps").join(within);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, bytes).unwrap();
            format!("{OPEN}{}]", path.display())
        });
        let lines = lines.collect();
        (home, lines)
    }

    #[tokio::test]
    async fn an_image_agy_saved_is_kept_in_place_of_the_line_that_says_where() {
        let (home, lines) = brain(&[("7/media_0.png", PNG), ("7/media_1.png", PNG)]);
        let mut output = result(&format!("Took a screenshot\nThe tab as it shows now.\n{}\n{}", lines[0], lines[1]));

        let kept = kept(&mut output, Some(home.path())).await;

        let CallOutput::Mcp { content, .. } = output else { panic!("{output:?}") };
        let images: Vec<_> = kept.iter().map(|image| McpContent::Image { image: image.attachment.clone() }).collect();
        let text = McpContent::Text { text: "Took a screenshot\nThe tab as it shows now.".into() };
        assert_eq!(content, [text, images[0].clone(), images[1].clone()]);
        assert_eq!(kept[0].data.as_slice(), PNG);
        assert_eq!(kept[0].attachment.media_type, MediaType::Png);
        assert_ne!(kept[0].attachment.id, kept[1].attachment.id);
    }

    #[tokio::test]
    async fn a_result_that_is_only_an_image_keeps_no_empty_text() {
        let (home, lines) = brain(&[("3/media_0.png", PNG)]);
        let mut output = result(&lines[0]);

        let kept = kept(&mut output, Some(home.path())).await;

        let CallOutput::Mcp { content, .. } = output else { panic!("{output:?}") };
        assert_eq!(content, [McpContent::Image { image: kept[0].attachment.clone() }]);
    }

    #[tokio::test]
    async fn a_line_that_names_no_image_of_this_conversation_is_left_as_text() {
        let (home, lines) = brain(&[("7/media_0.txt", b"words"), ("7/media_1.png", PNG)]);
        let (other, elsewhere) = brain(&[("7/media_9.png", PNG)]);
        let outside = home.path().join("outside.png");
        std::fs::write(&outside, PNG).unwrap();
        let steps = home.path().join(".system_generated").join("steps");
        std::fs::write(steps.join("..").join("beside.png"), PNG).unwrap();
        for line in [
            lines[0].clone(),
            elsewhere[0].clone(),
            format!("{OPEN}{}]", outside.display()),
            format!("{OPEN}{}]", steps.join("..").join("..").join("outside.png").display()),
            format!("{OPEN}{}]", steps.join("..").join("beside.png").display()),
            format!("{OPEN}{}]", steps.join("7").join("gone.png").display()),
            format!("{} and more", lines[1]),
        ] {
            let mut output = result(&line);

            let kept = kept(&mut output, Some(home.path())).await;

            assert!(kept.is_empty(), "{line}");
            assert_eq!(output, result(&line));
        }
        drop(other);
    }

    #[tokio::test]
    async fn a_result_is_left_alone_without_the_conversations_folder_or_for_another_kind_of_call() {
        let (home, lines) = brain(&[("7/media_0.png", PNG)]);
        let mut unknown_home = result(&lines[0]);
        let mut words = CallOutput::Words { text: lines[0].clone() };

        assert!(kept(&mut unknown_home, None).await.is_empty());
        assert!(kept(&mut words, Some(home.path())).await.is_empty());

        assert_eq!(unknown_home, result(&lines[0]));
        assert_eq!(words, CallOutput::Words { text: lines[0].clone() });
    }
}
