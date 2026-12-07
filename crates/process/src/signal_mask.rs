/// Unblocks every signal on the thread that calls it, which a thread or process it then starts inherits. A child keeps
/// its starter's blocked signals through `posix_spawn`, a fork and `exec`, none of which Rust's `Command` resets, and
/// the desktop app starts a hub from a thread that has them all blocked. Tokio only learns that a child exited from
/// `SIGCHLD`, so with that blocked the first `git` never returns.
#[cfg(unix)]
pub fn unblock_signals() {
    let mut none = std::mem::MaybeUninit::<libc::sigset_t>::uninit();
    // SAFETY: `sigemptyset` initializes the set it's given, and `pthread_sigmask` changes only this thread's mask.
    unsafe {
        libc::sigemptyset(none.as_mut_ptr());
        libc::pthread_sigmask(libc::SIG_SETMASK, none.as_ptr(), std::ptr::null_mut());
    }
}

/// Windows has no signals to block.
#[cfg(windows)]
pub fn unblock_signals() {}
