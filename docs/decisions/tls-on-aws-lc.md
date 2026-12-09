# TLS runs on aws-lc, for its post-quantum key exchange

**Status:** Decided, and built.
**First recorded:** 2026-12-09, in #3530.

Every TLS connection the apps make goes through rustls, with aws-lc as its crypto backend. That covers HTTPS to tool servers, to GitHub through octocrab and the app's downloads through ureq. It also covers every iroh link, between a hub and its clients and workers. aws-lc offers hybrid post-quantum key exchange first, which is X25519 with ML-KEM-768. It falls back to plain X25519 when the other end doesn't support it. Where both ends offer it, traffic recorded today can't be decrypted later with a quantum computer.

The code names aws-lc wherever it builds a TLS config, rather than taking rustls's default. The desktop and iPhone apps turn on both of rustls's backends, and rustls then has no default.

ring stays for what the code does with it directly. That's hashing, random numbers, and the signatures on updates and GitHub App tokens.

## Chosen over

- **ring,** which TLS used until then. rustls 0.23.48 deprecated its ring backend, since it has no post-quantum key exchange. It builds fastest, with no C compiler.
- **Graviola, through `rustls-graviola`.** It's written by rustls's author, in Rust and formally verified assembly, and it offers ML-KEM-768 and builds in under a second. Its README calls it very new. On x86 it needs AVX2, ADX and BMI2, which leaves out PCs from before about 2014. No crate we use has a feature for it, so it would be handed to iroh, octocrab and ureq by hand. They'd still build ring or aws-lc.
- **OpenSSL, BoringSSL or SymCrypt, as rustls backends.** OpenSSL and BoringSSL are heavier C builds than aws-lc, and BoringSSL's needs CMake. SymCrypt doesn't run on macOS.
- **Each system's own TLS.** iroh's QUIC is built on rustls, so it could only cover HTTPS.

## What it costs

- **Every app compiles aws-lc, which is C.** That crate alone took 23 seconds on a Mac busy with other builds. Its x86 assembly comes prebuilt, so it needs no nasm.
- **The apps carry two crypto libraries,** aws-lc for TLS and ring for the code's direct uses. The desktop app's copy of reqwest, from the kit, also turns on rustls's ring backend.
- **A library that takes rustls's default backend would panic at its first connection** in the desktop or iPhone app, which have none. Each library they use names its backend.
