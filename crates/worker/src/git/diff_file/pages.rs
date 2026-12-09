use std::io;
use std::process::Stdio;

use protocol::client::ApiError;
use tokio::io::{AsyncBufRead, AsyncBufReadExt as _, BufReader};
use tokio::process::Command;

use super::super::{git_error, git_failed};

/// `next_line` is `None` for the last page.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Page {
    pub(super) patch: String,
    pub(super) next_line: Option<u32>,
}

/// Fails if git exited badly, unless it was stopped with lines still to write. `compared` takes exit code 1 as success,
/// for a `--no-index` diff.
pub(super) async fn patch_page(
    mut diff: Command,
    first_line: u32,
    most: usize,
    compared: bool,
) -> Result<Page, ApiError> {
    // git writes little to stderr, a warning at most, so it can wait to be read until git has written the patch.
    let mut git = diff.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| couldnt("run git", &e))?;
    let written = git.stdout.take().ok_or_else(|| git_error("git's diff was started with nowhere to write"))?;
    let page = read_page(&mut BufReader::new(written), first_line, most).await.map_err(|e| couldnt("read", &e))?;
    if page.next_line.is_some() {
        // Dropping it stops it, since it was made to be killed on drop.
        return Ok(page);
    }
    let exited = git.wait_with_output().await.map_err(|e| couldnt("wait for", &e))?;
    if !(exited.status.success() || compared && exited.status.code() == Some(1)) {
        let said = String::from_utf8_lossy(&exited.stderr);
        return Err(git_failed("git's diff of one file", exited.status, &said));
    }
    Ok(page)
}

fn couldnt(what: &str, e: &io::Error) -> ApiError {
    git_error(format!("couldn't {what} git's diff of one file: {e}"))
}

/// Lines up to `most` bytes once made UTF-8. A line longer than that is a page by itself, cut to fit, with a newline.
pub(super) async fn read_page<R: AsyncBufRead + Unpin>(
    lines: &mut R,
    first_line: u32,
    most: usize,
) -> io::Result<Page> {
    for _ in 0..first_line {
        if line(lines, 0).await?.is_none() {
            return Ok(Page { patch: String::new(), next_line: None });
        }
    }
    let mut patch = String::new();
    let mut taken = 0_u32;
    while let Some((read, cut)) = line(lines, most).await? {
        let text = String::from_utf8_lossy(&read);
        if !cut && patch.len() + text.len() <= most {
            patch.push_str(&text);
            taken += 1;
            continue;
        }
        if !patch.is_empty() {
            return Ok(Page { patch, next_line: Some(first_line.saturating_add(taken)) });
        }
        patch.push_str(&text[..text.floor_char_boundary(most.saturating_sub(1))]);
        patch.push('\n');
        let more = !lines.fill_buf().await?.is_empty();
        return Ok(Page { patch, next_line: more.then(|| first_line.saturating_add(1)) });
    }
    Ok(Page { patch, next_line: None })
}

/// The next line with its newline, and whether it was cut to `most` bytes, the rest read past. `None` once there are no
/// more.
async fn line<R: AsyncBufRead + Unpin>(lines: &mut R, most: usize) -> io::Result<Option<(Vec<u8>, bool)>> {
    let (mut line, mut cut, mut any) = (Vec::new(), false, false);
    loop {
        let held = lines.fill_buf().await?;
        if held.is_empty() {
            return Ok(any.then_some((line, cut)));
        }
        any = true;
        let (part, ended) = match memchr::memchr(b'\n', held) {
            Some(at) => (&held[..=at], true),
            None => (held, false),
        };
        let room = most.saturating_sub(line.len());
        line.extend_from_slice(&part[..part.len().min(room)]);
        cut |= part.len() > room;
        let used = part.len();
        lines.consume(used);
        if ended {
            return Ok(Some((line, cut)));
        }
    }
}
