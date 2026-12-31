use protocol::model::Seq;

use super::*;

#[test]
fn a_prompt_with_only_files_says_how_many() {
    assert_eq!(label(&PromptLine::new(Seq::new(1), " \n", 1)).as_ref(), "1 file");
    assert_eq!(label(&PromptLine::new(Seq::new(1), "", 3)).as_ref(), "3 files");
    assert_eq!(label(&PromptLine::new(Seq::new(1), "Fix it", 3)).as_ref(), "Fix it", "the text, when there is some");
}
