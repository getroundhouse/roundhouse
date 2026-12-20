use std::time::Duration;

/// Minutes and seconds, as `0:07`, and hours before them once there are any, in whole seconds, so a video of 7.2
/// seconds is `0:07` long.
pub fn length(of: Duration) -> String {
    let seconds = of.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}
