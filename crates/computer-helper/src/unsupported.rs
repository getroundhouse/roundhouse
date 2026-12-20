use std::io;

use computer::{Started, write_line};
use tokio::io::{AsyncBufRead, AsyncWrite};

/// Says it can't use apps, since this platform has no driver.
pub async fn serve(_input: impl AsyncBufRead + Unpin, mut output: impl AsyncWrite + Unpin) -> io::Result<()> {
    let why = "Roundhouse uses apps only on a Mac or Windows.".to_owned();
    write_line(&mut output, &Started::Failed { why }).await
}
