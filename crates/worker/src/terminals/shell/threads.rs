use std::io::{Read, Write};

use protocol::terminal::TerminalExit;
use tokio::sync::{mpsc, oneshot};

use super::starting::Started;

const READ_BYTES: usize = 64 * 1024;

pub(super) fn read_output(mut reader: Box<dyn Read + Send>, output: &mpsc::Sender<Vec<u8>>) {
    let mut buffer = vec![0; READ_BYTES];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => return,
            Ok(read) => {
                if output.blocking_send(buffer[..read].to_vec()).is_err() {
                    return;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            // Linux says so once every program in the terminal has closed it.
            Err(_) => return,
        }
    }
}

pub(super) fn write_typed(mut writer: Box<dyn Write + Send>, to_type: &std::sync::mpsc::Receiver<Vec<u8>>) {
    for typed in to_type {
        if writer.write_all(&typed).and_then(|()| writer.flush()).is_err() {
            return;
        }
    }
}

pub(super) fn wait(shell: Started, exited: oneshot::Sender<TerminalExit>) {
    let _ = exited.send(shell.wait());
}
