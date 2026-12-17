use std::ffi::{CStr, CString, c_char, c_void};
use std::io;
use std::net::{Ipv6Addr, SocketAddr, SocketAddrV6};
use std::num::NonZeroU16;
use std::os::fd::{AsRawFd as _, RawFd};
use std::os::unix::net::UnixStream;

use tokio::sync::mpsc;

use super::DiscoveryKey;

unsafe extern "C" {
    fn rh_publish(stop: RawFd, names: *const *const c_char, count: usize, port: u16) -> i32;
    fn rh_browse(
        stop: RawFd,
        context: *const c_void,
        recognize: extern "C" fn(*const c_void, *const c_char) -> u16,
        found: extern "C" fn(*const c_void, *const [u8; 16], u16, u32),
    ) -> i32;
}

// Dropping this future shuts down the blocking operation even if Bonjour never answers.
async fn run(operation: impl FnOnce(RawFd) -> i32 + Send + 'static) -> io::Result<()> {
    let (_cancel, stop) = UnixStream::pair()?;
    let status = tokio::task::spawn_blocking(move || operation(stop.as_raw_fd())).await?;
    match status {
        0 => Ok(()),
        code => Err(io::Error::other(format!("Bonjour error {code}"))),
    }
}

pub(super) async fn advertise(port: NonZeroU16, names: Vec<String>) -> io::Result<()> {
    let names = names.into_iter().map(CString::new).collect::<Result<Vec<_>, _>>()?;
    run(move |stop| {
        let pointers = names.iter().map(|name| name.as_ptr()).collect::<Vec<_>>();
        // SAFETY: The strings and pointers live until the synchronous call returns.
        unsafe { rh_publish(stop, pointers.as_ptr(), pointers.len(), port.get()) }
    })
    .await
}

struct Browser {
    key: DiscoveryKey,
    answers: mpsc::Sender<SocketAddr>,
}

/// Run only for a requested, paired hub. Dropping the receiver cancels the browse.
/// A denied or failed search ends the stream and leaves iroh's other routes available.
pub fn browse(key: DiscoveryKey) -> Option<mpsc::Receiver<SocketAddr>> {
    let runtime = tokio::runtime::Handle::try_current().ok()?;
    let (answers, receiver) = mpsc::channel(8);
    let browser = Browser { key, answers: answers.clone() };
    runtime.spawn(async move {
        let search = run(move |stop| {
            // SAFETY: All callbacks run synchronously inside rh_browse, with this live browser.
            unsafe { rh_browse(stop, std::ptr::from_ref(&browser).cast(), recognize, found) }
        });
        tokio::select! {
            () = answers.closed() => (),
            _ = search => (),
        }
    });
    Some(receiver)
}

extern "C" fn recognize(context: *const c_void, name: *const c_char) -> u16 {
    // SAFETY: rh_browse passes back its live Browser and Bonjour's NUL-terminated service name.
    let (browser, name) = unsafe { (&*context.cast::<Browser>(), CStr::from_ptr(name)) };
    browser.key.recognize(name.to_bytes()).map_or(0, NonZeroU16::get)
}

extern "C" fn found(context: *const c_void, address: *const [u8; 16], port: u16, scope: u32) {
    // SAFETY: The synchronous callback borrows the Browser and a complete 16-byte IP address.
    let (browser, ip) = unsafe { (&*context.cast::<Browser>(), Ipv6Addr::from(*address)) };
    let address = match ip.to_ipv4_mapped() {
        Some(ip) => SocketAddr::from((ip, port)),
        None => SocketAddr::V6(SocketAddrV6::new(ip, port, 0, scope)),
    };
    let _ = browser.answers.try_send(address);
}
