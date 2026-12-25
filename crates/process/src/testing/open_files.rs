/// On a Mac, the stores, runtimes and sockets of tests sharing a process under `cargo test` can together need more
/// than the 256 open files it inherits. If the system won't raise the limit, run with what it allows.
#[cfg(target_os = "macos")]
pub fn raise_open_file_limit() {
    let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: `limit` is writable for the whole call.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &raw mut limit) } != 0 {
        eprintln!("couldn't read the test process's open file limit: {}", std::io::Error::last_os_error());
        return;
    }
    let target = limit.rlim_max.min(4096);
    if limit.rlim_cur < target {
        limit.rlim_cur = target;
        // SAFETY: `limit` stays initialized and readable for the whole call.
        if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &raw const limit) } != 0 {
            eprintln!(
                "couldn't raise the test process's open file limit to {target}: {}",
                std::io::Error::last_os_error()
            );
        }
    }
}

/// Other platforms keep their usual limits for tests.
#[cfg(not(target_os = "macos"))]
pub fn raise_open_file_limit() {}
