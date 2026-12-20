use std::path::Path;

use image::{ImageReader, RgbaImage};

use super::failed::Failed;
use crate::id::Id;
use crate::listed::Listed;
use crate::nearest::nearest;
use crate::outline::Checked;
use crate::outline::source::check;
use crate::render::{READ_WHOLE, RenderError, Rendered, changed, compare, look, outlined, overview, render};

/// What the program reads of the repo.
pub(super) struct Repo<'a> {
    pub(super) boards: &'a [Listed],
}

impl Repo<'_> {
    /// Check every named board before an update can write the first picture.
    pub(super) fn selected(&self, names: &[String]) -> Result<Vec<(&Listed, Checked)>, Failed> {
        let mut seen = std::collections::HashSet::new();
        names.iter().filter(|name| seen.insert(*name)).map(|name| self.checked(name)).collect()
    }

    pub(super) fn outlined(&self, name: &str, only: Option<&Id>) -> Result<(), Failed> {
        let (listed, board) = self.checked(name)?;
        print!("{}", outlined(&board, only).map_err(|error| not_drawn(listed, error))?);
        Ok(())
    }

    pub(super) fn looked(&self, name: &str, id: &Id, out: &Path) -> Result<(), Failed> {
        let (listed, board) = self.checked(name)?;
        let looked = look(&board, id).map_err(|error| not_drawn(listed, error))?;
        written(out, &looked)?;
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
        Ok(())
    }

    pub(super) fn compared(&self, name: &str, ids: &[Id], out: &Path) -> Result<(), Failed> {
        let (listed, board) = self.checked(name)?;
        written(out, &compare(&board, ids).map_err(|error| not_drawn(listed, error))?)?;
        Ok(())
    }

    pub(super) fn rendered(&self, name: &str, out: &Path, only: Option<&Id>) -> Result<(), Failed> {
        let (listed, board) = self.checked(name)?;
        let rendered = render(&board, only).map_err(|error| not_drawn(listed, error))?;
        let before = last_drawn(out);
        written(out, &rendered)?;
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
        let checked = Checked::new(listed.made).map_err(refused)?;
        Ok((listed, checked))
    }
}

#[cfg(target_os = "macos")]
pub(super) fn gallery(boards: Vec<(&Listed, Checked)>) -> Result<(), Failed> {
    let mut problems = Vec::new();
    for (listed, board) in boards {
        let mut gallery = crate::Gallery::default();
        let name = listed.name;
        match gallery.check(name, board).map_err(|error| not_drawn(listed, error))? {
            Some(count) => println!("{name}  {count} {}", if count == 1 { "picture" } else { "pictures" }),
            None => println!("{name} isn't ready, so it should have no approved pictures"),
        }
        problems.extend(gallery.problems_in(name));
    }
    if problems.is_empty() { Ok(()) } else { Err(Failed::Gallery(problems)) }
}

#[cfg(not(target_os = "macos"))]
pub(super) fn gallery(_: Vec<(&Listed, Checked)>) -> Result<(), Failed> {
    Err(Failed::Render(RenderError::NotAMac))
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
        | RenderError::Scene { .. }
        | RenderError::Unsettled => Failed::Render(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline::board;

    #[test]
    fn the_gallery_checks_each_named_board_once_and_refuses_unknown_names() {
        let first =
            Listed { name: "app/cards", source: r#"fn cards() -> Board { board("Cards") }"#, made: || board("Cards") };
        let other = Listed { name: "app/cards-small", made: || panic!("unselected board"), ..first };
        let last = Listed { name: "components/cards", ..first };
        let repo = Repo { boards: &[first, other, last] };

        let selected = repo.selected(&[last.name.into(), first.name.into(), last.name.into()]).unwrap();
        let unknown = repo.selected(&[first.name.into(), "components/card".into()]);

        assert_eq!(selected.iter().map(|(board, _)| board.name).collect::<Vec<_>>(), [last.name, first.name]);
        assert!(matches!(unknown, Err(Failed::NoSuchBoard { name, .. }) if name == "components/card"));
    }
}
