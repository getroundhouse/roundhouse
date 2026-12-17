use look::on_boards::Undecided;

pub fn chatgpt_usage() -> Undecided {
    Undecided::new(|window, cx| crate::chatgpt::usage(window, cx))
}
