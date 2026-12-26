# Telemetry in Microsoft's ONNX Runtime

Check the binaries in `Microsoft.ML.OnnxRuntime` on NuGet. The [build defaults](https://github.com/microsoft/onnxruntime/blob/fab30a46491a40f5e4c968b80e8a59acbbb91b53/docs/Privacy.md) don't tell you which telemetry provider each binary uses. The package's `.nuspec` gives the source commit.

**Creating the environment can report the process before any model loads.** In [1.32.0](https://github.com/microsoft/onnxruntime/blob/fab30a46491a40f5e4c968b80e8a59acbbb91b53/onnxruntime/core/session/environment.cc#L403) even checking whether dictation can run creates an environment. No recording is needed. The C API's `DisableTelemetryEvents` takes an environment. With `with_telemetry(false)`, Rust's `ort` calls it after creating the environment. Neither can recall a startup event.

## Linux and macOS

The Linux x64 and ARM64 libraries and the Mac ARM64 library use [1DS](https://github.com/microsoft/onnxruntime/blob/fab30a46491a40f5e4c968b80e8a59acbbb91b53/onnxruntime/core/platform/telemetry_1ds.cc). It batches events for `https://mobile.events.data.microsoft.com/OneCollector/1.0`. Setting `ORT_DISABLE_TELEMETRY=1` before loading the library prevents the uploader, event cache and device ID from being created.

- Once per process, `ProcessInfo` reports the runtime, OS, CPU, memory and host environment, including virtualization. The logger adds the process name, a session ID and a hash of a persistent device ID.
- [One percent of sessions](https://github.com/microsoft/onnxruntime/blob/fab30a46491a40f5e4c968b80e8a59acbbb91b53/onnxruntime/core/platform/telemetry_sampling.h) can report load and session timings, model and graph names, producer, opsets, graph and weight hashes, execution providers and hardware. Inference counts and durations accumulate by batch size and are reported periodically and at session destruction.
- Errors can report codes and scrubbed messages outside that sample. These events have no fields for audio or transcripts.

## Windows

Both Windows DLLs use [Event Tracing for Windows](https://github.com/microsoft/onnxruntime/blob/fab30a46491a40f5e4c968b80e8a59acbbb91b53/onnxruntime/core/platform/windows/telemetry.cc#L270) (ETW). They have the `Microsoft.ML.ONNXRuntime` provider and no 1DS collector URL. An active trace can collect process, session, model metadata, evaluation, performance and error events. Windows controls any forwarding to Microsoft under its diagnostic settings.

ETW ignores `ORT_DISABLE_TELEMETRY`. The [internal test flag](https://github.com/microsoft/onnxruntime/blob/fab30a46491a40f5e4c968b80e8a59acbbb91b53/onnxruntime/core/platform/telemetry_environment.h#L268) `ORT_RUNNING_UNIT_TESTS=1` skips registering the telemetry provider. It has no compatibility guarantee. A build with `--no_telemetry` removes the dependency on these switches.

## Checking an upgrade

- On Linux, run outside CI, which suppresses 1DS. In a container with networking disabled and DNS pointing to loopback, use `strace -f -e trace=network` through environment creation, inference and shutdown. Compare the default, the API alone and the environment switch. Allow time for batching. Check for `deviceid` and `onnxruntime.db` under the Microsoft cache.
- On Windows, trace `Microsoft.ML.ONNXRuntime` from before library load and watch outbound connections. Check that the default produces events and the switch suppresses them. A quiet network alone doesn't establish whether ETW collected anything.
