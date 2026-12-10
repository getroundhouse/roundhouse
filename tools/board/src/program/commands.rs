use std::io::{Cursor, Write as _};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use image::{ImageReader, RgbaImage};

use super::failed::Failed;
use crate::id::Id;
use crate::listed::Listed;
use crate::nearest::nearest;
use crate::outline::source::check;
use crate::outline::{Checked, Handheld};
use crate::render::{READ_WHOLE, RenderError, Rendered, changed, compare, drawn_ago, look, outlined, overview, render};
use crate::screens::Screens;

/// What the program reads of the repo.
pub(super) struct Repo<'a> {
    pub(super) boards: &'a [Listed],
    pub(super) screens: &'a Screens,
}

impl Repo<'_> {
    pub(super) fn outlined(&self, name: &str, only: Option<&Id>) -> Result<(), Failed> {
        let (listed, board) = self.checked(name)?;
        print!("{}", outlined(&board, only).map_err(|error| not_drawn(listed, error))?);
        Ok(())
    }

    pub(super) fn looked(&self, name: &str, id: &Id, out: &Path) -> Result<(), Failed> {
        let (listed, board) = self.checked(name)?;
        let looked = look(&board, id).map_err(|error| not_drawn(listed, error))?;
        written(out, &looked)?;
        said_how_old(&board);
        if shrunk_as_its_read(&looked.image) {
            let holds: Vec<String> = looked.holds().into_iter().map(|id| format!("#{id}")).collect();
            let (named, rest) = holds.split_at(holds.len().min(NAMED));
            let more = if rest.is_empty() { String::new() } else { format!(" and {} more", rest.len()) };
            let smaller = if named.is_empty() { String::new() } else { format!(": {}{more}", named.join(", ")) };
            println!("{}, so look at what it holds{smaller}", shrunk());
        }
        Ok(())
    }

    pub(super) fn overviewed(&self, name: &str, out: &Path) -> Result<(), Failed> {
        let (listed, board) = self.checked(name)?;
        written(out, &overview(&board).map_err(|error| not_drawn(listed, error))?)?;
        said_how_old(&board);
        Ok(())
    }

    pub(super) fn compared(&self, name: &str, ids: &[Id], out: &Path) -> Result<(), Failed> {
        let (listed, board) = self.checked(name)?;
        written(out, &compare(&board, ids).map_err(|error| not_drawn(listed, error))?)?;
        said_how_old(&board);
        Ok(())
    }

    pub(super) fn rendered(&self, name: &str, out: &Path, only: Option<&Id>) -> Result<(), Failed> {
        let (listed, board) = self.checked(name)?;
        let rendered = render(&board, only).map_err(|error| not_drawn(listed, error))?;
        let before = last_drawn(out);
        written(out, &rendered)?;
        said_how_old(&board);
        before.map_or(Ok(()), |before| said_what_changed(out, &before, &rendered))
    }

    /// The board named `name`, once its file passes the source check and the board it makes passes the board's.
    pub(super) fn checked(&self, name: &str) -> Result<(&Listed, Checked), Failed> {
        let Some(listed) = self.boards.iter().find(|listed| listed.name == name) else {
            let names: Vec<&'static str> = self.boards.iter().map(|listed| listed.name).collect();
            let nearest = nearest(name, names.iter().copied());
            return Err(Failed::NoSuchBoard { name: name.to_string(), nearest, boards: names });
        };
        let refused = |refusals| Failed::Refused { file: listed.file(), refusals };
        check(listed.source).map_err(refused)?;
        let checked = Checked::new(listed.made, self.screens).map_err(refused)?;
        Ok((listed, checked.handheld_drawn_by(by_this_program(listed.name))))
    }

    /// The element alone at a handheld's sizes, as a PNG on stdout. The reach is chosen before the board is made,
    /// since a component takes its size as it's built.
    pub(super) fn at_a_handheld(&self, name: &str, id: &Id) -> Result<(), Failed> {
        look::Reach::Handheld.choose();
        let (listed, board) = self.checked(name)?;
        let rendered = render(&board, Some(id)).map_err(|error| not_drawn(listed, error))?;
        let mut png = Cursor::new(Vec::new());
        let piped = |source| Failed::Piped { source };
        rendered
            .image
            .write_to(&mut png, image::ImageFormat::Png)
            .map_err(|error| piped(std::io::Error::other(error)))?;
        std::io::stdout().write_all(png.get_ref()).map_err(piped)
    }
}

/// Draws a part of the board named `board` at a handheld's sizes by running this program again, since this process
/// has drawn, or will draw, at a desk's.
fn by_this_program(board: &'static str) -> Handheld {
    Handheld::new(move |id| {
        let program = std::env::current_exe().map_err(|error| error.to_string())?;
        let ran = Command::new(program).args(["handheld", board, id.as_str()]).output();
        let ran = ran.map_err(|error| error.to_string())?;
        if ran.status.success() { Ok(ran.stdout) } else { Err(String::from_utf8_lossy(&ran.stderr).trim().to_string()) }
    })
}

/// The picture at `out`, read before it's written over, or `None` where there's none, as for a file that's no picture.
fn last_drawn(out: &Path) -> Option<RgbaImage> {
    let mut reader = ImageReader::open(out).ok()?;
    // A tall board's picture is more than the image crate reads unless it's told to.
    reader.no_limits();
    Some(reader.decode().ok()?.to_rgba8())
}

/// Writes the picture, says how big it is, and warns of what looks wrong in what it shows.
fn written(out: &Path, rendered: &Rendered) -> Result<(), Failed> {
    save(out, &rendered.image)?;
    for warning in &rendered.warnings {
        eprintln!("warning: {warning}");
    }
    let shrunk = if rendered.scale < 1.0 {
        format!(", at {:.0}% of its true size", (rendered.scale * 100.0).max(1.0))
    } else {
        String::new()
    };
    println!("{}{shrunk}", sized(out, &rendered.image));
    Ok(())
}

/// Says how old the oldest picture is that the gallery draws only when asked, a window or a screen from a build, since
/// each shows the checkout as it was then and nothing redraws it as the code changes.
fn said_how_old(board: &Checked) {
    let drawn = drawn_ago(board);
    let Some((oldest, age)) = drawn.first() else { return };
    let others = match drawn.len() - 1 {
        0 => String::new(),
        1 => " and 1 other".to_string(),
        more => format!(" and {more} others"),
    };
    println!("{oldest}{others}: as the gallery drew them, the oldest {} ago", ago(*age));
}

/// A time gone by, to the minute, the hour or the day.
fn ago(age: Duration) -> String {
    let minutes = age.as_secs() / 60;
    match minutes {
        0 => "under a minute".to_string(),
        1 => "1 minute".to_string(),
        2..60 => format!("{minutes} minutes"),
        60..120 => "1 hour".to_string(),
        120..2880 => format!("{} hours", minutes / 60),
        _ => format!("{} days", minutes / 1440),
    }
}

/// Says which elements' pixels aren't what they were in `before`, the picture `rendered` was written over, and writes
/// the part of the picture that changed beside it.
fn said_what_changed(out: &Path, before: &RgbaImage, rendered: &Rendered) -> Result<(), Failed> {
    let beside = out.with_extension("changed.png");
    let Some(changed) = changed(before, rendered) else {
        // What changed the time before isn't what changed this time.
        let _ = std::fs::remove_file(&beside);
        println!("nothing changed");
        return Ok(());
    };
    if let Some((width, height)) = changed.was {
        println!("it was {width} by {height} pixels");
    }
    let mut names: Vec<String> = changed.ids.iter().map(|id| format!("#{id}")).collect();
    if changed.elsewhere {
        names.push("what has no ID".to_string());
    }
    if !names.is_empty() {
        println!("changed: {}", names.join(", "));
    }
    if let Some(region) = &changed.region {
        save(&beside, region)?;
        println!("{}", sized(&beside, region));
        if shrunk_as_its_read(region) {
            println!("{}, so look at the elements that changed", shrunk());
        }
    }
    Ok(())
}

/// What's said of a picture bigger than an agent reads whole, before what to look at in its place.
fn shrunk() -> String {
    format!("more than {READ_WHOLE} pixels on a side is shrunk as it's read")
}

/// The most of what an element holds that `look` names, since the outline has them all.
const NAMED: usize = 8;

fn shrunk_as_its_read(image: &RgbaImage) -> bool {
    image.width().max(image.height()) > u32::from(READ_WHOLE)
}

fn save(out: &Path, image: &RgbaImage) -> Result<(), Failed> {
    image.save(out).map_err(|source| Failed::Write { out: out.to_path_buf(), source })
}

fn sized(out: &Path, image: &RgbaImage) -> String {
    format!("{} is {} by {} pixels", out.display(), image.width(), image.height())
}

/// What's refused of a board as it's drawn names its file, as what its check refuses does.
fn not_drawn(listed: &Listed, error: RenderError) -> Failed {
    match error {
        RenderError::Refused(refusals) => Failed::Refused { file: listed.file(), refusals },
        RenderError::NotAMac
        | RenderError::Drawing(_)
        | RenderError::NoSuchElement { .. }
        | RenderError::InAComponent { .. }
        | RenderError::NotLaidOut
        | RenderError::TooBig { .. }
        | RenderError::NotFetched { .. }
        | RenderError::NotDrawn { .. }
        | RenderError::Unreadable { .. }
        | RenderError::NoHandheld { .. }
        | RenderError::Handheld { .. }
        | RenderError::Unsettled => Failed::Render(error),
    }
}
