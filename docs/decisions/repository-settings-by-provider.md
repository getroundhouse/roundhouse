# A repository says what its machines need in its own settings file, by kind of provider

**Status:** Decided, built in part: the file, its sections for providers, and `ROUNDHOUSE_PROVIDER`. No base image script runs yet, and a machine's size isn't read.
**First recorded:** 2026-12-06, on #597.

A repository says what its workspaces' machines need in `.roundhouse/settings.toml`, which it commits. The owner chose each part of this on #597, from a proposal that set out the alternatives.

- **One definition, and a section for each kind of provider that replaces only what it names.** The top of the file holds the scripts, and later a machine's size, for every provider. `[provider.<kind>]` holds the same settings for one kind, such as `microsandbox`. Each provider's base image is rebuilt only when what the file says for its kind changes.
- **Scripts are told the kind in `ROUNDHOUSE_PROVIDER`,** so a script that differs by a line needn't have a section.
- **One base image script,** which installs what the repository needs and warms its build, and runs in full for each new image.
- **Roundhouse's own file.** It takes what Conductor's settings files take and is read before them, so a repository set up for Conductor still works unchanged.
- **Scripts and agents run as the machine's ordinary user, who can `sudo` without a password,** on every provider that makes its own machines.

A kind is the name a provider's adapter gives itself, which is the same on every hub, where each hub names its providers as it likes. Whatever starts a worker tells it the kind, with `--provider`, so nothing the hub sends a worker carries it.

## Chosen over

- **A script for each provider, with nothing shared,** which repeats most of a script in each.
- **Only a script that branches on the provider.** The variable allows it, but a script can't say a machine's size, and a change to one provider's lines would rebuild every provider's image.
- **Stages, such as one script that installs and one that warms the build, each kept apart,** as Codex's cloud has a setup script and a maintenance script. Nothing yet shows the second stage saving enough to be worth two more scripts to name.
- **A Dockerfile or a devcontainer,** as Cursor and E2B take. That fits a provider that builds images in layers. Ours copy a machine that a script set up, as `base-image-is-an-instance.md` says.
- **More settings in Conductor's files,** which would put what Conductor doesn't read in files under its name.
- **Running as root,** which a sandbox could bear. Claude's command line refuses to skip its permission prompts as root, and on a provider where a person logs in too, files made as root aren't theirs.

## What it costs

- **Two sets of settings files are read,** and the order between them has to be learned: Roundhouse's before Conductor's at each place.
- **A section names a kind of provider,** so workspaces on a new kind run what the top of the file says until the repository gives that kind a section.
