# Review the intelligence scale

Run `python3 -B tools/model-scale/serve.py` from the worktree root with Python 3.9 or newer. Open the loopback URL it prints. The editor works offline with the included [catalog](catalog.json) and [proposal](proposal.json).

- Star a model to make it the default for its level. Click the model to replace it. Choosing a combination already in use swaps the two positions.
- Open a level to edit its description, compare all choices, change fallback order and leave notes. Each column shows its first choice. The small count opens the rest.
- **Preview agents** shows which choices survive when someone has only a subset of agents enabled. **New workspaces** sets the starting level in the review.
- **Save review** writes `.context/model-scale/draft/review.json` in this checkout. Save before leaving. Unsaved edits can be recovered in the same browser at the same address. The editor never writes app settings.

## Check the recommendation

Use **Preview agents** to check each agent alone and in combination. Run `cargo test --locked -p hub --lib store::model_preferences` to compare the [hub’s recommendation](../../crates/hub/src/store/model_preferences/rows.rs) with the proposal, including the fallback order and starting level. Claude Code version names in this review identify the versions compared. The recommendation follows the configured aliases `sonnet` and `opus`. It leaves out Fable, which Opus 5.6 outscores at the same effort, and Max, whose extra cost outweighs its gains.

## Another review

Use a fresh `--session` name for each review. Reopening one loads its saved answers. Use one server per session. A saved review or downloaded JSON can supply the next proposal. The first choice at each level is its default. The remaining choices are in fallback order. Update the rationale in `why` when you prepare a new proposal.

```sh
python3 -B tools/model-scale/serve.py --session next \
  --proposal .context/model-scale/draft/review.json \
  --evidence .context/model-scale/results.csv \
  --source "Artificial Analysis Coding Agent Index v2.1"
```

All inputs are optional. Use `--catalog` with a new list of models and supported efforts when the agents change. To compare an earlier questionnaire, pass `--previous` with a JSON file containing a one-based `start`, `notes` and a `levels` array of individual choices. Each choice has `agent`, `model` and `effort`.

The optional CSV uses these headers.

```csv
agent,model,effort,index,repo_qa,frontiercode,terminal_bench,usd_per_task,seconds
```

Supply one row per measured agent, model and effort. Use the same names as the catalog. The importer accepts Xhigh for Extra high. Leave the index blank for missing results. Use scores on a 0–100 scale, mean API cost per task in USD and mean agent runtime in seconds. Include the version and date in `--source`.

The included scale starts at level 4. Compare intelligence and cost within each provider using the [Artificial Analysis Intelligence Index](https://artificialanalysis.ai/methodology/intelligence-benchmarking). Consider work outside coding as well. Use the [Coding Agent Index](https://artificialanalysis.ai/agents/coding-agents) as a second check and label the source when importing results. Keep benchmark data and individual answers local. Export a copy before archiving the worktree if you want to keep a review.

Run `python3 -B tools/model-scale/test_serve.py` to check the sample proposal, validation, data import and local saves.
