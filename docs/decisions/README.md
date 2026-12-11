# Decisions

A decision record holds one consequential choice among real alternatives—costly to reverse, shaping features or architecture, or settled after researching candidates: what was chosen, what it was chosen over, and why. A record is written once, with its date, and only its status changes afterwards: when the choice is built, or when a new record replaces it, which the old one then names.

| Record | The choice |
|---|---|
| [hub-and-workers.md](hub-and-workers.md) | A hub owns the state and workers do the work, with the same code for local and remote |
| [no-sync-engine.md](no-sync-engine.md) | Clients stay in sync through the hub's own protocol, not a sync engine |
| [session-log-not-crdt.md](session-log-not-crdt.md) | A session's history is a log that clients read by range, not a CRDT |
| [observations-are-a-kind.md](observations-are-a-kind.md) | The hub's copies of what others own are a fourth kind, sent as records are and kept in a cache file. Not built |
| [one-way-to-subscribe.md](one-way-to-subscribe.md) | A client follows everything through one kind of subscription, at one of a few fixed levels. Not built |
| [newline-delimited-json.md](newline-delimited-json.md) | The wire format is newline-delimited JSON |
| [hub-speaks-previous-version.md](hub-speaks-previous-version.md) | Only the hub speaks the previous protocol version |
| [typed-capabilities.md](typed-capabilities.md) | What an agent can do is one typed set of capabilities, which each adapter fits its agent to |
| [worker-tools-over-mcp-http.md](worker-tools-over-mcp-http.md) | The worker serves Roundhouse's tools to its agents over MCP, as HTTP on 127.0.0.1 |
| [hub-holds-agent-logins.md](hub-holds-agent-logins.md) | The hub holds each agent account's login and hands it to every launch |
| [hub-holds-tool-servers.md](hub-holds-tool-servers.md) | The hub has its own tool servers and holds their sign-ins, and agents reach them through a proxy on the worker |
| [project-tool-servers.md](project-tool-servers.md) | A tool server is one project's, or every project's. Not built in an app |
| [hub-runs-its-own-browser.md](hub-runs-its-own-browser.md) | The hub downloads and runs Chrome, and serves it to agents as the `browser` server |
| [register-where-no-client-document.md](register-where-no-client-document.md) | The hub registers Roundhouse with a service that doesn't take its client document |
| [git-credential-set-by-hub.md](git-credential-set-by-hub.md) | The hub sets the GitHub credential for every process a worker starts |
| [machine-gh-token-handed-to-hub.md](machine-gh-token-handed-to-hub.md) | While each machine's own `gh` login is the default, the hub reads GitHub with the token a worker hands it. Replaced |
| [github-identity-held-by-hub.md](github-identity-held-by-hub.md) | Agents' GitHub identity always comes from an account the hub holds, and a `gh` login on the hub's machine is one. Replaced |
| [github-on-provisioned-machines.md](github-on-provisioned-machines.md) | Roundhouse sets up GitHub only on machines it provides, and the hub has its own GitHub identity. Not built |
| [private-github-app.md](private-github-app.md) | The GitHub App agents act as is private, made under each account or organization it's for |
| [github-batched-graphql.md](github-batched-graphql.md) | The hub reads pull requests from GitHub in batched GraphQL |
| [pull-request-from-pushed-branch.md](pull-request-from-pushed-branch.md) | A workspace's pull request is found from the branch it's pushed to, with no stored link |
| [provider-adapters-over-stdio.md](provider-adapters-over-stdio.md) | A provider's adapter is a separate program that the hub runs over stdio |
| [providers-reach-their-own-machines.md](providers-reach-their-own-machines.md) | The hub runs every provider's adapter itself, and each adapter reaches its machines its own way |
| [workers-dial-the-hub.md](workers-dial-the-hub.md) | Every worker dials its hub, with a ticket the hub gives it, and no provider sits between them |
| [hubs-use-roundhouse-relays.md](hubs-use-roundhouse-relays.md) | A hub uses relays Roundhouse runs, unless its machine names others |
| [clients-dial-the-hub.md](clients-dial-the-hub.md) | Every client dials its hub over iroh, and the hub admits it by its key. Built in part |
| [silence-never-ends-a-worker.md](silence-never-ends-a-worker.md) | A worker the hub can't reach is disconnected until it dials back or is shown to be gone, and silence never ends it. Partly built |
| [remote-workspace-vm.md](remote-workspace-vm.md) | A remote workspace runs in its own VM, not a container. Not built |
| [base-image-is-an-instance.md](base-image-is-an-instance.md) | A base image is an instance, built through a worker. Not built |
| [microsandbox-adapter.md](microsandbox-adapter.md) | The microsandbox adapter embeds microsandbox's library, rather than driving `msb`, and each sandbox's worker dials the hub through a forwarded port. Built in part |
| [velopack.md](velopack.md) | Velopack packages, installs and updates the app |
| [linux-appimage.md](linux-appimage.md) | The Linux app is an AppImage |
| [publish-every-merge.md](publish-every-merge.md) | Every merge to `main` is published, as version `0.1.<commits on main>` |
| [testflight-every-four-hours.md](testflight-every-four-hours.md) | The iPhone app goes to TestFlight every four hours, when it's changed |
| [hub-runs-from-its-own-copy.md](hub-runs-from-its-own-copy.md) | A hub that a client starts runs from a copy of the daemon outside the app's install directory |
| [hub-package.md](hub-package.md) | A hub on its own machine is installed from an archive as a service, and a client updates it. Partly built |
| [hub-bundle-on-a-mac.md](hub-bundle-on-a-mac.md) | On a Mac, a release ships the daemon in one bundle, which the app's hub and a service's hub run from |
| [hub-command-on-the-path.md](hub-command-on-the-path.md) | A machine whose hub is a service keeps a copy of the build in a system folder, with `roundhouse` on the PATH |
| [hub-install-script.md](hub-install-script.md) | One line installs a hub, and its script checks the download with what each system ships with |
| [machines-fetch-their-worker.md](machines-fetch-their-worker.md) | A machine fetches its own worker from its hub's published archive, and hub archives stay published |
| [rust-nightly.md](rust-nightly.md) | Rust is a dated nightly, using nightly features where they provide a clear, significant benefit |
| [no-strong-copyleft.md](no-strong-copyleft.md) | Nothing that ships is under GPL, AGPL or LGPL |
| [tls-on-aws-lc.md](tls-on-aws-lc.md) | TLS runs on rustls with aws-lc, for its post-quantum key exchange |
| [onnxruntime-with-eigen.md](onnxruntime-with-eigen.md) | The Windows and Linux app ships Microsoft's ONNX Runtime, with the MPL-2.0 Eigen inside it |
| [windows-installs-visual-cpp-runtime.md](windows-installs-visual-cpp-runtime.md) | The Windows installer installs Microsoft's Visual C++ runtime where it's missing |
| [webm-through-libvpx.md](webm-through-libvpx.md) | The videos agents make are WebM, decoded by libvpx built from its source at a pinned commit |
| [designed-in-brilliant.md](designed-in-brilliant.md) | The product is designed in Brilliant, in files in the repo, before it's built. Replaced |
| [designed-on-boards.md](designed-on-boards.md) | The product is designed on boards, Rust files the app's own engine draws, before it's built |
| [boards-show-the-app.md](boards-show-the-app.md) | What a board shows of the app is drawn by its code, and an option that isn't decided is code in an `on_boards` module. Not built for `transcript` and `client-ui` |
| [gpui-not-web-view.md](gpui-not-web-view.md) | The desktop app is native Rust on GPUI, not a web view |
| [gpui-kit.md](gpui-kit.md) | The apps are built on gpui-kit, Longbridge's component kit for GPUI |
| [gpui-kit-copy.md](gpui-kit-copy.md) | gpui-kit and three parts of GPUI are built from copies in the repo |
| [zed-ios-backend.md](zed-ios-backend.md) | The iPhone app is GPUI throughout, on Zed's iOS backend |
| [transcript-on-gpui-kit.md](transcript-on-gpui-kit.md) | The transcript is drawn with GPUI and gpui-kit, not by our own renderer |
| [transcript-has-its-own-list.md](transcript-has-its-own-list.md) | The transcript's rows are in its own list, not GPUI's |
| [transcript-keeps-its-texts.md](transcript-keeps-its-texts.md) | The transcript draws its text from the kit's Markdown blocks and keeps the selection itself. *Unconfirmed* |
| [talk-with-the-chats-own-agent.md](talk-with-the-chats-own-agent.md) | Conversation mode talks with the chat's own agent, and a small model only says what it's doing while it can't answer. Not built |
| [dictation-model-from-our-export.md](dictation-model-from-our-export.md) | Dictation runs NVIDIA's unified model from our own export, on Core ML or ONNX Runtime. Partly built |
| [dictation-encoder-on-the-cpu.md](dictation-encoder-on-the-cpu.md) | Dictation runs its encoder on the CPU on Windows and Linux, at 8 bits. Not built |
| [phonon-speaks-replies.md](phonon-speaks-replies.md) | Replies are spoken by Gradium's Phonon, on the device. Not built |
| [interaction-mode.md](interaction-mode.md) | How the person talks with a chat's agent is its interaction mode, which every event is recorded under |
| [spoken-prompt-carries-instruction.md](spoken-prompt-carries-instruction.md) | A spoken prompt reaches the agent with how to talk, which its adapter adds. Not built |
| [pause-media-through-perl.md](pause-media-through-perl.md) | The app pauses what's playing with its own library, which `/usr/bin/perl` loads |
| [worker-holds-the-only-terminal.md](worker-holds-the-only-terminal.md) | The worker holds the only copy of a terminal, and clients show the rows it sends |
| [screens-in-lfs.md](screens-in-lfs.md) | The spec's screens are in Git LFS, so a clone holds only the versions it checks out |
| [tests-name-their-spec-rule.md](tests-name-their-spec-rule.md) | A test names the spec rule it holds with an attribute the build checks, by the rule's words in bold. Replaced |
| [spec-detail-is-in-tests.md](spec-detail-is-in-tests.md) | The spec says what a person experiences, its detail is in tests, and who decided only sets the mark. Replaced |
| [guide-is-the-product-doc.md](guide-is-the-product-doc.md) | The guide is the owner's high-level product doc, tests hold the detail, and `docs/spec/` feature prose and spec-link tooling are retired |

## Chosen, with no reason recorded

Each of these is a choice that was written down without an alternative or a reason. They're listed so they aren't lost. When someone records the reason, the choice gets a record and leaves this list.

- SQLite stores a local hub's data. A hosted hub would use Postgres, and so would a self-hosted one if it grows.
- The code is one Cargo workspace in one repo.
- Catppuccin's icons are the desktop app's file icons.
- Signing in with GitHub uses Roundhouse's OAuth App and GitHub's device flow.
