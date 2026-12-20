use std::fmt::Write as _;

use crate::found::BoardFile;

/// The Rust the `boards` program includes: a module for each area, a module in it for each of its boards, and
/// `BOARDS`, which lists them. A board's module and its function are named as its file is, with `_` for each `-`,
/// so `chats/something-went-wrong.rs` holds `pub fn something_went_wrong() -> Board`, and `look/type.rs` holds
/// `pub fn r#type() -> Board`.
///
/// Each file is taken in by its path from the program's `CARGO_MANIFEST_DIR`, as the program is compiled, so what's
/// written here is the same in every checkout, and rustc names the board's own file and lines in what it says. A
/// module's file can only be named by a path written out, which would be one checkout's.
pub fn modules(boards: &[BoardFile]) -> String {
    let mut written = String::new();
    let mut areas: Vec<&str> = boards.iter().map(|board| board.area.as_str()).collect();
    areas.dedup();
    for area in areas {
        let _ = writeln!(written, "pub mod {} {{", ident(area));
        for board in boards.iter().filter(|board| board.area == area) {
            if board.name == area {
                written.push_str(NAMED_AS_ITS_AREA);
            }
            let _ = writeln!(written, "    pub mod {} {{", ident(&board.name));
            let _ = writeln!(written, "        include!({});", file(board));
            let _ = writeln!(written, "    }}");
        }
        written.push_str("}\n\n");
    }
    written.push_str("/// Every board in `design/boards`, in order.\n");
    written.push_str("pub const BOARDS: &[board::Listed] = &[\n");
    for board in boards {
        let (area, name) = (ident(&board.area), ident(&board.name));
        let _ = writeln!(written, "    board::Listed {{");
        let _ = writeln!(written, "        name: {:?},", board.path());
        let _ = writeln!(written, "        source: include_str!({}),", file(board));
        // rustc shows this line when the file has no such function, so the line says which file to look in.
        let _ = writeln!(written, "        made: {area}::{name}::{name}, // {}", named_as_its_file(board));
        let _ = writeln!(written, "    }},");
    }
    written.push_str("];\n");
    written
}

/// Clippy refuses a module named as the one it's in, which a board about the whole of its area is.
const NAMED_AS_ITS_AREA: &str =
    "    #[expect(clippy::module_inception, reason = \"a board is named for what it's about, as its area is\")]\n";

/// What a board's file holds for the program to find it, said beside where the program names it.
fn named_as_its_file(board: &BoardFile) -> String {
    let function = board.name.replace('-', "_");
    format!("design/boards/{}.rs holds `pub fn {function}() -> Board`, named as its file is", board.path())
}

/// Raw, so a file named for one of Rust's keywords, such as `type.rs`, is a module too.
fn ident(name: &str) -> String {
    format!("r#{}", name.replace('-', "_"))
}

/// The board's file, as an expression the program's build works out.
fn file(board: &BoardFile) -> String {
    format!("concat!(env!(\"CARGO_MANIFEST_DIR\"), {:?})", format!("/{}.rs", board.path()))
}
