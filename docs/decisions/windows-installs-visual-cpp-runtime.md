# The Windows installer installs Microsoft's Visual C++ runtime where it's missing

**Status:** Decided.
**First recorded:** 2026-12-07, in #3428.

**Why:** the app, the hub and ONNX Runtime import Microsoft's Visual C++ runtime, and a fresh Windows doesn't have it. In Windows Sandbox, which starts as a clean Windows 11, the installer finished, but the app wouldn't open, because `VCRUNTIME140.dll` wasn't found.

**What's chosen:**
- **Velopack's Setup installs Microsoft's Visual C++ Redistributable first,** wherever the registry says it's missing. That's `vpk pack --framework vcredist143-x64`, or `vcredist143-arm64`.
- **Where it goes:** the runtime goes into `System32`, where every program finds it. That includes the hub's copy in the data folder.
- **Updates:** Windows Update patches it from then on.

## Chosen over

- **Our own copies of the runtime's DLLs beside the app,** with our programs linked statically so the hub's copy needs none.
  - Nothing would download, and nothing would ask for an administrator.
  - But [Microsoft doesn't recommend it](https://learn.microsoft.com/en-us/cpp/windows/deployment-in-visual-cpp), since only our updates would patch the copies.
  - And Microsoft's terms for them aren't an open licence, so they'd be another exception to [no-strong-copyleft.md](no-strong-copyleft.md).
- **Our programs linked statically, and nothing of Microsoft's shipped.** The app would open anywhere. But on a fresh Windows, dictation wouldn't work until someone installed the Redistributable themselves.

## What it costs

- **Installing asks for an administrator on a Windows without the runtime,** since Microsoft's installer writes to `System32`.
  - Setup also downloads that installer.
  - Someone without administrator rights can't finish installing there.
  - Everywhere else, the app still installs only for its user.
- **An update can't install it.**
  - The app updates silently, and Velopack cancels a silent update that finds a prerequisite missing.
  - So a machine that loses the runtime later stops updating until someone installs it again.
