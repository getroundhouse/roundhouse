use protocol::attachment::MediaType;
use protocol::event::{ContentBlock, EventBody};
use protocol::fixtures::PNG;

use super::keep;

fn said(texts: &[&str]) -> EventBody {
    let blocks = texts.iter().map(|text| ContentBlock::text(*text)).collect();
    EventBody::Assistant { message_id: None, subagent: None, model: None, blocks, first_index: None }
}

fn named(body: &EventBody) -> Vec<Vec<&str>> {
    let EventBody::Assistant { blocks, .. } = body else { panic!("{body:?}") };
    blocks
        .iter()
        .filter_map(|block| match block {
            ContentBlock::Text { images, .. } => Some(images.iter().map(|image| image.address.as_str()).collect()),
            ContentBlock::Thinking { .. }
            | ContentBlock::Image { .. }
            | ContentBlock::Call { .. }
            | ContentBlock::CallResult { .. }
            | ContentBlock::Unknown => None,
        })
        .collect()
}

fn skipped(body: &EventBody) -> Vec<&str> {
    let EventBody::Assistant { blocks, .. } = body else { panic!("{body:?}") };
    let [ContentBlock::Text { skipped_images, .. }] = blocks.as_slice() else { panic!("{blocks:?}") };
    skipped_images.iter().map(|image| image.message.as_str()).collect()
}

fn worktree_with(files: &[(&str, &[u8])]) -> tempfile::TempDir {
    let worktree = tempfile::tempdir().unwrap();
    for (name, bytes) in files {
        let file = worktree.path().join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, bytes).unwrap();
    }
    worktree
}

#[test]
fn an_image_a_text_points_to_is_named_in_its_block_and_sent_with_its_bytes() {
    let worktree = worktree_with(&[("docs/shot.png", PNG)]);
    let mut body = said(&["Done.\n\n![The board](docs/shot.png)"]);

    let kept = keep(worktree.path(), &mut body, u64::MAX);

    let [image] = kept.as_slice() else { panic!("{kept:?}") };
    assert_eq!(image.data.as_slice(), PNG);
    assert_eq!((image.attachment.name.as_str(), image.attachment.media_type), ("shot.png", MediaType::Png));
    let EventBody::Assistant { blocks, .. } = &body else { unreachable!() };
    let [ContentBlock::Text { images, .. }] = blocks.as_slice() else { panic!("{blocks:?}") };
    assert_eq!(images[0].attachment, image.attachment, "the block names the attachment sent beside it");
}

#[test]
fn a_drawing_a_text_points_to_is_kept_as_one() {
    let drawing: &[u8] =
        b"<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"4\"/>";
    let worktree = worktree_with(&[("docs/flow.svg", drawing)]);
    let mut body = said(&["![How it flows](docs/flow.svg)"]);

    let kept = keep(worktree.path(), &mut body, u64::MAX);

    let [image] = kept.as_slice() else { panic!("{kept:?}") };
    assert_eq!((image.attachment.name.as_str(), image.attachment.media_type), ("flow.svg", MediaType::Svg));
    assert_eq!(named(&body), [["docs/flow.svg"]]);
}

#[test]
fn an_address_is_read_once_for_an_event_however_many_texts_point_to_it() {
    let worktree = worktree_with(&[("shot.png", PNG)]);
    let mut body = said(&["![one](shot.png)", "![again](shot.png) and ![twice](shot.png)"]);

    let kept = keep(worktree.path(), &mut body, u64::MAX);

    assert_eq!(kept.len(), 1);
    assert_eq!(named(&body), [["shot.png"], ["shot.png"]]);
}

#[test]
fn an_absolute_path_can_name_an_outside_image_but_a_relative_path_cannot() {
    let dir = worktree_with(&[("secret.png", PNG), ("worktree/shot.png", PNG)]);
    let worktree = dir.path().join("worktree");
    std::fs::File::create(worktree.join("notes.txt")).unwrap().set_len(33 * 1024 * 1024).unwrap();
    let elsewhere = dir.path().join("secret.png").to_str().unwrap().replace('\\', "/");
    let text = format!(
        "![a](notes.txt) ![b](missing.png) ![c]({elsewhere}) ![d](../secret.png) ![e](https://example.com/x.png) ![f](shot.png)"
    );
    let mut body = said(&[&text]);

    let kept = keep(&worktree, &mut body, u64::MAX);

    assert_eq!(named(&body), [[elsewhere.as_str(), "shot.png"]]);
    assert_eq!(kept.len(), 2);
    assert_eq!(
        skipped(&body),
        [
            "notes.txt isn't an image or a video the transcript shows",
            "missing.png wasn't found",
            "secret.png isn't an allowed file path",
        ]
    );

    let mut missing_root = said(&[&format!("![outside]({elsewhere})")]);
    assert!(keep(&dir.path().join("gone"), &mut missing_root, u64::MAX).is_empty());
    assert_eq!(skipped(&missing_root), ["secret.png couldn't be read"]);
}

#[test]
fn images_past_what_an_event_can_carry_are_left_out() {
    let worktree = worktree_with(&[("first.png", PNG), ("second.png", PNG)]);
    let mut body = said(&["![a](first.png) ![b](second.png)"]);

    let kept = keep(worktree.path(), &mut body, u64::try_from(PNG.len()).unwrap());

    assert_eq!(kept.len(), 1);
    assert_eq!(named(&body), [["first.png"]]);
    assert_eq!(skipped(&body), ["second.png exceeds the space left for media in this reply"]);
}

#[test]
fn an_event_without_text_is_left_as_it_was() {
    let worktree = worktree_with(&[("shot.png", PNG)]);
    let mut body = EventBody::Notice {
        level: protocol::event::NoticeLevel::Info,
        message: "![a](shot.png)".into(),
        subagent: None,
    };
    let before = body.clone();

    let kept = keep(worktree.path(), &mut body, u64::MAX);

    assert!(kept.is_empty());
    assert_eq!(body, before);
}

#[test]
fn only_the_reply_can_embed_an_outside_image_and_it_cannot_embed_an_outside_video() {
    let dir = worktree_with(&[("shot.dat", PNG), ("movie.png", protocol::fixtures::WEBM_START), ("repo/file", b"")]);
    let worktree = dir.path().join("repo");
    let image = dir.path().join("shot.dat").to_str().unwrap().replace('\\', "/");
    let video = dir.path().join("movie.png").to_str().unwrap().replace('\\', "/");
    let text = format!("![setting]({image}) ![again]({image}) ![video]({video})");
    let mut body = said(&[&text]);
    let kept = keep(&worktree, &mut body, u64::MAX);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].attachment.media_type, MediaType::Png);
    assert_eq!(skipped(&body), ["movie.png is a video outside the worktree"]);
    let mut tool = EventBody::AgentUser { subagent: None, blocks: vec![ContentBlock::text(text)] };
    assert!(keep(&worktree, &mut tool, u64::MAX).is_empty());
    let mut room = u64::MAX;
    assert!(crate::images::attachment(&worktree, &image, &mut room).is_none());
}

#[test]
fn a_bad_header_an_oversized_image_and_a_large_drawing_leave_only_their_reasons() {
    let drawing = br#"<svg xmlns="http://www.w3.org/2000/svg" width="9000" height="9000"/>"#;
    // The same PNG header with an 8192 × 4097 canvas, 16 bits per channel and the matching IHDR checksum.
    let mut deep = PNG.to_vec();
    deep[16..33].copy_from_slice(&[0, 0, 32, 0, 0, 0, 16, 1, 16, 6, 0, 0, 0, 65, 5, 96, 237]);
    let dir = worktree_with(&[("a.png", &PNG[..8]), ("b.png", PNG), ("c.svg", drawing), ("deep.png", &deep)]);
    image::GrayImage::new(32_769, 1).save(dir.path().join("strip.png")).unwrap();
    std::fs::OpenOptions::new()
        .write(true)
        .open(dir.path().join("b.png"))
        .unwrap()
        .set_len(32 * 1024 * 1024 + 1)
        .unwrap();
    let mut body = said(&["![a](a.png) ![b](b.png) ![c](c.svg) ![d](strip.png) ![e](deep.png)"]);
    assert!(keep(dir.path(), &mut body, u64::MAX).is_empty());
    assert_eq!(
        skipped(&body),
        [
            "a.png isn't a readable image",
            "b.png exceeds the 32 MiB limit",
            "c.svg has more than 67,108,864 pixels",
            "strip.png is more than 32,768 pixels wide or tall",
            "deep.png needs more than 256 MiB to decode",
        ]
    );
}

#[cfg(unix)]
#[test]
fn neither_an_absolute_nor_a_relative_worktree_link_can_embed_an_outside_file() {
    let dir = worktree_with(&[("secret.png", PNG), ("repo/file", b"")]);
    let worktree = dir.path().join("repo");
    let link = worktree.join("inside.png");
    std::os::unix::fs::symlink(dir.path().join("secret.png"), &link).unwrap();
    let text = format!("![relative](inside.png) ![absolute]({})", link.display());
    let mut body = said(&[&text]);
    assert!(keep(&worktree, &mut body, u64::MAX).is_empty());
    assert_eq!(skipped(&body), ["inside.png isn't an allowed file path"; 2]);
}

#[tokio::test(start_paused = true)]
async fn a_slow_batch_leaves_the_text_and_a_reason_for_each_local_address_after_ten_seconds() {
    use std::time::Duration;

    use tokio::time::Instant;

    let text = "Here ![a](shot.png) ![again](shot.png) ![web](https://example.org/x.png) ![film](demo.webm)";
    let body = said(&[text, "![b](/tmp/second.png)"]);
    let started = Instant::now();
    let stuck = tokio::spawn(std::future::pending());
    let (sent, attachments) = super::keeping::finish(body, stuck).await;

    assert_eq!(started.elapsed(), Duration::from_secs(10));
    assert!(attachments.is_empty());
    let EventBody::Assistant { blocks, .. } = sent else { unreachable!() };
    assert_eq!(blocks.len(), 2);
    for (block, words, names) in [
        (&blocks[0], text, &["shot.png", "demo.webm"][..]),
        (&blocks[1], "![b](/tmp/second.png)", &["/tmp/second.png"][..]),
    ] {
        let ContentBlock::Text { text, images, skipped_images } = block else { unreachable!() };
        assert_eq!(text, words);
        assert!(images.is_empty());
        assert_eq!(skipped_images.len(), names.len());
        for (image, name) in skipped_images.iter().zip(names) {
            assert_eq!(&image.address, name);
            assert!(image.message.starts_with(name.rsplit('/').next().unwrap()));
            assert!(image.message.contains("10 seconds"));
        }
    }
}
