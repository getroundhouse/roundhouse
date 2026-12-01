//! Whether the phone is on mobile data, which dictation's model, 1.2 GB, waits for Wi-Fi rather than downloads over,
//! unless the person says to, as "The composer has a microphone" in `docs/spec/mobile.md` says. On an iPhone it's what
//! iOS says of the network the app reaches the internet over. A test says it itself.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// How the phone reaches the internet, as far as what a download costs.
pub trait Network: Send + Sync {
    /// Whether what the phone reaches the internet over now costs, such as mobile data or another phone's hotspot.
    fn on_mobile_data(&self) -> bool;

    /// Hears each time that may have changed.
    fn changed(&self) -> flume::Receiver<()>;
}

/// A network that says what it's told, and tells each that hears it as that changes: the phone's own, as iOS says
/// it, or a test's.
#[derive(Clone)]
pub struct Told {
    on_mobile_data: Arc<AtomicBool>,
    hearing: Arc<parking_lot::Mutex<Vec<flume::Sender<()>>>>,
}

impl Told {
    /// One on Wi-Fi, until it's told otherwise.
    pub fn on_wifi() -> Self {
        Self::on(false)
    }

    fn on(mobile_data: bool) -> Self {
        Self { on_mobile_data: Arc::new(AtomicBool::new(mobile_data)), hearing: Arc::default() }
    }

    /// Says whether the phone is on mobile data now, and tells each that hears it, if that changed.
    pub fn set_on_mobile_data(&self, on: bool) {
        if self.on_mobile_data.swap(on, Ordering::Relaxed) != on {
            self.hearing.lock().retain(|tell| tell.send(()).is_ok());
        }
    }
}

impl Network for Told {
    fn on_mobile_data(&self) -> bool {
        self.on_mobile_data.load(Ordering::Relaxed)
    }

    fn changed(&self) -> flume::Receiver<()> {
        let (tell, told) = flume::unbounded();
        self.hearing.lock().push(tell);
        told
    }
}

/// The network the phone reaches the internet over, as iOS says it, for as long as the app runs. It counts as mobile
/// data until iOS first says, so nothing big is downloaded before it's known what it costs.
#[cfg(target_os = "ios")]
pub fn this_phones() -> Told {
    let told = Told::on(true);
    path_monitor::start(told.clone());
    told
}

/// Network.framework's path monitor, which says whether each network the phone moves to is expensive, as mobile data
/// and another phone's hotspot are.
#[cfg(target_os = "ios")]
mod path_monitor {
    use std::ffi::{c_char, c_void};

    use block2::{Block, RcBlock};

    use super::Told;

    /// An object of Network.framework's, or of Dispatch's, which the app keeps for as long as it runs.
    type Object = *mut c_void;

    #[link(name = "Network", kind = "framework")]
    unsafe extern "C" {
        fn nw_path_monitor_create() -> Object;
        fn nw_path_monitor_set_queue(monitor: Object, queue: Object);
        fn nw_path_monitor_set_update_handler(monitor: Object, handler: &Block<dyn Fn(Object)>);
        fn nw_path_monitor_start(monitor: Object);
        fn nw_path_is_expensive(path: Object) -> bool;
    }

    unsafe extern "C" {
        fn dispatch_queue_create(label: *const c_char, attributes: Object) -> Object;
    }

    /// Has `told` follow the network the phone is on, from now until the app quits. The monitor and its queue are never
    /// released, since they're needed for as long as the app runs.
    pub(super) fn start(told: Told) {
        let handler = RcBlock::new(move |path: Object| {
            // SAFETY: iOS hands the handler the path it's about, alive for the call.
            told.set_on_mobile_data(unsafe { nw_path_is_expensive(path) });
        });
        // SAFETY: each is called as Network.framework's and Dispatch's headers say: the monitor is made, given its
        // queue, which is serial with no attributes, and its handler, which it copies, before it starts.
        unsafe {
            let monitor = nw_path_monitor_create();
            let queue = dispatch_queue_create(c"roundhouse.network".as_ptr(), std::ptr::null_mut());
            nw_path_monitor_set_queue(monitor, queue);
            nw_path_monitor_set_update_handler(monitor, &handler);
            nw_path_monitor_start(monitor);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_hears_it_hears_each_change_and_nothing_when_its_the_same() {
        let network = Told::on_wifi();
        let changed = network.changed();
        network.set_on_mobile_data(false);
        assert!(changed.try_recv().is_err(), "nothing changed");
        network.set_on_mobile_data(true);
        assert!(changed.try_recv().is_ok());
        assert!(network.on_mobile_data());
    }
}
