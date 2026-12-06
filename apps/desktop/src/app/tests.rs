use super::*;

#[spec_link::spec(
    "sidebar/back-and-forward.md",
    "cmd-option-up-and-cmd-option-down-go-to-the-workspace-above-and-below-in-the-order-the-sidebar-shows"
)]
#[test]
fn stepping_wraps_around_both_ends() {
    assert_eq!(wrapped_step(0, -1, 3), 2);
    assert_eq!(wrapped_step(2, 1, 3), 0);
    assert_eq!(wrapped_step(1, 1, 3), 2);
    assert_eq!(wrapped_step(0, 1, 1), 0);
}
