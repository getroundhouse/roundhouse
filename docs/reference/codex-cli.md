# Codex CLI

How `codex app-server` behaves on the wire, for an adapter that drives it. Codex calls a conversation a **thread**, and a request to its model can be one of several within a **turn**.

Unless a section names another version, the observations here are from Codex 0.169.0 on an Apple silicon Mac running macOS 27.2. Scripted trials used a local stand-in for the Responses API. Real-model trials used `gpt-6-luna`, at `low` effort, under the machine's ChatGPT sign-in. A row says when only the scripted model was used. Generated schemas describe fields. They don't establish notification order or what a running process does.

## Driving it

Run `codex app-server --stdio`. Both directions are newline-delimited JSON. A request has `id`, `method` and `params`; a response has the same `id` and either `result` or `error`. Notifications have no `id`. The `jsonrpc` member is omitted. Server requests, such as asking for approval, have their own IDs, which can overlap the client's: a server request with ID `0` isn't a reply to a client request with ID `0`.

Start with these two messages, waiting for the first reply before sending the second:

```json
{"id":1,"method":"initialize","params":{"clientInfo":{"name":"roundhouse_probe","version":"0.1.0"},"capabilities":{"experimentalApi":true}}}
{"method":"initialized","params":{}}
```

`initialize` reports the CLI version in `userAgent`, the Codex home and the platform. With experimental APIs enabled, plan collaboration mode and user-input requests are available. These trials used that setting throughout; the same operations without it weren't tried.

A thread and a turn are separate requests. `/scratch/work` below stands for an empty scratch git repository outside every checkout:

```json
{"id":2,"method":"thread/start","params":{"cwd":"/scratch/work","model":"gpt-6-luna","approvalPolicy":"never","sandbox":"danger-full-access","experimentalRawEvents":false,"config":{"features.memories":false,"features.goals":false,"model_reasoning_effort":"low"}}}
{"id":3,"method":"turn/start","params":{"threadId":"THREAD","model":"gpt-6-luna","effort":"low","input":[{"type":"text","text":"Run exactly `echo hello-from-$((6*7))`, then say what it printed."}]}}
```

The start reply gives the thread ID and effective model, effort, sandbox and approval policy. `turn/start` gives the turn ID and `status: inProgress`; accepting the request isn't the end of the turn. The IDs in these examples stand for those replies, not IDs the client invents.

The CLI can generate its own schema, including experimental fields:

```sh
codex app-server generate-json-schema --experimental --out /tmp/codex-schema
```

Generate it from the CLI being qualified: fields and defaults can change between versions. In this version, `thread/start.sandbox` is a string such as `danger-full-access`, while `turn/start.sandboxPolicy` is an object such as `{"type":"dangerFullAccess"}`.

## Files in a prompt

On Codex 0.177.1, `turn/start` and `turn/steer` each take an array of `UserInput` items in `input`. Neither schema, even with experimental fields, has a general file item. A `localImage` gives the model an image. A text item naming a file gives the model just those words. Adding a `mention` with the file's absolute path, relative path or file URI left the contents out too.

Roundhouse puts a short text file in a separate `text` item before the question. Codex passed the contents to the scripted model once, including on a steer with only a file. The completed `userMessage` echoes the input, so the adapter leaves that raw line out of the log when a prompt can include a text file's contents.

On an upgrade, check `UserInput` in the generated `v2/TurnStartParams.json` and `v2/TurnSteerParams.json`. To check what a new file item does, give it a file with a unique word and look for the word in the first model request, before any tool runs.

## A turn's output

| What | Observed behavior | What an adapter needs to account for |
|---|---|---|
| Starting | A fresh thread brought `thread/started`. A turn brought `thread/status/changed` to active, `turn/started`, then `item/started` and `item/completed` for the user's message. The turn reply preceded those turn notifications in the trials | Match replies by request ID, and events by their thread, turn and item IDs. Other notifications can arrive between them |
| Answering | An assistant answer brought `item/started` for an `agentMessage`, `item/agentMessage/delta` fragments, then `item/completed` with the full text. The real model split its short reply across several deltas | Accumulate deltas for the live display; the completed item's text is the full answer, not another fragment |
| Commands | The scripted and real `echo` commands brought a `commandExecution` item with `command`, `cwd`, `commandActions`, `processId` and status. Its completed item held `aggregatedOutput: "hello-from-42\n"`, `exitCode: 0` and `status: completed` | The command's result is distinct from what the assistant later says it printed |
| Reading a file | A scripted `cat README.md` was a `commandExecution`; its `commandActions` described a read, naming the file and its path | The CLI classifies some shell actions, but leaves out what a command does beyond them, as the next row says, so its classification can't say what a command does. The adapter reads the command itself |
| What a command does | Read from the command parser of Codex 0.169.0, `codex-rs/shell-command/src/parse_command.rs`, not seen in a recorded message. It reads a command to sum up what the agent explored, and types only a script of plain words, quotes, `\|`, `&&`, `\|\|`, `;` and new lines, reading anything else as `unknown`. It drops what it takes for formatting after a pipe or between commands, among them `head`, `sort`, `tee`, `awk` and `xargs` running anything but an in-place edit, such as `xargs rm`. A read through `\| sed -n` is given the whole script as its `command`, whatever else was dropped. It types some programs by what they're given, whatever else they do: `awk` given a file, and `sed -n` given a range whatever other scripts and flags it's given, as a `read`, `head -n`, `tail -n` and `nl` given several files as a `read` of the first, and `nl` given a value it doesn't know a flag takes, as in `nl -n ln a.rs`, as a `read` of that value, `find` with `-name` and `fd` as a `search`, and other `find`s and `fd`s, and some `python -c` scripts, as `listFiles` | Don't take Codex's reading for what a command does. The adapter reads the command's own words, inside the `sh`, `bash` or `zsh -c` Codex runs it with, as `agents::command_parts` says, and says it only reads, lists or searches where it's one program that does nothing else, of one file or place it names: `cat a.rs`, `sed -n '1,40p' a.rs`, `rg -n 'fn main' src` or `ls src`. Anything else, such as a pipe into another program, a list of commands, a glob, a redirect or a flag that runs another program, is `Other`, so the parts never say a command does less than it does |
| Looking at an image and making one | Read from Codex 0.169.0's source, `codex-rs/core/src/tools/handlers/view_image.rs`, `codex-rs/ext/image-generation/src/tool.rs` and `codex-rs/app-server/src/extensions.rs`, and from its generated schema, not seen in a recorded message. A look is an `imageView` item with only an `id` and the image's full `path`, started and completed at once after Codex has read the image, so a look that failed sends no item. Making one is an `imageGeneration` item, started with `status: in_progress` and nothing more, then completed with `completed` or `failed`, the prompt in `revisedPrompt`, the images it was made from in `inputImages`, a usage limit in `failure`, and in `savedPath` where it saved the image: a `generated_images` folder in Codex's home, which moves only with the home itself, its login and threads with it. The app server leaves every image's bytes out of what it sends | The adapter reads each image from its file and keeps it as an attachment of the session, if its bytes are an image of no more than 32 MB, and otherwise says why it didn't. A made image's call has no prompt, since Codex says it only once it's done, and what came back has it. The images it was made from aren't recorded, for the same reason |
| Waiting, searching the web, and compacting | Read from one hub's own logs. A `sleep` item says its `durationMs` as it starts, and completes once it has waited. A `webSearch` item starts with an empty `query`, a null `action` and null `results`, and only its completed item says what it did: an `action` of `type` `search`, with its `query`, `openPage`, with the `url`, `findInPage`, with a `pattern` and a `url` that's null when it's the page opened last, or `other`, with `results` of `text_result`s, each with a `title`, `url` and `snippet`. A `contextCompaction` item has only `startedAtMs` and `completedAtMs`, and its completion's `contentTokenCount` was null. `thread/settings/updated` came as a thread started, with the model, effort, approval policy, sandbox and collaboration mode. `item/commandExecution/terminalInteraction` came while Codex waited on a running command, with its `stdin` empty in all but one of 152 | A wait is a `Sleep` call. A web search's start is held, and its call is recorded once it completes, as a `WebSearch`, a `Fetch` or a `FindInPage`, with an empty URL for the page opened last, or as any other tool's, with the line that started it, and what came back is its pages (or empty `CallOutput::Words` when `results` is null, so omitted results aren't mistaken for zero matches). The agent's own compaction is `AgentCompacting` then `AgentCompacted`, started by the agent, with how long it took. A subagent's is kept as a line the adapter doesn't understand, as Claude's adapter keeps a subagent's. The settings update and a wait that writes nothing are dropped: the adapter sets the settings with each turn, and the finished command says the rest |
| Finishing | `turn/completed` held `status: completed` for success, `interrupted` after an interrupt and `failed` after a model error. The thread could become idle before this notification | A thread's idle status isn't a turn outcome |
| What a completed turn holds | A successful command turn's `turn/completed.turn.items` contained the final assistant message, with `itemsView: summary`, and omitted the command and user message. A plan turn's items were empty, with `itemsView: notLoaded` | Build the transcript from item notifications. A turn summary isn't a replay of its items |
| Model failures | A scripted HTTP 500, with provider retries disabled, produced `error` with `willRetry: false` and `codexErrorInfo: internalServerError`, then `turn/completed` with `status: failed`. The app-server stayed alive | A failed turn isn't necessarily a dead process. Retry behavior with the CLI's defaults wasn't qualified |
| Retrying a request | On 0.177.1 with a scripted model and one stream retry, closing the stream after `response.created` brought `error` with `willRetry: true` and `Reconnecting... 1/1`. The next stream answered and the turn succeeded. Two HTTP 500 responses brought a retry, then `error` with `willRetry: false` and `internalServerError`. The failed `turn/completed` repeated the error | The retry is live. Only the message gave the count. The adapter uses the turn's error, falling back to the notification on the same thread and turn. The failed request says why once |
| HTTP errors | On 0.177.1 with the same retry settings, scripted 401, 403 and 503 responses gave `httpConnectionFailed` after a retry. A 429 gave `responseTooManyFailedAttempts` with no retry reported. Each had `httpStatusCode`. A 400 with an `invalid_request_error` body gave `other` and the whole JSON body as the message | The adapter reads the status on connection errors and the provider's message from that refusal |
| Bad Request without an error type | On 0.177.4 on Linux, a scripted HTTP 400 after a command gave `codexErrorInfo: other` and the whole response body in both `error` and `turn/completed`. The body had `status: 400`, `error.message: "Bad Request"` and null `type`, `code` and `param` | The status identifies a refusal even when the service gives no reason |
| Credential command failures | On 0.177.1 a scripted 401 made Codex run the credential command again. When it exited with status 1, both `error` and `turn/completed` reported `codexErrorInfo: other`. The message began with `provider auth command` and included the path, exit status and stderr | The helper writes only a failure code to stderr. The adapter reads that code to explain how to recover. On a new turn, Codex sent the previous token again. After another 401 it ran the command again and finished the turn with the replacement token |
| Usage | Both paths emitted `thread/tokenUsage/updated` and `account/rateLimits/updated` around model responses. Real trials also brought account and MCP-startup notifications | These aren't assistant text or turn boundaries. The interpretation of limits and context windows wasn't qualified |

### Code Mode and commands

`item/commandExecution/outputDelta` carries transient fragments of a command's output. Roundhouse records the completed item's aggregate output rather than each fragment as an untranslated event. It doesn't use `item/reasoning/summaryPartAdded` either, since the finished reasoning item says it whole, or `thread/readState/changed`, `remoteControl/status/changed` and `turn/moderationMetadata`, which say what Codex's own interfaces read. "Notifications it doesn't use" below says how it asks Codex not to send them. Other, unrecognized notifications still keep their raw lines for later normalization.

`thread/tokenUsage/updated` says what the thread's newest request held, under `last`, and its running total, under `total`. How full the context is is `last.totalTokens` of `modelContextWindow`, as Codex's own interface counts it. The window is the configuration's, which can be smaller than the model's, and the notification doesn't say which. A subagent's thread sends its own `thread/tokenUsage/updated`, which its record keeps. `account/rateLimits/updated` names the account's limit on every model as `codex`, with a window of 10,080 minutes seen, and can leave out what hasn't changed. The adapter sends the limits it names to the hub as a report, `Report::AccountLimits`, outside the log.

`warning` carries a message for the person, which Roundhouse shows as a notice. Codex warns in every thread of an under-development feature it's running with, such as `default_mode_request_user_input`, which Roundhouse turns on, so it's launched with `suppress_unstable_features_warning=true`. `mcpServer/startupStatus/updated` says a server is `starting`, `ready`, `failed` or `cancelled`, which the adapter reports, as "What it says of them" below says, and records as no event, since its `error` can hold secrets. A log from an older build has a notice for each failure.

Code Mode runs `codex-code-mode-host` beside `codex`. On macOS, a sandbox that allowed reads of just the CLI left it unable to find the host. Allowing reads of the release directory let commands run.

On ARM64 Linux, both [Codex 0.177.4 archives](https://github.com/openai/codex/releases/tag/rust-v0.177.4) listed 12 models without a login. In separate Debian 12 containers with no external network, the [scripted model](#the-scripted-api) asked each to run `echo probe-$((6*7))` with full access. Both turns ended with `status: completed`.

- **`codex-aarch64-unknown-linux-musl.tar.gz` contains only the CLI.** The tool reported a missing `codex-code-mode-host`. No `commandExecution` item arrived.
- **`codex-package-aarch64-unknown-linux-musl.tar.gz` includes the host.** With the package layout intact, the command's completed item held `probe-42` and exit code 0.

The scripted model invoked `functions.exec` as a Responses API `custom_tool_call`, with JavaScript calling `tools.exec_command`. App-server exposed the nested shell operation as `commandExecution`. The model's tool definitions were in an `additional_tools` input item, not a top-level `tools` array. The scripted API must accept the request the CLI actually sends.

An `exec_command` can yield a session while its command keeps running. Its `processId` on the app-server item is a tool-session identifier: the command's own `$$` was recorded separately to check whether the OS process survived an interrupt.

**A command can run before its item is reported.** In a scripted trial, a command wrote a marker and waited, and the client interrupted as soon as the marker existed. The process was stopped, but no `commandExecution` item had arrived. Waiting for a command's marker therefore doesn't guarantee the transcript already contains its call. When the tool yielded first, the start item arrived; the interruption behavior below was different too.

### Reasoning summaries

Sol and Astra's model metadata in Codex 0.169.0 defaults `default_reasoning_summary` to `none`. With that effective setting, completed reasoning items can have empty `summary` and `content` arrays; an encrypted reasoning item in the native history supplies no display text. The adapter requests `model_reasoning_summary: "auto"` in the thread configuration and `summary: "auto"` on each new root turn. This requests whatever summary the model makes available; it does not guarantee every reasoning item contains one. Title-generation threads keep summaries off.

App-server's reasoning item has separate `summary` and `content` fields; their presence in the schema does not guarantee readable raw reasoning. Roundhouse turns `summary` and `item/reasoning/summaryTextDelta` into thinking text. It does not deserialize `content` into the transcript and ignores `item/reasoning/textDelta`, so readable raw reasoning would not appear even if a model supplied it.

Summary entries can contain Markdown, including entries consisting only of a bold title. The adapter preserves that text and joins a completed item's entries with blank lines. The transcript renders thinking as Markdown in muted text, with bold emphasis at the surrounding text's regular weight, so these titles stay as quiet as other progress notes.

#### Controls and limits

Codex accepts `auto`, `concise`, `detailed` and `none` for `model_reasoning_summary` and a turn's `summary`. OpenAI's [reasoning guide](https://developers.openai.com/api/docs/guides/reasoning#reasoning-summaries) describes `auto` as requesting the most detailed summarizer available for the model, usually equivalent to `detailed`, and says raw reasoning tokens are not exposed. This documents the public API's contract; it does not establish how much summary prose the ChatGPT sign-in route returns. The [CLI's request builder](https://github.com/openai/codex/blob/rust-v0.169.0/codex-rs/core/src/client.rs) passes the requested summary mode to a provider and model that support it; it does not enforce a minimum amount of summary text. Roundhouse explicitly requests `auto` at both thread and turn start, so changing only the person's `model_reasoning_summary` in `config.toml` does not change that request.

`show_raw_agent_reasoning = true` controls displaying raw reasoning that a provider already emits; it does not request or decrypt hidden reasoning. The [Codex configuration guide](https://learn.chatgpt.com/docs/config-file/config-advanced#hide-or-surface-reasoning-events) makes its effect conditional on the model emitting that content. Reasoning effort controls how much the model reasons, and `model_verbosity` controls answer detail; neither is a control for revealing raw reasoning.

### Subagent threads

**A resumed thread can list a tool Codex has disabled.** With a scripted model on Codex 0.178.0, setting both `agents.enabled` and `features.multi_agent_v2` to `false` in `thread/start.config` removed `spawn_agent` from the request. With [V2 enabled](https://github.com/openai/codex/blob/rust-v0.178.0/codex-rs/core/src/config/mod.rs#L1889-L1905), setting just `agents.enabled` or just `features.multi_agent` to `false` left it listed.

Disabling subagents only on `thread/resume` left the old `additional_tools` item in the request. The next request kept the original developer instructions and omitted the guidance added to `developerInstructions` on resume. A deliberately malformed `spawn_agent` call returned “unsupported call” where the same call with subagents enabled gave an argument error. The scripted model then finished the turn.

Codex 0.169.0 multiplexes subagent notifications over the parent's app-server connection. `threadId` identifies the conversation, and `turnId`, or `turn.id` on a turn notification, identifies an invocation. Child turn starts and completions must not change the root turn, consume its queued native user-message echoes, or settle its calls and requests.

A `subAgentActivity` item of kind `started` identifies the spawn call, child thread, task path, resolved model and effort. Its start and completion notifications describe the same spawn operation; neither completion means the child finished. These activity items do not provide the delegated prompt. The observed child work followed the activity and included commands, reasoning and replies on its own thread. `collabAgentToolCall` items separately describe operations such as waiting for agents.

The adapter names each child's subagent by its thread, which is one subagent however many turns it takes, and gives the thread's output that subagent as `parent_tool_use_id`. The spawn call is the call that started it. A child turn's completion supplies its outcome and its last assistant message its report, and only the completion of the turn the child is taking ends it, so a late one for an earlier turn can't end a follow-up. Only the first completion answers the spawn call, and a follow-up's report is its record's. Activity kinds `interacted`, `interrupted` and `completed` do not identify a child turn, so they cannot close a newer invocation on the same thread. A new child turn after one that ended starts the same subagent again, under the spawn call, and late notifications of earlier turns stay with it. A collaboration call names each subagent it's for by its thread, so it's typed for a thread the adapter didn't hear start, such as before it started again, but not for the root's own thread. An unassociated foreign thread is retained as untranslated data, named by its thread, without affecting the root. Root cancellation settles root work only; it does not establish that a child stopped. Live children remain in the background-task list until their native turns end or the process exits.

## Steering and interruption

**Wait for `turn/started` before interrupting.** Codex 0.178.0 can return a turn ID before it [accepts an interrupt for that ID](https://github.com/openai/codex/blob/rust-v0.178.0/codex-rs/app-server/src/request_processors/turn_processor.rs#L1755-L1796). With a scripted model, `turn/interrupt` sent as soon as `turn/start` replied failed with `-32600`, `no active turn to interrupt`. The turn then started and reached the model. Sending the same request on `turn/started` ended the turn as `interrupted`.

**A steer can erase an answer in progress.** With a scripted HTTP model on Codex 0.178.0, `item/started` named the `agentMessage` phase before the first `item/agentMessage/delta`. The phase was `final_answer`, `partial_answer`, `commentary` or null when the model omitted it.

In all four cases, sending `turn/steer` after the first delta brought a completed `userMessage` and a new `agentMessage`. The first message never got `item/completed`. Its text was absent from the next model request, even though the turn succeeded. A second `turn/start` during a `final_answer` did the same. Codex's [WebSocket test](https://github.com/openai/codex/blob/rust-v0.178.0/codex-rs/core/tests/suite/pending_input.rs#L1771-L1782) expects a steer to interrupt with `discard_partial_items`.

**A steer interrupts a model request and continues the turn.** Codex 0.178.0 enables [`instant_interrupt`](https://github.com/openai/codex/blob/rust-v0.178.0/codex-rs/features/src/lib.rs#L1551-L1556) by default. The schema offers no switch per steer. In [Codex's tests](https://github.com/openai/codex/blob/rust-v0.178.0/codex-rs/core/tests/suite/pending_input.rs#L2211-L2304), a steer makes Code Mode's `exec` or `wait` return early with the running cell's ID. The cell keeps running and a later `wait` gets its result.

The app-server treats [every `turn/steer` as user input](https://github.com/openai/codex/blob/rust-v0.178.0/codex-rs/app-server/src/request_processors/turn_processor.rs#L1344-L1355), including a Roundhouse follow update. Codex's internal [queue-only mail from a subagent](https://github.com/openai/codex/blob/rust-v0.178.0/codex-rs/core/tests/suite/pending_input.rs#L1501-L1564) can wait until the next turn after a final answer.

**Codex can finish the answer first.** With the same scripted model, three ways of delivering the prompt kept the full answer in the next request.

- **Disable interruption for the thread.** With `features.instant_interrupt=false` in `thread/start.config`, Codex accepted the steer immediately and finished the answer before echoing the prompt. Both answers belonged to one turn. In the Code Mode test, `exec` waited for the tool to return with this setting.
- **Queue in Codex.** The experimental `thread/queue/add` started a second turn automatically after the first succeeded. When the client interrupted the first turn instead, the prompt stayed queued even after restarting app-server and resuming the thread.
- **Wait in the hub.** Sending `turn/start` after `turn/completed` gave each answer a separate turn. While the main thread streams a `final_answer`, the adapter returns `AfterTheTurn` so the hub sends the prompt then. Stop can drop the unread steer.

**A retry can also leave a message unfinished.** On Codex 0.177.4, closing the response stream after the first delta with one retry enabled produced `error` with `willRetry: true`. Only the second message completed. The adapter ends unfinished live messages on the affected thread when Codex echoes a steer or announces a retry.

| What | Observed behavior | What an adapter needs to account for |
|---|---|---|
| Steering | While a scripted command waited, `turn/steer` with the active `expectedTurnId` accepted more input and returned that turn ID. The added user message reached the model after the command. A wrong ID returned JSON-RPC error `-32600`, and that rejected text never reached the model | An acknowledgement means the input was accepted, not that a new turn started. Keep its association with the prompt Roundhouse recorded |
| Starting while active | A second `turn/start` during that same wait accepted its input into the existing turn and returned the same turn ID. Only one `turn/started` was emitted | Sending another start isn't how to hold a prompt for a later turn; the hub's queue has to keep it until then |
| Interrupting | `turn/interrupt`, with `threadId` and `turnId`, replied with `{}`. The turn then completed with `status: interrupted`, and the same process accepted another turn. Seen with the scripted and real models | The reply acknowledges the request. Use the turn outcome to record that the turn ended |
| A yielded command | With both models, interrupting after `exec_command` yielded a running shell session ended the turn but left its `sleep` process alive. With the scripted model it survived through a subsequent successful turn. No completed item arrived for the command before the app-server was stopped. Closing the app-server stopped the child | Ending a turn doesn't prove its commands stopped. An adapter cannot claim that guarantee on the strength of `turn/interrupt` alone |
| Cleaning terminals | After the scripted interrupt, `thread/backgroundTerminals/list` named the surviving command by its `processId`. `thread/backgroundTerminals/clean` stopped it; a second list was empty, its OS process was gone, and the same app-server completed the next prompt. The command's completed item arrived after the cleanup reply | Wait for terminal cleanup as well as the interrupted turn before reporting cancellation. The schema also offers `thread/backgroundTerminals/terminate` for one terminal; these observations don't qualify stopping subagents |
| An open approval | Interrupting a scripted turn while a command approval was unanswered prevented the command from running. `turn/completed` reported `interrupted`; `serverRequest/resolved` arrived after it. The command had a start item and no completed item | The adapter needs to settle open requests and calls when a turn ends, without waiting indefinitely for individual completion notifications |

For the yielded-command checks, the shell wrote its OS PID and a start marker before waiting. Its existence was checked after the interrupted outcome, while app-server stayed open, and again after app-server closed. These were foreground shell commands exposed as tool sessions, not detached daemons. Other ways of starting child processes weren't checked.

## Adding history before a turn

On Codex 0.178.0, `thread/inject_items` took a `threadId` and an ordered `items` array immediately after `thread/start`, with experimental APIs off. It returned `{}` without starting a turn. The items were Responses API messages with `input_text` for the user and `output_text` for the assistant. A second trial included a `function_call` and a `function_call_output` with the same `call_id` between those messages.

The scripted model received the items in order, ahead of the new prompt, with their roles intact. After that turn, a fresh app-server resumed the thread by ID and sent the same history with the next prompt.

**Injected items can reach the model without appearing in the turns a client reads.** On 0.178.0, a scripted provider received 75 injected user messages, 75 replies and a function call with its result. All 173 KiB of text and result arrived in full, including a 16 KiB message and an 8 KiB result. A new app-server resuming by ID sent them again. This establishes no model limit.

After `thread/compact/start` with that provider, the next request on resume carried the scripted summary and 72 of the injected user messages in full. It omitted the injected replies and tool pair. A fork sent the same summary and retained messages. The compaction notification, `thread/read` with turns, `thread/turns/list` with full items, `thread/items/list` and `thread/timeline/list` all omitted the summary. The only turns listed were those started after injection.

In a text-only comparison, the scripted endpoint received the same instructions, tool definitions, message roles and text in the same order for an uninterrupted thread and a reconstructed one. The injected assistant message omitted the original's `status` and empty `annotations`. Item IDs, client metadata and the prompt cache key also differed.

In live trials at Low effort, `gpt-6-luna` accepted a short exchange from Haiku, including a file read translated into a function call and its result. Luna used a value from that result in code after the file was removed. Luna sometimes omitted requested values even in an uninterrupted thread, including one in the current prompt. In a separate trial, resuming Luna's original thread and injecting just the exchange it missed let it use a decision Haiku made in the interim.

## Resume and shutdown

| What | Observed behavior | What an adapter needs to account for |
|---|---|---|
| Resuming | After stdin was closed and the first app-server exited, a new process using the same Codex home accepted `thread/resume` with the original thread ID. The scripted model's next request included the earlier conversation. Luna remembered a word supplied before the restart | Persist the CLI's thread ID, and keep its Codex home on the worker's machine. A new app-server process doesn't mean a new conversation |
| Resuming after a refusal | On 0.177.4 on Linux, two successive HTTP 400 responses each left the thread in `systemError`. A new process resumed the thread as `idle` with no goal. In trials with and without a restart, Codex sent the next prompt with both earlier prompts and the command output. Both turns succeeded when the scripted model accepted the request | Resuming alone sent no model request. The service can still see what it refused before |
| Resumed history | `thread/resume` with `excludeTurns: false` returned the previous turn and its full items inside `result.thread.turns`. It also emitted a deprecation notice because the thread used paginated history. It didn't replay the previous messages as `item/started` or `item/completed` notifications | Don't append the returned history as if the agent had just said it again. `excludeTurns: true` successfully resumed the real thread without that full-history response |
| Pagination | The resumed thread reported `historyMode: paginated`. The generated schema offers `thread/turns/list`, `thread/items/list` and an initial turns page on resume | Prefer explicit history fetching when it is needed. Pagination itself wasn't exercised |
| Closing stdin | Closing stdin while idle exited with code 0. Closing it during a scripted running command also exited with code 0, stopped the child, and sent no `turn/completed` | EOF is process shutdown, not a successful turn. Drain output and distinguish requested shutdown from a spontaneous exit |
| Sending SIGTERM | Sending SIGTERM to the scripted app-server's process group during a running command exited with code 0, stopped the child, and sent no `turn/completed` | An exit code of zero doesn't establish that an in-flight turn succeeded. Signalling only the app-server PID, rather than its group, wasn't checked |

Use ephemeral threads for real command and plan probes. A resume probe needs a durable thread; `thread/delete` can remove that probe's thread afterwards. No real-model wire capture belongs in the repo: initialization, accounts, tool configuration and usage can identify the machine or person.

## Approvals and planning

### Command approvals and questions

The command-approval trials used a scripted model, `approvalPolicy: on-request`, `approvalsReviewer: user` and `sandbox: read-only`. The script requested an escalated command that would only create a marker in its scratch repository.

- Before running it, app-server sent `item/started` for a `commandExecution`, then the server request `item/commandExecution/requestApproval`. Its parameters named the thread, turn and item, the command and working directory, the reason and `availableDecisions`.
- Replying with `{"id":0,"result":{"decision":"accept"}}` ran the command and made its marker. The response uses the server request's ID, not the item ID.
- Replying with `decline` didn't make the marker, completed the command item with `status: declined`, and let the model answer. This value was accepted even though the request's advertised choices were `accept`, a rule amendment and `cancel`; a UI should use the choices the request actually offers.
- Replying with `cancel` didn't make the marker either, completed the command item with `status: declined`, and ended the turn with `status: interrupted`, without another model answer.
- A normal reply brought `serverRequest/resolved` as well as a change in the thread's waiting status. An interrupt can put that resolution after the turn's completion, as described above.

In plan mode, a scripted direct call to `functions.request_user_input` brought `item/tool/requestUserInput`, with `isBlocking: true`, question IDs and options. The reply shape was:

```json
{"id":0,"result":{"answers":{"choice":{"answers":["Blue"]}}}}
```

That answer reached the model, which continued in the same turn. This tool was a direct Responses API `function_call` in namespace `functions`; it wasn't callable as `tools.request_user_input` inside Code Mode. Asynchronous questions, free-text answers and secret inputs weren't qualified.

### A plan isn't an approval request

Set plan mode on `turn/start` with:

```json
{"collaborationMode":{"mode":"plan","settings":{"model":"gpt-6-luna","reasoning_effort":"low","developer_instructions":null}}}
```

The collaboration mode carries its own model and effort. The schema says they take precedence over the turn's separate fields, so set them explicitly too. `null` developer instructions selects the mode's built-in instructions.

**A `turn/start`'s settings outlast its turn.** Read in 0.180.0 and not tried. Its [schema](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/app-server-protocol/src/protocol/v2/turn.rs#L274) applies the model, effort and service tier to "this turn and subsequent turns". Codex [checks them before applying any](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/session/turn_input.rs#L117), so a refused start changes nothing. If the thread is already in a turn, `turn/start` steers it, and [that turn keeps its settings](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/session/turn_input.rs#L269) while later ones get the new ones. The reply doesn't say which happened.

**Codex records a turn's prompt before it asks the model anything.** Read in 0.180.0 and not tried. It [records the prompt](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/session/turn.rs#L463), which sends it back as a `userMessage` item with its `clientId`, before the turn's [first request for an answer](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/session/turn.rs#L718). So a turn that answers or is rerouted before that item or the reply to `turn/start` isn't the prompt's. Only a compaction as the turn begins comes earlier. The adapter shows and counts a turn with the settings it last knew Codex had until one of the two comes.

Both the scripted model's `<proposed_plan>…</proposed_plan>` answer and Luna's real plan produced a typed `plan` item: `item/started`, `item/plan/delta` fragments, then `item/completed` with the plan's text and without the tags. The turn completed successfully. There was no approval server request, and no plan or README file was made in the scratch repository.

To implement the real plan, the client sent a new `turn/start` with `collaborationMode.mode: default`, the same Luna model and low effort, and a prompt approving the plan. Luna then created the requested README. Codex reported two completed turns, one for planning and one for implementation. Codex has no pending approval request to answer after the plan turn.

**Roundhouse saves the submitted plan.** The [adapter](../../crates/agents/src/codex/plans.rs) writes the main thread’s completed `plan` item when a turn in plan mode succeeds. It replaces `.context/plans/codex-<chat-id>.md` in the worktree before asking for approval. This keeps the Codex sandbox read-only during planning. A missing or empty plan leaves an ordinary reply alone. A failed write ends the turn with an error.

The approval carries the relative path and the submitted text, so an earlier approval still shows its own plan after a revision. On approval, the next `turn/start` names that file. A [scripted trial](../../crates/agents/tests/fixtures/codex/plan_approved.scripted.jsonl) on 0.177.4 exercised both turns.

## The scripted API

Codex can be pointed at a stand-in. The tested provider settings were:

```toml
model = "gpt-6-luna"
model_reasoning_effort = "low"
model_provider = "scripted"

[model_providers.scripted]
name = "Scripted model"
base_url = "http://127.0.0.1:PORT/v1"
wire_api = "responses"
requires_openai_auth = false
supports_websockets = false
request_max_retries = 0
stream_max_retries = 0
```

The stand-in needed no real key or sign-in. It answered HTTP POSTs with `text/event-stream`: a `response.created`, `response.output_item.added` and `response.output_item.done` for each item, text deltas for a message, then `response.completed` containing the response ID, output items and usage. A tool call caused another model request carrying its output. This was enough to run real CLI commands, steer, resume, ask questions and exercise approval and error paths. The HTTP-only provider had received no request when `thread/start` returned in the read-file trial; this doesn't establish that starting a thread on a real provider is free of model traffic.

These trials predate the [current scripted agent contract tests](agent-contract-tests.md).

- Start the CLI with an allowlisted environment, a scratch `HOME` and an existing scratch `CODEX_HOME`. A missing `CODEX_HOME` directory makes app-server exit before initialization. Keep the scratch git repository outside all checkouts, so their instructions don't reach the model.
- The trials used macOS `sandbox-exec`. A separate check confirmed that the CLI could reach the scripted API and couldn’t reach another loopback port or read the person’s home outside its own installation. Today the tests run the CLI directly with a temporary home and proxy settings.
- The trial disabled both memories and goals. Roundhouse keeps memories off and enables [goals](#thread-goals) for chats at launch and in the thread config. Title generation keeps goals off. Use `analytics.enabled=false`, not `features.analytics`, which this CLI warns is unrecognized.
- Keep synthetic wire captures apart from real trials. A scripted provider and isolated home are what make a capture synthetic; filtering a real capture for a few known fields doesn't establish that it's safe to keep.

## Automatic titles

A title uses its own ephemeral thread, an empty working directory, a title-only instruction and explicit Luna/Low, with read-only permissions and no approvals. Its thread config disables hooks, apps, plugins, web search and project documents, and the features a title has no use for: questions in default mode, subagents, the browser, the computer and making images. Codex 0.169.0 offers its model the same tools with these on or off, as seen by capturing its requests to a stand-in model, and refuses a call to one that's off, so only a model that asks would show whether a title's thread setting outweighs the process's `-c` that turns questions on. Nothing answers a title's requests, so one that Codex passes on anyway ends the title at once, without one, rather than waiting out its 90 seconds. Config overrides merge tables: setting `mcp_servers` to an empty object does not clear existing servers. Read the effective config and disable each configured server by name instead. The title call uses no worker tool token and changes no config file.

### Wording a short title

In a text-only trial with Codex 0.177.4, GPT-6 Luna and GPT-6.2 Sol at Low each named the same six opening requests in fresh ephemeral threads. Both models led every title with a verb when asked to do so. They did the same when told to prefer the subject and use a verb when it helped. Asking for a short label, with examples of noun phrases and of actions that distinguish similar tasks, produced three verb openings across the twelve titles. One label implied a feature the request didn't mention.

## Asking a side question

On Codex 0.177.4 with the [scripted API](#the-scripted-api), the experimental [`thread/sample`](https://github.com/openai/codex/blob/main/codex-rs/app-server-protocol/src/protocol/common.rs) took `threadId`, `expectedTurnId` and a text `prompt`. The loaded thread had one completed turn. Naming an older turn after a second finished returned `-32600` without a model request.

- **The model saw the original prompt and reply.** On the same model, the request kept the original input text and `prompt_cache_key`. Overriding `model` from `gpt-6` to `gpt-6-luna` kept the key but changed the prefix and added instructions about the switch. Neither establishes a cache hit.
- **One request returned the answer in `text`** alongside `sourceTurnId`, `inputTokens`, `cachedInputTokens` and `outputTokens`. A scripted function call returned null text and made no further request.
- **No turn or item notifications arrived for the samples.** After three samples, `thread/loaded/list` showed one thread and `thread/read` showed one turn. The next ordinary turn included no sample prompt or answer.
- **An answer can arrive late.** While the scripted model held a sample open, the next ordinary turn completed. Releasing the sample then returned its text with the earlier `sourceTurnId`. Check the turn again before using the answer.

With `thread/fork` and `ephemeral: true`, the client got another thread ID and had to start a turn there. That turn also made one request with the original prompt and reply. The next turn in the original thread omitted the fork’s exchange.

### Cache reuse on a live account

On Codex 0.177.4, a live trial used four saved root threads with synthetic email delivery logs. Each log started with a unique batch ID. Tool servers and web search were off. An ephemeral source failed to sample or fork.

**The same model reused conversation input.** On GPT-6.2 Sol, the first turn reported 8,832 cached tokens out of 17,088 input tokens. The next private sample reported 17,085 out of 17,267. A fresh source with the fork first gave a similar result.

| Check | Cached input tokens | Total input tokens |
|---|---|---|
| Sol sample after a High turn, asking at Low | 17,086 | 17,273 |
| Same thread, sample after the next turn | 17,126 | 17,318 |
| Sol fork before any sample | 17,087 | 17,252 |
| GPT-6 Luna sample from Luna | 15,047 | 15,242 |
| Luna sample from Sol | 0 | 21,343 |

Samples used `thread/sample` with `disableMcp: true` and Low effort. Forks used `thread/fork` with an ephemeral child followed by a turn at Low. The private questions added no turns to the sources. The counts cover immediate checks, with no guarantee after idle time or compaction.

**A cache hit can still use more credits than a short excerpt.** In two more synthetic chats, each of three turns, six samples read 97.6% to 99.6% of their input from cache. The longest Luna sample read 38,833 cached tokens. A fresh Luna request with an excerpt read 3,200. At [Standard rates](https://learn.chatgpt.com/docs/pricing), the sample cost an estimated 0.0106 credits and the excerpt 0.0087. On this account, `account/usage/read` with `threadId` returned no thread estimate, even on a later check. The estimates use reported token counts. The charge against the plan is unknown.

## Worker tools over MCP

**Codex 0.180.0 supports [multi-round tool calls](https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/mrtr) behind a [feature flag](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/features/src/lib.rs#L2121-L2127).** In scripted app-server turns against a local HTTP server, the default client advertised form and URL elicitation only in `initialize` on `2025-06-18`. It failed an `input_required` result with `Unexpected response type`. Setting `features.mcp_2026_07_28` to `true` in `thread/start` enabled `server/discover`, per-request capabilities and continuation with `inputResponses`. When a test server returned “Method not found” for `server/discover`, Codex fell back to `initialize` and called its tool over `2025-06-18`.

**Full access treats an empty confirmation differently from a form with fields.** With `approvalPolicy: "never"` and `danger-full-access`, Codex [accepted an empty form automatically](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/codex-mcp/src/elicitation.rs#L627-L670). It declined choice, boolean and text forms unless the client declared `openai/standard-form-input` in `initialize.capabilities.extensions` and set `threadSource` to `user` on the [root thread](https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/core/src/session/mod.rs#L1187-L1194). With both, the app-server sent `mcpServer/elicitation/request` and returned each answer to the server. Decline and Cancel each reached the server without field values. The empty form still passed without a prompt.

A hub that preserves the whole form advertises `server_forms` in [launch inputs](../../crates/protocol/src/worker/preparation.rs). Only then does the adapter enable the MCP feature in the thread configuration and declare the form extension at initialization. It sets `threadSource` to `user` for new root chats, including fresh threads that recover missing conversations. Title generation omits the source. In a scripted trial on 0.180.0, after a turn and `thread/unsubscribe`, `thread/resume` preserved the original behavior. A thread started with the user source forwarded a choice form and one started without it declined the same form silently.

The [adapter](../../crates/agents/src/codex/approvals.rs) uses the existing approval events for forms. The request has a server name and no reliable tool name. Codex handles the continuation and the server’s opaque state. Roundhouse still refuses URL requests and Codex’s own permission prompts tagged with `_meta.codex_approval_kind`.

Roundhouse limits the incoming request, normalized form and submitted answer to 512 KiB each in JSON. This leaves room in a 2 MiB transcript item for the request, the answer and their metadata. A form can have up to 64 fields and 256 choices per field.

The [transcript stream](../../crates/hub/src/server/readers/stream.rs) sends the open form once in the list of pending requests. Its row carries a notice an older app can display. A current app draws the matching card at that sequence. Once the request ends the row carries the original request and the outcome.

The transcript [keeps each editor open](../../crates/client-transcript/src/transcript/pending.rs) by request event, so scrolling away and choosing Review preserves what the person typed. Chat question drafts sync across devices. Form edits stay on the device until submission.

With granular approval and only `mcp_elicitations` enabled, the app-server asked twice for the same test tool. It first asked permission to run the tool, then forwarded the server’s form, even when empty.

On 0.178.0, a thread connected to an HTTP server advertising [skills](https://modelcontextprotocol.io/extensions/skills/overview) and resources. Codex negotiated `2025-06-18` and listed tools. The app-server's `skills/list` omitted the server's skill. Asking `mcpServer/resource/read` for its `skill://` URI sent `resources/read` and returned the Markdown.

On 0.177.4, the first `tools/list` request carried no thread ID. In two scripted starts it arrived before the `thread/start` reply once and after it once. Adding `ask_question` to `mcp_servers.roundhouse.disabled_tools` at `thread/start` removed the tool from the main thread. In plan mode and full access, the other tools remained visible and a scripted call to the removed tool never reached the server.

Codex 0.177.4 [puts the calling thread’s ID](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/core/src/mcp_tool_call.rs#L665-L670) in [`params._meta.threadId`](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/core/src/mcp_tool_call.rs#L1653-L1671) on `tools/call`. In scripted calls from the main thread, it matched the ID returned by `thread/start`. This held in full access and plan mode, both directly and through Code Mode. Subagents have their own thread IDs.

Codex 0.169.0 initializes an HTTP MCP server with protocol `2025-06-18`, then sends that version in `MCP-Protocol-Version`. It does not send the `2026-07-28` request metadata or method/name headers. A server that accepts only the newer protocol fails startup before its tools reach the model. The hub accepts both versions through the worker's authenticated endpoint. The [older protocol](../../crates/hub/src/hub/tools/mcp/tests/legacy.rs) offers `get_pull_request` for the checked-out branch. The [newer protocol](../../crates/hub/src/hub/tools/mcp/tests/discovery.rs) offers `get_pull_requests` by number. Both offer the same other Roundhouse tools. MCP `2025-06-18` lacks the task extension. A call to `follow_pull_requests` returns immediately, and the hub sends updates through the chat's queue.

Read from Codex's source, and not tried, except where a point says it was. The source is 0.169.0's `codex-rs/core/src/mcp_tool_call.rs` and `codex-rs/protocol/src/models/mcp_content.rs`, except where a point names another file and version:

- **In a plan, an MCP tool runs unasked if its annotations say it's safe:** `readOnlyHint` true, or `destructiveHint` and `openWorldHint` both false, where a hint left out counts as true. Otherwise Codex asks with an elicitation, which the adapter refuses, so the call is aborted. In full access every call runs unasked. Of the `browser` server's tools, `take_screenshot` and `snapshot` are read-only, so they run in a plan. Every other one, `navigate`, `navigate_back`, `evaluate`, `tabs` and those that act on a page, `click`, `type`, `fill_form`, `press_key`, `scroll` and `handle_dialog`, is open-world and not read-only, so in a plan each is aborted. Of the `computer` server's, `list_windows`, `read_window` and `take_screenshot` are read-only, and every other one is aborted in a plan as those are. Their hints follow one rule, in `crates/worker/src/tools/definition.rs`, rather than what Codex does with them. *Unconfirmed:* whether they run in a plan is the owner's to decide.
- **A call to an MCP server has 300 seconds by default,** as `DEFAULT_TOOL_TIMEOUT` in `codex-rs/codex-mcp/src/rmcp_client.rs` has it at the tag `rust-v0.174.0`, and a server's `tool_timeout_sec` changes it. Read and not tried. The adapter sets none.
- **An image in an MCP tool's result goes to the model as an `input_image`,** at `high` detail, unshrunk. The completed item's result is cut to a text preview past 1 MiB. Below that, the adapter keeps an image block, `type` `image` with base64 `data` and a `mimeType`, as an attachment the result names in its place. The raw line has the attachment's marker in place of the base64, as Claude's adapter does. The block's form is MCP's, and the adapter's test has one in that form rather than a captured line. Tried on 0.174.0 with `codex exec --json` and a server that sent a PNG of a 1440×900 window, 419 KB: the model said what the page was, and the completed `mcp_tool_call` item kept the whole image in `result.content`.
- **An MCP tool's texts are each a `text` block in the completed item's `result.content`, as MCP has them, and the adapter keeps them apart.** Of a result of the `browser` server's with two texts or more, it records the first as the call's summary. That form is assumed, neither read from Codex's source nor seen in a captured line. The adapter's test has the blocks in MCP's form.

The [2025 lifecycle](https://modelcontextprotocol.io/specification/2025-06-18/basic/lifecycle) defines initialization and version negotiation; its [HTTP transport](https://modelcontextprotocol.io/specification/2025-06-18/basic/transports) defines the subsequent version header. No MCP session record is needed for these ordinary stateless tools.

## Which MCP servers an agent gets

Observed on 0.171.0 through `thread/start`, with a `CODEX_HOME` made for the trial, servers that say which config they came from, and no turn started. `config` is the thread's, as the adapter passes the worker's tools.

- **A server in `config` is merged, field by field, into one of the same name on disk.**
  - Over a stdio server, a `url` fails `thread/start` with `-32600`, "url is not supported for stdio", so there's no thread.
  - Over an HTTP server, the `url` in `config` is used, and the `http_headers` on disk are sent to it along with those in `config`. So what Codex says of a server of that name is said of the hub's, reached through the worker.
  - A server with `enabled = false` on disk stays disabled.
- **`mcp_servers.<name>.enabled` as `false` in `config` disables the one on disk.** With that, the same URL under another name connected.
- **A server's name must match `^[a-zA-Z0-9_:@/.-]+$`.** For `Linear (Northwind)` and `Café.docs` the thread started and the server failed, with "Invalid MCP server name 'Linear (Northwind)': must match pattern ^[a-zA-Z0-9_:@/.-]+$".
- **A dot in a dotted config key is a level,** so `mcp_servers.a.b` fails the thread, with "invalid transport in `mcp_servers.a`".
- **A server given no header is asked for `/.well-known/oauth-protected-resource`** and other OAuth metadata.
- **A trusted project's `.codex/config.toml` adds its servers,** and its `url` is used over the user's for the same name.
- **A server that refuses its `Authorization` header with 401 fails to start,** as `mcpServer/startupStatus/updated` says. The thread starts without it.

### While an agent runs

Observed on 0.171.0 with a scripted model, and a `HOME` and `CODEX_HOME` made for the trial.

- **`config/mcpServer/reload` retries every server that failed,** and adds what's in `config.toml` to the thread's own `config`. It takes no parameters and answers before they've started. Connected servers and their running calls are left alone, while their config, as Codex merges it, is what it was: one whose `url`, `http_headers` or `enabled` changed in a `config.toml` starts again. One that's left alone is reported as ready all the same. The model has the tools from its next call to `exec`, in the same turn too. Each server that fails again is reported again, and a `config.toml` that doesn't parse fails it with `-32603`.
- **`thread/resume` of a running thread ignores its `config`,** with no error. After `thread/unsubscribe`, between turns, it's applied, and the thread's background commands are killed.
- **`notifications/tools/list_changed` is ignored** unless `features.mcp_tool_list_changed` is on, which is under development.

Observed on 0.172.0 with a scripted model, a `HOME` and `CODEX_HOME` made for the trial, and stand-in servers. Its app-server's methods and notifications are 0.171.0's.

- **No method adds or removes a server on a running thread** but by writing the person's `config.toml`. `config/batchWrite` refuses any other file, with "Only writes to the user config are allowed". With `reloadUserConfig`, a server it writes there is connected at once, and `config/mcpServer/reload` drops one taken out of `config.toml`. A server only in the thread's `config` isn't added by the reload.
- **Between turns, `thread/unsubscribe` and then `thread/resume` with another `config` adds and drops servers,** both sent at once, in about 0.04 s. A server left out of `config` is gone from `mcpServerStatus/list` and from the model's tools. Every server is connected again, the conversation and the thread's ID are kept, and the resume kills the thread's background commands. Without the unsubscribe, the resume of an idle thread is ignored.
- **During a turn, neither resume changes anything,** with or without the unsubscribe, and the change isn't held for the next turn. Neither stops the turn or its background commands.
- **`thread/fork` with another `config` is a new thread** with the history and the new servers, beside the old one as it was.
- **Background commands end with the process,** even in a new process group, as app-server exits once its stdin closes.

Observed on 0.171.0 on macOS, with a real model, of a 2025 server that gives sessions, moved mid-turn to another URL that doesn't know them, as the worker's proxy moves a server the person edits:

- **A call in the old session that's answered 404 is followed by `initialize` with no session, and the same call again in the new one.** The model got the new server's answer and saw no error. Codex didn't list the new server's tools.
- **A call that's answered 400 fails with the server's own message,** and the next went in the old session too, and failed. It didn't connect afresh by itself.
- **As its run ended, it sent `DELETE` to the new server for both sessions,** the old server's and the new one's.

`mcpServer/oauth/login` asked a stand-in for its OAuth metadata and tried to register there, and failed, and left the connection as it was. No sign-in that works was tried.

**Codex 0.180.0 refreshed tools over MCP 2025-06-18 only in these trials.** On macOS with a scripted Responses API, two threads in separate app servers listed the tools and opened GET streams. Between turns a test build of the hub restarted with one more tool. Both streams carried `notifications/tools/list_changed`. With `features.mcp_tool_list_changed=true` in the `config` of either `thread/start` or `thread/resume`, Codex sent `tools/list` and included the new definition in the next turn's model request. With defaults, the definition was absent for both subsequent turns.

**On MCP 2026-07-28, Codex never opened a [subscription](https://modelcontextprotocol.io/specification/2026-07-28/basic/patterns/subscriptions).** With both `features.mcp_2026_07_28` and `features.mcp_tool_list_changed` enabled, it sent `server/discover`, received `tools.listChanged: true` and listed once. It sent no `subscriptions/listen` request, and the new tool stayed absent through two more turns. Across the same restart Claude Code on 2026-07-28 subscribed and listed again immediately. Codex on 2025-06-18 refreshed at the next turn.

**The same thread can use both protocols.** With both flags enabled, Codex tried `server/discover` on two local servers. One answered “Method not found”, so Codex used `initialize` and opened a GET stream there. The other accepted 2026-07-28. Both advertised tool changes and gained a tool between turns. Codex listed only the first server again. The next two model requests included its new tool and only the original tool from the second server.

### What it says of them

Observed on 0.171.0, with a `HOME` and a `CODEX_HOME` made for the trial and stand-in servers.

- **`mcpServer/startupStatus/updated` comes as a thread starts, for each server that's enabled:** `starting` just after `thread/start` answers, and `ready` or `failed` as that settles. None came with a later turn. It says nothing of one with `enabled = false`.
- **One that needs signing in to for the first time is `failed`, with no `failureReason`,** and an `error` of "The tickets MCP server is not logged in. Run `codex mcp login tickets`." Only `mcpServerStatus/list` says which it is, in `runtimeStatus`: `authenticationRequired`, with an `authStatus` of `notLoggedIn`. One that refuses its header is `failed` in both, with an `authStatus` of `bearerToken`.
- **`mcpServerStatus/list` with a `threadId` and a `serverName` answers from the thread's own connection, in 0.04 s or less,** and sent an HTTP server only a `GET` and requests for OAuth's metadata. Without a `serverName`, it connects to every server again, which took 6 s with one that didn't answer. Without a `threadId`, `runtimeStatus` is null. `runtimeStatus` is also `connected`, `failed` or `disabled`, and the schema has `notStarted`, `starting` and `cancelled`.
- **A connected server's `tools` has each by its name.** `toolsError` says why where there's no list.
- **`error` and `toolsError` can hold secrets.** Of one it can't reach, they hold its URL with its query, and of a reply it can't use, the status and the reply's body. Each says so twice, among the names of Rust types. The adapter keeps a URL's origin and a reply's status, and no line that has either.

In [0.174.0's schema for `mcpServerStatus/list`](https://github.com/openai/codex/blob/rust-v0.174.0/codex-rs/app-server-protocol/schema/typescript/v2/McpServerStatus.ts), each [tool](https://github.com/openai/codex/blob/rust-v0.174.0/codex-rs/app-server-protocol/schema/typescript/Tool.ts) has an `inputSchema` and can have a `description`. The server's own icons are in [`serverInfo.icons`](https://github.com/openai/codex/blob/rust-v0.174.0/codex-rs/app-server-protocol/schema/typescript/McpServerInfo.ts). To check that an icon comes from the same origin as the server, `httpOrigin` gives the configured endpoint's origin even for a plugin. It's null for a server on another transport.

### Hosted apps (`codex_apps`)

Observed on Codex 0.178.0 on macOS with a synthetic `CODEX_HOME`, a stand-in `/api/codex/ps/mcp` server, a stand-in local MCP server and a scripted Responses API.

- **`features.apps` defaults to `true`.** With a ChatGPT login in `auth.json`, Codex registers an HTTP MCP server named `codex_apps` against `chatgpt_base_url` (`/api/codex/ps/mcp` or `/backend-api/ps/mcp`) and exposes its connectors under `mcp__codex_apps__*`.
- **A custom model provider still loads `codex_apps` from `auth.json`.** With `roundhouse_chatgpt` selected via `-c` and `account/read` returning a null account, Codex still connected `codex_apps` using the machine's ChatGPT login, both against the stand-in and in a live ephemeral-thread check.
- **Full Access auto-approves destructive `codex_apps` calls.** With `approvalPolicy: "never"` and `sandbox: "danger-full-access"`, a scripted call to a tool marked `readOnlyHint: false`, `destructiveHint: true` and `openWorldHint: true` ran without an approval or elicitation request.
- **Plan mode asks via MCP elicitation for non-read-only calls.** With `approvalPolicy: "on-request"` and `sandbox: "read-only"`, a `readOnlyHint: true` tool ran unasked. A destructive tool sent `mcpServer/elicitation/request`, and refusing that request failed the call without reaching `tools/call`.
- **`features.apps = false` overrides `config.toml` and leaves other MCP servers alone.** Both `-c features.apps=false` and `"features.apps": false` in `thread/start`'s `config` stopped requests to `/api/codex/ps/mcp` and removed `codex_apps` even with `[features] apps = true` in `config.toml`, while keeping the local MCP server connected. Roundhouse sets both whenever `AgentSpec.codex_apps` is false, under a hub-held login, or on one-off calls.

## The hub's tool servers, through the worker

Observed on 0.171.0 as above, with stand-in servers given an `Authorization` header in `http_headers`.

- **It asks such a server for no OAuth metadata,** whether the server starts or fails, and reports its `authStatus` as `bearerToken`. Given no header, it does ask, as `/.well-known/oauth-protected-resource` and `/.well-known/oauth-authorization-server`, at the root and under the server's path.
- **A server that answers `initialize` with a JSON-RPC error fails to start, and `mcpServer/startupStatus/updated` gives the error's message,** so the worker's words for a key that was refused reach the card of the chat's servers.
- **It sends a GET for a stream only to a server that gives an `Mcp-Session-Id`.** It sent `initialize` again as `mcpServerStatus/list` was asked.

## Compacting when asked

This trial used 0.170.0 with a scripted model and the same isolation as the agent contract tests. `thread/compact/start` takes only `threadId`, so there's nothing to say what to keep, and answers `{}`. Codex then compacts in a new turn: `turn/started`, a `contextCompaction` item started and completed, and `turn/completed`, with no `userMessage` item and no `thread/compacted`, which the schema calls deprecated in favor of the item. A `turn/steer` sent once that turn had ended was refused as `no active turn to steer`, as any is between turns.

| Observed | Roundhouse rule |
|---|---|
| The compaction's turn has no message of the person's | That turn starting takes the compaction asked for, as a user's message takes a prompt. Its compaction names the request and says it was asked for, and its end is a turn that was only the compaction. Codex refusing the request refuses it, and one it never started is dropped with the prompts it hasn't taken |
| Nothing says what to keep | Codex claims compaction that ignores what it's asked to keep, so the hub sends it none, and records none |

What isn't established: whether Codex takes a steer while it's still compacting, and what it does with a compaction asked while a turn goes on, which the hub doesn't ask.

### What survives compaction

**The completion marks when the new context took effect.** On 0.178.0 with a scripted custom provider, a high token count triggered automatic compaction after `turn/started` and before the new prompt's `userMessage`. This also happened after resuming by ID in a new process. A separate HTTP 400 during manual compaction produced a start, an error and a failed turn, with no completed `contextCompaction` item.

With local compaction, the rollout file already had a `compacted` record when the completion arrived. Its `payload.message` held the summary with Codex's instructions around it. Its `payload.replacement_history` included earlier user messages and that summary. The schema marks the thread's file path unstable.

In a fresh thread, injecting the matching earlier prompts, the summary and the subsequent exchange reproduced the order, roles and text of the sample messages in the next request. This held both after three ordinary turns and with [imported history](#adding-history-before-a-turn). The comparison excluded environment messages, instructions and other internal items.

**A readable summary isn't guaranteed.** The ordinary notifications omitted it. With `experimentalRawEvents` on `thread/start`, `rawResponseItem/completed` carried the local summary. The schema reserves that option for internal use. A fresh app-server resuming the thread emitted no such event during compaction.

With `capabilities.remote_compaction = "v2"`, the scripted provider returned an opaque `compaction` item in response to a `compaction_trigger`. The recorded `message` was empty. The next request kept the opaque item. This trial used synthetic data and establishes no live provider's choice of protocol.

## Thread goals

**Setting an active goal can start work without a prompt.** On 0.177.4 with a scripted model, `thread/goal/set` on an idle thread started a turn. Codex started another after `turn/completed` while the goal was still active. Setting one during a turn let that turn finish first.

- **The process and thread settings both matter.** With `features.goals=false` on the process, the goal methods returned `-32600` even when enabled on the thread. With goals disabled only on the thread, setting a goal returned `active` but no turn started before the trial cleared it. With both overrides omitted, work started.
- **A literal `/goal` in `turn/start` reached the model as text.** Even with goals enabled, the scripted model could answer without setting a goal.
- **Read the current goal with `thread/goal/get`.** It returns `goal: null` when there's none. `thread/goal/updated` carries the whole [goal](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/app-server-protocol/schema/typescript/v2/ThreadGoal.ts) and a nullable `turnId`. The goal gives the objective, status, optional token budget, tokens used, seconds used and creation and update times. There's no turn count or link to a plan step.
- **Change only what's needed.** [Set](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/app-server-protocol/schema/typescript/v2/ThreadGoalSetParams.ts) takes `threadId` and optional `objective`, `status`, `tokenBudget` and `origin`. Use `origin: "user"` for an explicit user action. Setting `status` to `active` resumed a paused goal. Changing only its objective left it paused. `thread/goal/clear` removed it and produced `thread/goal/cleared`.
- **Only tokens have a budget.** The [accounting code](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/ext/goal/src/accounting.rs#L570-L575) counts uncached input tokens plus output tokens. It [includes usage from descendant agents](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/ext/goal/src/accounting.rs#L404-L421). The goal reports seconds used, but the setter takes no time limit.
- **A goal can inherit a limit.** The [terminal UI](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/tui/src/app/thread_goal_actions.rs#L197-L209) starts a goal without specifying a budget. When configured, [`goals.max_goal_token_budget`](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/core/config.schema.json#L2327-L2337) sets both the default and the maximum. [Setting the budget to null](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/ext/goal/src/api.rs#L166-L178) restores that default. Read in 0.177.4, without trying a configured maximum.
- **Interrupt and pause are separate.** `turn/interrupt` ended the turn and left the goal active. Pausing or clearing the goal let the current turn finish. A fresh process resuming a thread with an active goal received an update and started work immediately. The same CLI accepted `thread/goal/get`, `thread/goal/set` and `thread/goal/clear` on an unloaded thread. Roundhouse checks and pauses an active goal before `thread/resume`, while the thread is still unloaded.
- **Autonomous turns use the thread settings.** A `thread/settings/update` during the first request changed the model and effort of the next goal turn. With collaboration mode set to `plan`, setting a goal returned `active` but no turn started. Returning to `default` alone didn’t start one either. Setting `active` again did.
- **An ordinary prompt can run while the goal is open.** In one trial, a `turn/start` sent on `turn/completed` got its own turn before Codex continued the active goal. In another, the prompt ran while the goal stayed paused. The trials don't establish which turn takes precedence if both start at once.
- **The model can change the goal.** Its `create_goal` tool produced `active` directly. Its `update_goal` tool produced `blocked` and `complete` in separate trials. Neither a proposed state nor a reason for blocking appears in the goal schema.
- **The budget can be exceeded.** Two requests of 110 tokens took a 140-token goal to `budgetLimited` at 220. Raising the budget and setting `active` kept the usage so far. Raising only the budget left the status at `budgetLimited`, even with room to spare. Sending `tokenBudget: null` removed the limit and still left the goal waiting for resume. The [status schema](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/app-server-protocol/schema/typescript/v2/ThreadGoalStatus.ts) also lists `usageLimited`, which the trials didn't exercise.

## A turn's changes and its plan

Read from 0.170.0 against a scripted model, as compacting was, and from its generated schema.

| Observed | Roundhouse rule |
|---|---|
| `turn/diff/updated` says, with its `threadId` and `turnId`, everything the turn has changed so far, as one `diff` in git's form: a `diff --git` header for each file, `new file mode` for one it made, `deleted file mode` for one it removed, `rename from` and `rename to` for one it moved, then the file's hunks. A scripted turn that edited one file and made another sent it three times, twice the same | Roundhouse doesn't read it, and asks Codex not to send it, as below. The turn's file changes, and the worktree, say what it changed |
| `turn/plan/updated` says the turn's plan, whole. It carries an optional `explanation` and a `plan` of steps, each with its `step` and a `status` of `pending`, `inProgress` or `completed` | The adapter reports it as the chat's to-do list, with the explanation as its note, and a subagent's thread's plan not at all. A status it doesn't know is kept as unknown |

**A thread's goal and a turn's checklist can each exist without the other.** On 0.177.4 with a scripted model, the [checklist tool](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/core/src/config/mod.rs#L2946-L2952) was absent by default, even with an active goal.

- With `tools.update_plan.enabled=true` in `thread/start`'s config, calling `update_plan` produced `turn/plan/updated` both with and without a goal. With a goal, the [continuation instructions](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/ext/goal/templates/goals/continuation.md#L23-L24) encouraged the tool for multi-step work. Completing every step left the goal active and Codex started another turn.
- [Plan mode](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/core/src/tools/handlers/plan.rs#L85-L89) rejected the call even with the tool enabled. Its proposed plan is text, separate from the checklist.

### Notifications it doesn't use

`initialize` takes `optOutNotificationMethods` among its `capabilities`, a list of notification methods Codex then doesn't send. 0.170.0 honored it: a scripted turn that edited a file, with the list the adapter sends, brought none of the methods on it. The adapter lists `thread/status/changed`, `thread/started`, `item/reasoning/textDelta`, `item/commandExecution/outputDelta`, `item/reasoning/summaryPartAdded`, `turn/diff/updated`, `thread/readState/changed`, `remoteControl/status/changed`, `turn/moderationMetadata`, `thread/settings/updated` and `thread/compacted`, each of which it has no use for, as the code says beside it. It still drops any of them that comes, so a Codex that ignores the list loses nothing.

## What a command inherits

Codex builds the environment of each command it runs by `shell_environment_policy` in its config. A worker gives every process git's settings in `GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_<n>` and `GIT_CONFIG_VALUE_<n>`, and under an account `gh`'s in `GH_CONFIG_DIR`, so two settings a person can choose keep them from a command. These were seen through `codex app-server` 0.174.0, against the scripted model, with the worker's three git variables:

- **With `ignore_default_excludes = false`, Codex drops `GIT_CONFIG_KEY_0`,** whose name has `KEY` in it, and keeps the count, so every `git` a command runs fails with "missing config key GIT_CONFIG_KEY_0". Codex's default, `true`, keeps all three.
- **With `inherit = "core"`, Codex drops all three,** so git has none of the worker's settings.
- **A variable in `shell_environment_policy.set` reaches the command under either,** given as `shell_environment_policy.set.<NAME>` in a thread's `config`, which Codex merges into the person's `set`. So the adapter sets there each variable of the agent's `required_environment`.

Codex's source applies a non-empty `include_only` after `set`, so a person's `include_only` can still drop them. That wasn't tried.

## What a turn used

With Codex 0.177.1 and a scripted model, a turn that ran a command took two requests. The first used 110 tokens and the second 131. The final `thread/tokenUsage/updated` gave 131 under `last.totalTokens` and 241 under `total.totalTokens`. The context gauge uses `last`. The turn card counts increases in `total` on the agent's own thread, across the plan and any work after approval.

Resuming a thread can replay its earlier total. Compaction repeated the previous request's counts, reported the compaction's own usage, then gave a context estimate under `last` with no further increase in `total`. Without a previous total to compare against, the adapter takes only the latest request.

As in [OpenAI's prompt caching guide](https://developers.openai.com/api/docs/guides/prompt-caching), fresh input is `inputTokens` less `cachedInputTokens` and `cacheWriteInputTokens`. Output includes `reasoningOutputTokens`. [The CLI](https://github.com/openai/codex/blob/rust-v0.177.1/codex-rs/codex-api/src/sse/responses.rs) gives zero for a missing write count.

The [app server](https://github.com/openai/codex/blob/rust-v0.177.1/codex-rs/app-server/src/request_processors/turn_processor.rs) leaves `prompt_cache_ttl` unset. Adding `promptCacheTtl` or `promptCacheOptions` to `turn/start` still sent only `prompt_cache_key` upstream. Even when the scripted response included `prompt_cache_options.ttl`, neither the usage notifications nor `thread/read` gave a lifetime. The experimental schema has no method to ask how much time remains. The Responses API's minimum lifetimes don't establish when a Codex chat's cache expires.

### Account limits

`account/rateLimits/updated` carries `rateLimits` with a `limitId`, a `primary` and a `secondary` window, each with `usedPercent`, `windowDurationMins` and `resetsAt`, and `credits`. The adapter reports the two windows of the limit whose ID is `codex`. It reports `credits` as a balance named `Credits`: `Unlimited`, or the balance rounded to a whole number as [Codex's own status does](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/tui/src/status/rate_limits.rs). It reports no balance where `hasCredits` is false or the balance isn't a number. Where `hasCredits` is false it also names the limit as gone, so the hub forgets a balance it heard earlier. An update with no `credits` says nothing of them.

- **Either slot can hold either window.** On 0.177.4 under a machine's ChatGPT sign-in, `account/rateLimits/read` answered without a thread. One account had a seven-day window in `primary` and a null `secondary`. OpenAI says [the five-hour limit doesn't apply to Pro](https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions). The adapter goes by `windowDurationMins`, never by the slot.
- **The read also gave** `credits`, `planType`, `rateLimitsByLimitId` and `rateLimitResetCredits`. The balance was a decimal in a string, with ten places. The adapter doesn't call the read.
- **A connected ChatGPT plan says nothing.** Codex builds each update from response headers, `x-codex-primary-used-percent` and its fellows, in [`codex-api/src/rate_limits.rs`](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/codex-api/src/rate_limits.rs), and sends one whether or not any came. With the custom provider, `account/read` returns a null account, and every `account/rateLimits/updated` has `limitId: "codex"` with each other field null, so the service sends that token none of those headers. One hub's log held about 18,900 of them from 172 chats in a week, none with a window. The adapter records each as an event of another kind, since it holds no limit.
- **OpenAI documents no way for an app to read a connected plan's usage.** The [Sign in with ChatGPT pages](https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference) list `GET /v1/models` and `POST /v1/responses` for the token, name no usage endpoint or rate-limit header, and say not to call ChatGPT's `backend-api`. They send the person to [ChatGPT's usage settings](https://chatgpt.com/settings/usage). A spent plan answers 429 with `subscription_sharing_usage_limit_exceeded`, and [the page on errors](https://developers.openai.com/siwc/token-sharing-open-source/errors-and-recovery) says not to infer a reset time from it.

### When another model answers

Codex 0.177.1 requested Luna five times in one turn. The scripted provider reported Luna, Sol, Sol, Terra and Luna in the `openai-model` response headers. Codex sent one `model/rerouted`, before Sol's first item. It named the thread, turn and both models, with no timestamp. [The CLI stops checking after the first mismatch in a turn](https://github.com/openai/codex/blob/rust-v0.177.1/codex-rs/core/src/session/turn.rs#L3729-L3741). A switch during a requested compaction brought no notification either. These reports can't identify the final responder.

[Codex assigns `highRiskCyberActivity` to the mismatch itself](https://github.com/openai/codex/blob/rust-v0.177.1/codex-rs/core/src/session/mod.rs#L4995-L5029). The accompanying `warning` names a fixed pair of models, even in this scripted trial with different models. Neither field establishes why a service routed a request.

When that exact warning follows a reroute in the same turn and thread, Roundhouse keeps it in the raw log and shows the model names from the report in the chat. A different warning or one without a matching report still appears in the chat.

The elapsed time runs from the start of the Roundhouse turn until the hub received the report. The adapter also records how many distinct models had replied at that point. A plan and the work after approval share a card, so a request can go back to the model that wrote the plan. The hub copies the reports onto the finished turn so a client reading only the end can still show the changes in order.

The experimental [`thread/start` option `allowProviderModelFallback`](https://github.com/openai/codex/blob/rust-v0.177.1/codex-rs/app-server-protocol/src/protocol/v2/thread.rs#L74-L78) defaults to false. It lets a provider with a fixed catalog substitute its default when the requested model is unavailable. With the option explicitly set to false, Codex still reported the first reroute and completed all five requests. The app server has no setting to fail a turn when a response reports a different model.

## Commands across turns

These observations are from Codex 0.177.1 on macOS, with the scripted model, separate home directories and `experimentalApi` enabled. The probes used the app server directly unless they say they went through the adapter.

- **The terminal list includes commands the model is waiting for.** The same command appeared in `thread/backgroundTerminals/list` both when `exec_command` waited for it and when it returned a session. Even a quick `echo` had a `processId`. No command notification marked the handoff. In a trial with two commands, the second command started and finished before the first finished, all within one turn.
- **A command can finish after a successful turn.** The model let `exec_command` yield a session and answered without waiting on it. After `turn/completed`, `thread/backgroundTerminals/list` listed the command by the same `itemId` as its start. Its `item/completed` came later, with the output and exit code. The next list was empty. In a separate trial through the adapter, a command that exited with code 7 also reported that code after the turn succeeded.
- **A command that needs approval can start with a null `processId`.** The terminal list was empty while the request was open. After approval, the turn ended with the command running. No second start arrived. The terminal list gave its process ID alongside the original item ID, which also identified the eventual result.
- **One command can be stopped between turns.** With two commands listed on the same thread, `thread/backgroundTerminals/terminate` took the first command's `processId` and returned `terminated: true`. Only the second shell was still running and listed. The first command's completion came later with status `failed` and exit code 137. The second command printed its last line and exited with the scripted code 7.
- **The completion reached the client without starting a turn.** In a trial with exit code 7, no turn or model request followed in the 30 seconds after the command ended. A new prompt started a turn. Calling `write_stdin` with empty input and the original session ID returned the remaining output and exit code, even though the command had left the terminal list.
- **The output deltas can omit the start.** A command printed three lines with a pause between each. The model waited on the yielded session. Only the second and third lines came as `item/commandExecution/outputDelta`. The completed item's `aggregatedOutput` held all three.

**A requested exit can leave a command without a result.** In two hub logs with no Codex version recorded, the last turn succeeded with a command still listed. The adapter reported idle and then a requested exit with code 0. Neither log had a result for the command or another task list before the exit.

## Where Codex lists models

Codex 0.177.4 [sends `client_version` when it requests a catalog](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/codex-api/src/endpoint/models.rs#L34-L42). It [rejects a cached catalog from a different client version](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/models-manager/src/manager.rs#L1063-L1100). The same CLI can pick up new models as the service changes its list.

Codex 0.177.1 on a Mac answered `model/list` in an empty folder, before any thread or turn. With a fresh Codex home and no login, it returned the same 11 models and efforts there as in a trusted git checkout.

In that checkout, setting `model` and `model_reasoning_effort` in `.codex/config.toml` changed what `config/read` returned and left the list and its default unchanged. Setting `model_catalog_json` there to the path of a catalog with one synthetic model changed the list to that model alone.

With a synthetic ChatGPT login and a stand-in for the catalog service, the same CLI in an empty folder picked up a new model and its effort from the service. The first `model/list` after `initialize` and `initialized` behaved differently depending on the Codex home.

- **With a fresh home,** it waited for the stand-in's delayed reply and listed the new model. When the stand-in answered 404 instead, the call succeeded with the same 11 models as without a login.
- **With a previous list on disk,** a new app-server process returned that list before the stand-in answered. A second `model/list` after the reply returned the new model. Neither answer said where the list came from or when it was fetched.

In a separate trial with the [scripted Responses API](#the-scripted-api), `model/list` omitted a synthetic model. Given its ID in `thread/start` and `turn/start`, Codex sent that ID and the requested `high` effort to the stand-in. This leaves open what a real service or another provider would accept.

On ARM64 Fedora CoreOS 45, Codex 0.177.1 ran as an unprivileged user in a Fedora Minimal 45 container under Podman with SELinux enforcing. With no network or login, `model/list` returned 11 models and `permissionProfile/list` returned three profiles in an empty folder. The container had a read-only root and writable temporary filesystems for the home and `/tmp`.

Even before a thread, app-server created SQLite databases and unpacked skills under `~/.codex`. In a separate Fedora Minimal container with no writable home or temporary directory, it failed to initialize SQLite. A home under `/tmp` let it list models but drew a warning that it couldn't set up helper binaries there.

### What a service tier confirms

**Codex can acknowledge a tier it leaves out of the request.** With Codex 0.178.0 and a local Responses stand-in, `thread/start` returned `priority` for Fast. Sending `serviceTier: "default"` on `turn/start` cleared Fast. The next request omitted `service_tier`.

With a synthetic catalog listing `priority` and `ultrafast`, Codex acknowledged both in `thread/settings/updated` and sent each ID to the stand-in. With only `priority` listed, Codex still acknowledged `ultrafast` and omitted it from the request. The stand-in reported `default` even for Fast. The successful turn gave no indication of that difference.

## Logins across machines

Codex [refreshes a ChatGPT sign-in](https://learn.chatgpt.com/docs/auth) during use. With file storage it writes the updated credentials to `auth.json`. OpenAI's [guide for automated runs](https://learn.chatgpt.com/docs/auth/ci-cd-auth) warns against sharing a copy across machines or concurrent jobs. One worker can rotate the refresh token before another uses it.

Several credentials have similar names and different uses.

- **[Sign in with ChatGPT](https://developers.openai.com/siwc/quickstart)** lets an open-source app ask eligible Plus and Pro users for permission to use their plan. The [app-server example](https://developers.openai.com/siwc/token-sharing-open-source/codex-app-server) uses `ACCESS_TOKEN` with a custom Responses provider at `https://api.openai.com/v1`. Codex needs no separate sign-in.
- **[Codex access tokens](https://learn.chatgpt.com/docs/enterprise/access-tokens)** work through `CODEX_ACCESS_TOKEN` for trusted automation in ChatGPT Business and Enterprise workspaces. The workspace must allow token creation and local Codex use.
- **[API keys](https://learn.chatgpt.com/docs/auth)** bill the API account separately from a ChatGPT plan.
- **[Externally managed ChatGPT tokens](https://learn.chatgpt.com/docs/app-server)** require the host app to supply the access token and account ID and handle `account/chatgptAuthTokens/refresh`. The guide calls this experimental. The [0.177.4 login schema](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/app-server-protocol/schema/json/v2/LoginAccountParams.json) marks `chatgptAuthTokens` for OpenAI internal use only.

### Sign in with ChatGPT

Two workspaces can share both an email address and an ID token's subject. [Each registration](https://developers.openai.com/siwc/token-sharing-open-source/sign-in) pairs that verified subject with the client ID issued in the first callback. On later sign-ins, the callback may omit the client ID. A different client ID or subject would change whose plan a chat uses.

The [issuer's configuration](https://auth.openai.com/.well-known/openid-configuration) names the authorization, token, revocation and signing key endpoints. [Signing out](https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions) revokes the latest refresh token. The registration and the host ID stay for the next sign-in.

The app [checks the identity and the granted scopes](https://developers.openai.com/siwc/token-sharing-open-source/sign-in). Identity alone gives no permission to use a plan. The [access token lasts an hour](https://developers.openai.com/siwc/token-sharing-open-source/token-reference). Each renewal replaces the refresh token and starts another 30 days. [Only one process at a time](https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions) can safely renew the same session.

If the identity is valid but the grant lacks `chatgpt.tokens.use.direct`, [OpenAI says to keep the sign-in](https://developers.openai.com/siwc/token-sharing-open-source/errors-and-recovery) with plan use disabled. When the person asks again, the app uses the issued client ID and the full set of scopes with `prompt=consent`. An ordinary sign-in can omit that prompt.

The [self-hosted VM guide](https://developers.openai.com/siwc/token-sharing-open-source/self-hosted-vms) describes finishing sign-in on the browser's machine and transferring one session to a VM with its own host ID. The VM takes over renewal. The [terms](https://openai.com/policies/sign-in-with-chatgpt-terms/) distinguish where requests can run from where tokens can persist. They allow requests from a remote runtime only the user controls and require local storage under the user's control.

Section 3.1 distinguishes requests arising from the user's activity from automations and background processes. It requires express consent for background use. It doesn't define background use or say whether a separate call to [title a chat](#automatic-titles) when the user sends a prompt counts.

The [preview](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations) allows local MCP tools, child agents and image input on models that accept it. It rejects Responses `tool_search`, hosted MCP servers and image generation, among other tools.

**A subagent's report can leave the parent thread unable to take another prompt.** In a comparison on Codex 0.178.0, both subagents used `gpt-6.3-astra` at `xhigh` with `fork_turns: "none"`. Codex recorded each assignment as an `agent_message` containing `input_text` and `encrypted_content`.

- With the machine's Codex login and the built-in `openai` provider, the subagent finished and the parent received its report.
- With a ChatGPT plan connected through Roundhouse, the service refused the subagent's first request with HTTP 400 and `subscription_sharing_unsupported_capability` on `input`. The parent got HTTP 200 after the spawn, then the same 400 after Codex recorded the failure as an `agent_message` and again on a new text prompt. The service didn't identify the individual item.

In a separate trial, a scripted endpoint returned HTTP 400 whenever the input contained an `agent_message`. After `thread/inject_items` added one, Codex sent it on the first prompt, on the next prompt and after a new app-server resumed the thread.

Starting a new thread and injecting a user message, a tool call, its result and an assistant reply made no model request until the next prompt. That request contained all four items and the new prompt, with no `agent_message`. The scripted endpoint accepted it.

**A fork can copy the rejected item.** On 0.178.0, injecting an `agent_message` between a successful turn and a refused one left it in the next request on a full fork. A fork with `beforeTurnId` naming the refused turn also sent it. A fork with `lastTurnId` naming the successful turn omitted it and kept the earlier prompt. This tested an item between turns. A report arriving during a turn could fall on a different side of that boundary.

With a scripted HTTP 400 carrying the same code and parameter, Codex 0.178.0 reported `codexErrorInfo: other` in both `error` and `turn/completed`. Each message held the whole JSON body, including `error.code` and `error.param`. Those fields identify an unsupported input item. They don't say whether it came from the latest prompt or the saved conversation.

### Models on a ChatGPT plan

**The service can list models and efforts without running Codex.** [OpenAI recommends](https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference) asking `GET https://api.openai.com/v1/models` with the selected account's access token. Keep entries in the `models` array with `visibility: "list"`, in server order. Show `display_name` and send `slug` at launch.

On one live plan after the hub renewed access, nine of 13 entries were visible. The following fields were observed in that response. OpenAI's example covers only visibility, names and order.

- **Each visible model listed its efforts** in `supported_reasoning_levels[].effort`. Each `default_reasoning_level` was among them. The response named no default model. Roundhouse's [catalog](../../crates/protocol/src/capability/settings/models.rs) uses the first offer in that case.
- **Each also gave** `minimal_client_version`, `input_modalities`, `context_window`, `max_context_window` and `service_tiers`. The minimum version varied by model.
- **A repeat request with the returned `ETag` in `If-None-Match`** got HTTP 200 with the same tag and the entire unchanged catalog, about 935 KB. It included model instructions.

No prompt was sent. [A completed turn](https://developers.openai.com/siwc/token-sharing-open-source/codex-app-server) verifies access for that request.

### Two logins on one machine

On macOS, two Codex 0.177.1 app-server processes shared a test Codex home with a synthetic ChatGPT login in `auth.json`. Each launch selected a custom Responses provider with `-c`, set its `env_key` to `ROUNDHOUSE_CODEX_ACCESS_TOKEN` and supplied a different synthetic token in that variable.

The scripted service waited for both requests before answering either. Each prompt arrived with its own process's token. Both turns completed. Both processes returned a null account from `account/read`. A separate `codex login status` reported a ChatGPT login before and after the trial. Neither `auth.json` nor `config.toml` changed.

In another trial on the same Mac, each process used a different credential command with `refresh_interval_ms = 0`. The service refused both first model requests with 401. Each process retried with its command's replacement token and both turns finished. With both commands made to fail on renewal, both turns failed and the service saw no second model request. The saved login and configuration stayed unchanged in both trials.

On macOS with the same CLI, two processes ran the built `roundhoused codex-credential` against separate loopback listeners. Both first requests received 401. Each retry carried the right replacement, both turns finished and the stored login and configuration stayed unchanged. The listeners and model replies were scripted. This trial didn't exercise model discovery or a real account.

In a repeat with persistent threads, both processes unsubscribed and resumed their original threads. Each reported the selected provider on both start and resume. Each authenticated its model request. With a synthetic `GET /v1/models` answer in the API’s list format containing a single model, app-server’s `model/list` returned 11 models. A CLI list alone doesn’t establish which models a plan can use.

For a separate trial with an empty Codex home, `roundhoused preflight codex` received a synthetic login on stdin. A launcher redirected only the provider’s address to a loopback service. The access token was absent from the arguments and environment. Both model requests carried it. Preflight returned a catalog and default, the configuration stayed unchanged and no `auth.json` appeared.

The command still received a variable from app-server's environment when the variable was in `shell_environment_policy.exclude`. With both the home and a trusted project's `config.toml` naming another base URL for the same provider, requests reached the URL set on the command line.

### Changing credentials during a turn

These trials used Codex 0.177.4 on ARM64 Debian 12, a custom Responses provider, synthetic tokens and a scripted service. Transport retries were off. In separate trials with `env_key` and a [credential command](https://learn.chatgpt.com/docs/config-file/config-advanced), `account/read` returned a null account and `requiresOpenaiAuth: false`.

- **With `env_key`,** a shell command inherited `ACCESS_TOKEN` by default. With the variable in `shell_environment_policy.exclude`, the command didn't see it. A 401 after a command failed the turn. After a successful turn, restarting app-server with a different token and calling `thread/resume` with the same Codex home sent the next request with the new token.
- **With `auth.command` and `refresh_interval_ms = 0`,** a 401 after a command made Codex call the credential command again. It retried the model request with the new token and finished the turn, running the shell command only once. A second 401 failed the turn. A 429 failed it without asking for a new token.
- **With a local proxy,** two app-server processes each sent a different token to the proxy. Only the proxy had the service's credentials. When the service refused both first requests with 401, the proxy renewed once and retried both before either stream began. Both turns finished. Each ran one shell command or, in a separate trial, called one tool on a stand-in MCP server.

### Checking when access expires

On ARM64 Linux, a scripted HTTP 400 with `x-openai-authorization-error: 400` and the message “Bad Request” left Codex 0.177.4 using the same token on the next prompt. With `refresh_interval_ms = 0`, the credential command ran again only after a restart. A scripted 401 made Codex call it immediately. With a 500 ms interval and a one-second gap between prompts, Codex called it before sending the next request. These trials used synthetic tokens and establish no cause for a live 400.

The command also ran twice **within one turn**. With a 500 ms interval, the service waited one second before asking Codex to run a shell command. The next model request carried the replacement token and the turn finished. With the interval set to zero, the same request carried the original token and failed with 400.

Codex [defaults to five minutes](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/core/config.schema.json#L3416-L3422). It [runs the command on the next lookup](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/login/src/auth/external_bearer.rs#L35-L67) once its answer is that old. An idle chat makes no periodic calls. In another trial the command returned the same token on a routine check. A 401 made Codex call it again immediately and retry with the replacement.

Codex gives the command no reason for the lookup. The [Codex adapter](../../crates/agents/src/codex/credential/listener.rs) treats a repeat within the cache interval as a refusal. A 401 that arrives after that interval can look like a routine check.

In `hub.log`, match a `session.request_failed` event to the latest `login.plan_launch` or `login.plan_replacement` for the same `session_id` and `run`. Compare the failure's `recorded_at_ms` with that token's `expires_at_ms`. Both are Unix milliseconds. The hub records the failure after the request, possibly much later if the worker lost its connection.

On `login.plan_replacement`, `can_reuse` says whether the worker allowed the hub to reuse the token. The `changed` field says whether the hub returned a different token.

A `login.plan_renewed` event means the hub saved a new token for the account. Another chat can keep using the previous one. A `login.plan_replacement_failed` event leaves the run's last known expiry unchanged.

### Running commands in another process

With the same CLI and scripted service, `environment/add` connected app-server to [codex-exec-server](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/exec-server/README.md) over loopback. The two processes ran in different directories in one container. With that executor selected in `thread/start.environments`, the model received the executor's `AGENTS.md`. A command read the executor's file and didn't inherit app-server's `ACCESS_TOKEN`. Stopping the executor before the turn left the trial waiting at 28 seconds, before any model request.

### Web search with a custom provider

**The same ChatGPT login could use hosted search but got HTTP 401 on standalone search.** Both trials used Codex 0.177.4, `gpt-6.3-astra` and the [credential command](../decisions/codex-credential-command.md) in a Linux ARM64 sandbox. OpenAI says [web search depends on the model and account or workspace policy](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations).

**The model catalog selects the request format.** With `use_responses_lite = true`, Codex sends client tools in an [`additional_tools` input item](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/core/tests/suite/responses_lite.rs#L159-L191) and [omits hosted tools](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/core/src/tools/spec_plan.rs#L872-L891). All nine selectable models in the cached catalog used Responses Lite. Both formats sent model requests to `POST /v1/responses` with `store: false` and `stream: true`.

### Standalone search with Responses Lite

**The model provider has to advertise standalone search.** The [built-in OpenAI provider](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/model-provider-info/src/lib.rs#L624-L632) does. [Custom providers default to `supports_standalone_web_search = false`](https://developers.openai.com/codex/config-advanced/). In a scripted trial, setting `web_search = "live"` alone left search unavailable. Adding `supports_standalone_web_search = true` to the provider exposed `web__run` in Code Mode. Setting `web_search = "disabled"` hid it again.

Codex picked up the flag from the user's `config.toml` at launch when the command line defined the same provider and omitted the flag. The same setting in a trusted project's `config.toml` had no effect.

With default search settings, full access requested live results and read-only access requested cached results. [Full access also promoted an explicit `cached` setting to live](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/core/src/config/mod.rs#L3420-L3434) in the absence of managed restrictions.

**Search makes a separate request.** Codex sent the same synthetic bearer token to the scripted model and to [`POST /v1/alpha/search`](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/codex-api/src/endpoint/search.rs#L14-L45). The search request includes [recent messages](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/ext/web-search/src/history.rs#L14-L27) alongside the query.

In the live trial with the provider flag enabled, OpenAI refused the search request with type `rejected_by_hardened_oauth_boundary` and code `hardened_oauth_rule_missing`. The model received the error and answered.

**Check the results before counting a search as successful.** A scripted result reached the model and the completed `webSearch` item. With HTTP 401, 403 or 404, Codex completed the item with `results: null` and passed the error to the model. The turn could still finish successfully.

### Hosted search through the Responses API

**Hosted search travels with the model request.** In a trusted checkout, a temporary `model_catalog_json` changed only `use_responses_lite` to `false` for the selected model. With the original provider settings, Codex sent the tool definitions in the top-level `tools` array, including [`web_search`](https://developers.openai.com/api/docs/guides/tools-web-search/) with `external_web_access: true`.

In a fresh chat with that catalog, Codex recorded a completed `web_search_call` for the requested query. The answer cited the correct IANA page. The saved call omitted the result list.

### Which login can make images

Codex 0.177.4 [chooses whether to offer image generation by provider](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/ext/image-generation/src/extension.rs#L63-L70). In code mode with image generation enabled, a scripted model listed `view_image` alone among the image tools with the custom provider and credential command. A saved ChatGPT login in the same Codex home made no difference.

The same custom provider could use a local MCP tool that returned a small PNG. The tool server received no `Authorization` header. The completed `mcpToolCall` item held the image. When the script passed the image block to `image()`, the next model request included it as an `input_image`.

With a synthetic ChatGPT login and a provider requiring OpenAI auth, the model also saw `image_gen__imagegen`. In two containers with separate filesystems, Codex read an image from the executor's workspace and sent its bytes to the scripted service for editing. For both generation and editing, the completed `imageGeneration` item carried the service's image in `result` and its path in `savedPath`. [App-server saves images in its own Codex home](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/app-server/src/extensions.rs). A command on the executor couldn't see the generated file at that path.

## What isn't established

The Fedora trial covered discovery alone. The Debian trials used a scripted model. The trials don't cover Windows process behavior, versions beyond those named, every tool or every failure path. They don't establish how to recover an unanswered request across process death, handle MCP tasks, fork or rewind, interpret all usage fields, or obtain and refresh a subscription login for remote workers.

For the local path, `model/list` offered GPT-6.1 Sol and Terra, GPT-6 Astra, Sol and Luna, and GPT-5.6 Sol, Terra and Luna. All offered Low through Max; all except the two Luna models also offered Ultra. GPT-6.1 Sol was the native default, at Low. A later probe with 0.169.0 returned a different default. After initialization, the adapter reads every page of `model/list` using `nextCursor`. Each visible entry names the model sent at launch in `model`, its label in `displayName`, the initial choice in `isDefault`, and the effort IDs in `supportedReasoningEfforts[].reasoningEffort` and `defaultReasoningEffort`. This lookup needs no thread or turn. `account/read` with `refreshToken: false` identified a ChatGPT login, and the CLI used that login for the real trials. No credential was read or copied by the probe.

## Sources

- The installed CLI's generated schema and the live behavior described above.
- [App-server protocol](https://learn.chatgpt.com/docs/app-server), for the API's field and method contracts.
- [Advanced configuration](https://learn.chatgpt.com/docs/config-file/config-advanced), for model providers and configuration overrides.

## Request and process boundaries

Native request IDs belong to one app-server connection. The adapter allocates public approval IDs independently and retains the native ID only for responses and server-request resolution, so a delayed answer cannot approve a later run’s unrelated request.

Steering a turn can cross the turn's end. Codex 0.169.0 then refuses the steer as `no active turn to steer`, with code `-32600`, and an interrupt as `no active turn to interrupt`, as seen by asking each of a thread with no turn running. Codex uses the same code for other refusals. Once Codex [announces the turn](#steering-and-interruption), the adapter treats these two messages as a sign the turn has ended. It waits for the outcome, then starts the next turn with the prompt, once, or, for an interrupt, records the turn as it ended. A turn that hasn't ended within 30 seconds leaves the steer refused, or stops the process, for an interrupt. Any other refusal of a steer, such as of a turn that can't be steered, says at once that Codex took nothing, and the adapter says the prompt is for after the turn, so the hub sends it again once the turn ends. Any other failure of an interrupt stops the process, since the turn may still be going. If Codex's words change, a crossing is taken as another refusal, which is safe.

A refusal, with any code but `-32603`, proves Codex took nothing. `-32603` is an error inside Codex as it carried the request out, which, like a reply with no result, a missing reply or a failed write, doesn't: the adapter stops and drains the process, preserving a native prompt-taken observation or reporting the unconsumed prompt dropped exactly once. It never asks the hub to resend an uncertain intake.

Answering a request goes the same way. When Codex refuses the turn that approving a plan starts, the adapter ends the plan's turn with the refusal and leaves Codex running, and stops it after a failure that may have reached it.

The process handle owns shutdown from before initialization. Abandoning startup or a one-off call kills its process group; supervision reaps the child and removes its PID record.

## Questions in each mode

In Codex 0.169.0, default collaboration mode did not expose `request_user_input` unless `features.default_mode_request_user_input` was enabled. With it enabled, a scripted native question carried `isBlocking: false` in default mode. Holding the response for 30 seconds produced no further model request or turn completion; answering let the turn continue. The adapter enables the feature, but not for a title, and translates the question through the same waiting approval contract as Plan mode. The native flag alone does not establish whether model execution continues.

The native question’s `isOther` defaults to false. With options, that means choice-only; with Other enabled or no options, a typed answer is allowed. `isSecret` makes the typed answer secret. The adapter preserves those distinctions.

In 0.177.4, [Codex restricts every non-root agent](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/core/src/session/mod.rs#L1079-L1082). The [`request_user_input` handler](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/core/src/tools/handlers/request_user_input.rs#L57-L61) rejects a subagent’s call before checking the collaboration mode. That check applies to the native tool.
