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

**The 1.32.0 NuGet DLLs behave alike on Windows Server 2025 x64 (26100.34034) and Windows 11 ARM64 (26200.10251).** Each result below held twice on each system with C API 28 and a small multiplication model.

| Before loading the DLL | After creating the environment | Events per process |
|---|---|---|
| Default | Default | 14, including model load, session creation, evaluation and performance |
| Default | `DisableTelemetryEvents` | 3, the process details and the start and end of provider registration |
| `ORT_RUNNING_UNIT_TESTS=1` | Default or `DisableTelemetryEvents` | 0 |

None of the runtime processes made a DNS lookup or attempted a connection. The default still emitted events that Windows could collect.

## Checking an upgrade

- On Linux, run outside CI, which suppresses 1DS. In a container with networking disabled and DNS pointing to loopback, use `strace -f -e trace=network` through environment creation, inference and shutdown. Compare the default, the API alone and the environment switch. Allow time for batching. Check for `deviceid` and `onnxruntime.db` under the Microsoft cache.

**Recheck Windows on every update.** Use disposable x64 and ARM64 runners and the exact DLLs from the checked package.

1. Block outbound connections for the probe and audit Windows Filtering Platform events 5156 and 5157. Start ETW for `Microsoft.ML.ONNXRuntime` (`{3a26b1ff-7484-7484-7484-15261f42614d}`) and `Microsoft-Windows-DNS-Client` before starting the probe. Include all keywords through verbose level.
2. Run each case twice in fresh processes, testing the switch both alone and with the API. Load the DLL, create the environment and session, run inference, check the output, release the session and environment, unload the DLL and exit.
3. Count events by process ID through shutdown. Allow for delayed security log writes. Verify the monitors with a separate lookup and blocked connection before and after the series. Reject a trace with lost events or a silent default control.
4. With the switch set, require zero ONNX Runtime events, DNS lookups and connection attempts. A quiet network alone doesn't establish whether ETW collected anything.
