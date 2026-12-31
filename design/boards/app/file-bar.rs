// The bar over the file tab: the path, what's said of the file, and its controls.
use board::prelude::*;

fn window(id: &'static str, source: &'static str) -> Part {
    scene(source).window().id(id)
}

fn long_paths() -> Part {
    section("A path longer than the bar").id("long-paths").of([
        says("A file's path keeps to its half of the bar. A diff's keeps clear of the controls in the middle, which stay put."),
        part("An image · File").of([window("image-file", "bar-image-file")]),
        part("An image · Diff").of([window("image-diff", "bar-image-diff")]),
        part("Source · File").of([window("text-file", "bar-text-file")]),
        part("Source · Diff").of([window("text-diff", "bar-text-diff")]),
    ])
}

fn narrow() -> Part {
    section("When the window narrows").id("narrow").of([
        says("The folders shorten first. Then an image's kind and size leave. The filename shortens last, and the zoom stays beside its switch."),
        part("1440 points").of([window("image-desk", "bar-image-desk")]),
        part("1100 points").of([window("image-narrow", "bar-image-narrow")]),
    ])
}

fn ignored() -> Part {
    section("A file Git ignores").id("ignored").of([
        says("The mark comes before the path and stays however short the path gets, so the copy button follows the filename of every file."),
        window("ignored-file", "bar-ignored"),
    ])
}

fn whole() -> Part {
    section("The whole path").id("whole").of([
        says("While the pointer rests on a path the bar has shortened, a card shows it whole. A path that fits has no card."),
        window("path-whole", "bar-path-whole"),
    ])
}

pub fn file_bar() -> Board {
    board("The file bar").status(Status::Ready).of([
        says("What the bar over the file tab shows, and what gives way when it runs out of room."),
        long_paths(),
        narrow(),
        whole(),
        ignored(),
    ])
}
