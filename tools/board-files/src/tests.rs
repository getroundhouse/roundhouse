use std::fs;

use tempfile::tempdir;

use super::{BoardFile, Error, found, modules};

fn board(area: &str, name: &str) -> BoardFile {
    BoardFile { area: area.to_string(), name: name.to_string() }
}

#[test]
fn a_board_is_a_rust_file_in_an_areas_folder() {
    let folder = tempdir().unwrap();
    for area in ["chats", "components"] {
        fs::create_dir(folder.path().join(area)).unwrap();
    }
    fs::create_dir(folder.path().join("chats/now")).unwrap();
    for file in [
        "main.rs",
        "Cargo.toml",
        "components/chip-kinds.rs",
        "chats/something-went-wrong.rs",
        "chats/a-plan.rs",
        "chats/now.png",
        "chats/now/rows.rs",
    ] {
        fs::write(folder.path().join(file), "").unwrap();
    }

    let boards = found(folder.path()).unwrap();

    assert_eq!(
        boards,
        [board("chats", "a-plan"), board("chats", "something-went-wrong"), board("components", "chip-kinds")]
    );
}

#[test]
fn a_file_or_a_folder_that_cant_name_a_module_is_refused() {
    for file in ["chats/2-plans.rs", "chats/A plan.rs", "chats/a_plan.rs", "Chats/a-plan.rs"] {
        let folder = tempdir().unwrap();
        let file = folder.path().join(file);
        fs::create_dir(file.parent().unwrap()).unwrap();
        fs::write(&file, "").unwrap();

        let refused = found(folder.path()).unwrap_err();

        assert!(matches!(&refused, Error::Name { path } if *path == file), "{refused:?}");
    }
}

#[test]
fn a_folder_that_isnt_there_is_an_error() {
    let folder = tempdir().unwrap();
    let missing = folder.path().join("boards");

    let refused = found(&missing).unwrap_err();

    assert!(matches!(&refused, Error::Read { path, .. } if *path == missing), "{refused:?}");
}

#[test]
fn each_board_is_a_module_named_as_its_file_and_listed_with_its_source() {
    let boards = [
        board("chats", "a-plan"),
        board("chats", "something-went-wrong"),
        board("look", "look"),
        board("look", "type"),
    ];

    let written = modules(&boards);

    assert_eq!(
        written,
        r#"pub mod r#chats {
    pub mod r#a_plan {
        include!(concat!(env!("CARGO_MANIFEST_DIR"), "/chats/a-plan.rs"));
    }
    pub mod r#something_went_wrong {
        include!(concat!(env!("CARGO_MANIFEST_DIR"), "/chats/something-went-wrong.rs"));
    }
}

pub mod r#look {
    #[expect(clippy::module_inception, reason = "a board is named for what it's about, as its area is")]
    pub mod r#look {
        include!(concat!(env!("CARGO_MANIFEST_DIR"), "/look/look.rs"));
    }
    pub mod r#type {
        include!(concat!(env!("CARGO_MANIFEST_DIR"), "/look/type.rs"));
    }
}

/// Every board in `design/boards`, in order.
pub const BOARDS: &[board::Listed] = &[
    board::Listed {
        name: "chats/a-plan",
        source: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/chats/a-plan.rs")),
        made: r#chats::r#a_plan::r#a_plan, // design/boards/chats/a-plan.rs holds `pub fn a_plan() -> Board`, named as its file is
    },
    board::Listed {
        name: "chats/something-went-wrong",
        source: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/chats/something-went-wrong.rs")),
        made: r#chats::r#something_went_wrong::r#something_went_wrong, // design/boards/chats/something-went-wrong.rs holds `pub fn something_went_wrong() -> Board`, named as its file is
    },
    board::Listed {
        name: "look/look",
        source: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/look/look.rs")),
        made: r#look::r#look::r#look, // design/boards/look/look.rs holds `pub fn look() -> Board`, named as its file is
    },
    board::Listed {
        name: "look/type",
        source: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/look/type.rs")),
        made: r#look::r#type::r#type, // design/boards/look/type.rs holds `pub fn type() -> Board`, named as its file is
    },
];
"#
    );
}
