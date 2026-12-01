/// Blocked signals carry across fork and exec, which Rust's `Command` doesn't reset, and the desktop app starts a hub
/// from a thread that has them all blocked. Tokio only learns that a child exited from `SIGCHLD`, so without it the
/// first `git` never returns.
#[cfg(unix)]
pub(crate) fn unblock() {
    let mut none = std::mem::MaybeUninit::<libc::sigset_t>::uninit();
    // SAFETY: `sigemptyset` initializes the set it's given, and this runs on the main thread before any
    // other exists, so every thread started later inherits the empty mask.
    unsafe {
        libc::sigemptyset(none.as_mut_ptr());
        libc::pthread_sigmask(libc::SIG_SETMASK, none.as_ptr(), std::ptr::null_mut());
    }
}

#[cfg(windows)]
pub(crate) fn unblock() {}
