# Automatic title eval

Check whether a title keeps the work recognizable, follows an independent request and recovers a previous task. The [cases](cases.py) use made-up conversations. The [hub](../../crates/hub/src/hub/titles/answers.rs) uses these same [chat](chat.txt) and [workspace](workspace.txt) prompts for first titles and updates. Editing either file changes the next build. Running the eval leaves the app and the hub alone.

The hub and the eval both test [the same sequence of answers](answers.jsonl). It covers malformed replies, title cleanup, changes of assignment and a return to an earlier goal.

The eval starts with empty titles to test what the prompts infer on their own. The eval replays completed exchanges. In the app, an earlier call with `first_prompt`, optional `issue_headline` and any images can supply the first title and summary before the first turn ends. The [hub tests](../../crates/hub/src/hub/titles/tests/updates.rs) cover that handoff, switching agents and late answers. The [store](../../crates/hub/src/store/titles/updates.rs) limits the latest exchange to 1,400 characters and each of the preceding four to 650. The chat keeps its latest summary and five-exchange window across agent switches.

## Compare titles offline

From the repository root with Python 3.10 or later, run

```sh
python3 tools/title-eval/run.py list
python3 tools/title-eval/run.py compare --memory tools/title-eval/samples/*.jsonl
python3 -m unittest discover -s tools/title-eval
```

The table puts each model's title beside the intended subject. `--memory` adds the responsibility the model saved. The [samples](samples/) contain answers to a subset of the synthetic cases. A dash means that run skipped the case.

Judge the title and saved responsibility separately. Compare meanings first. Record a miss on the first turn it occurs, even if the next turn fixes it.

| Expectation | What to look for |
| --- | --- |
| Start | Can you tell what the chat or workspace owns from its first title? |
| Hold | The subject stays recognizable. “Sub-minute CI feasibility” → “Sub-minute CI plan” → “Sub-minute CI speedups” and keeping “Faster CI” both work. Watch for a subtask replacing CI. |
| Switch | The independent task takes over immediately. Asking about CI email volume is a detour. Asking to combine the emails changes the assignment. |
| Widen | A shared problem now covers more cases. Replace a misleading narrow title. Keep the assignment out of the history. |
| Resume | Restore the earlier subject even when the recent turns omit it. Check that “the file” brings back payroll. |

The runner flags malformed answers, missing titles, length, unexpected transitions and unchanged titles on expected changes. A row without flags still needs a reader. An unchanged broad title may already cover a wider request.

## Try another model or prompt

Only `run` invokes a model. Check the call count with `list`. Repeat `--case` to pick several cases. Omitting it runs the whole set. Each step starts a fresh command using your account. This example uses a signed-in Claude CLI and requests three titles.

```sh
python3 tools/title-eval/run.py run --case workspace-ci \
  --label "Claude Sonnet medium" --out .context/title-eval/trial.jsonl -- \
  claude -p --restricted --strict-mcp-config --setting-sources user \
  --settings '{"disableAllHooks":true,"autoMemoryEnabled":false}' \
  --disable-slash-commands --permission-mode dontAsk --no-chrome \
  --effort medium --system-prompt '{prompt}' --model sonnet --tools '' --no-session-persistence

python3 tools/title-eval/run.py compare tools/title-eval/samples/*.jsonl .context/title-eval/trial.jsonl
```

Supply any text-in, text-out command after `--`. Use an executable on PATH or an absolute path. Each invocation starts in an empty scratch repository. Disable tools and session reuse in the command. A standalone `{prompt}` argument receives the instructions, with JSON input on stdin. Without that argument, both go to stdin, instructions first. Return just the model's JSON answer on stdout.

Use the same invocation when comparing prompts. Record the requested model and effort in the label. The runner cannot verify provider routing. The saved Codex and Antigravity samples used ephemeral Codex threads and separate Antigravity ACP sessions with the instructions supplied separately.

## Extend the cases

Add a short chat or a sequence of workspace snapshots to [cases.py](cases.py). Keep all inputs synthetic. The expected action and subject stay out of the request.

- A chat starts empty. Each call sees up to five completed exchanges in order, its last title, goal, focus, responsibility and up to two earlier assignments. In `pipeline` and `boards`, the windows match from turn six onward. The responsibilities should still differ.
- A workspace starts empty and sees the previous workspace title and a fresh set of generated chat titles, available summaries and starter links. A child points to a local chat label. In `workspace-delegated`, `outside` marks a chat started from another workspace. The request leaves out the other workspace’s details and all transcripts.

Each JSON Lines file stores the label, prompt and case fingerprints, and raw answers. Comparison replays those answers with the current scoring code. Use a new case name for a changed sequence so the old sample remains comparable. Prompt edits get a new fingerprint automatically. Keep new runs in `.context/` unless adding reviewed synthetic samples.
