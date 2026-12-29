use std::io::{self, Read as _, Write as _};
use std::net::{Ipv4Addr, TcpStream};
use std::time::Duration;

/// More than any credential, and the largest token response the hub accepts.
const LARGEST: usize = 256 * 1024;

/// The worker's answer, and the connection it came on. Blocks, waiting up to `within` for each step.
pub fn ask(handle: &str, within: Duration) -> io::Result<(Vec<u8>, TcpStream)> {
    let invalid = || io::Error::other("no worker to ask for a credential");
    let (port, key) = handle.split_once(':').ok_or_else(invalid)?;
    let port = port.parse::<u16>().map_err(|_| invalid())?;
    let key = uuid::Uuid::try_parse(key).map_err(|_| invalid())?;
    let mut stream = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), within)?;
    stream.set_read_timeout(Some(within))?;
    stream.set_write_timeout(Some(within))?;
    stream.write_all(key.as_bytes())?;
    let mut length = [0; 4];
    stream.read_exact(&mut length)?;
    let length = u32::from_be_bytes(length) as usize;
    if !(1..=LARGEST).contains(&length) {
        return Err(invalid());
    }
    let mut answer = vec![0; length];
    stream.read_exact(&mut answer)?;
    Ok((answer, stream))
}
