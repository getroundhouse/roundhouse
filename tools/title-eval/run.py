"""Replay synthetic title checks with a supplied text-in, text-out model command."""

import argparse
from dataclasses import asdict
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from replay import CASES, HERE, PROMPTS, initial, replay


def ask(command, prompt, request):
    # A fresh working directory keeps project instructions and previous calls out of the context.
    scratch = HERE.parents[1] / ".context" / "title-eval"
    scratch.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=scratch) as folder:
        (Path(folder) / ".git").mkdir()
        text = json.dumps(request, ensure_ascii=False)
        args = [prompt if arg == "{prompt}" else arg for arg in command]
        if "{prompt}" not in command:
            text = prompt + "\n\n" + text
        result = subprocess.run(args, cwd=folder, input=text, encoding="utf-8",
                                stdout=subprocess.PIPE, check=True, timeout=120)
        return result.stdout.strip()


def fingerprint(value):
    encoded = json.dumps(value, sort_keys=True, ensure_ascii=False).encode()
    return hashlib.sha256(encoded).hexdigest()


def case_id(name):
    # A later edit to an early turn changes what the model saw even after the turn leaves the window.
    return fingerprint([initial(name), *map(asdict, CASES[name])])


def record(out, label, names, model):
    # Record prompt versions and model answers only. Rebuild the inputs and scores offline.
    header = dict(label=label, prompts={k: fingerprint(v) for k, v in PROMPTS.items()},
                  cases={name: case_id(name) for name in names})
    print(json.dumps(header), file=out, flush=True)
    for name in names:
        for row in replay(name, model):
            entry = dict(case=name, step=row["step"], raw=row["raw"])
            print(json.dumps(entry, ensure_ascii=False), file=out, flush=True)
            print(name, row["step"], row["expected"], row["state"]["current"], *row["flags"], flush=True)


def run(args):
    if not args.command:
        raise ValueError("Supply a model command after --")
    names = list(dict.fromkeys(args.case or CASES))
    print(f"{sum(len(CASES[name]) for name in names)} calls to {args.label}", file=sys.stderr)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    with args.out.open("x", encoding="utf-8") as out:
        record(out, args.label, names, lambda prompt, data: ask(args.command, prompt, data))


def read(path):
    with path.open(encoding="utf-8") as source:
        return restore(source, path)


def restore(source, path):
    header = json.loads(source.readline())
    rows = {}
    for name, version in header["cases"].items():
        if name not in CASES or case_id(name) != version:
            raise ValueError(f"{path} has a different version of {name}")
        steps = iter(range(1, len(CASES[name]) + 1))

        def recorded_answer(_prompt, _request):
            step = next(steps)
            entry = json.loads(source.readline() or "{}")
            if (entry.get("case"), entry.get("step")) != (name, step) or not isinstance(entry.get("raw"), str):
                raise ValueError(f"{path} needs an answer for {name} {step}")
            return entry["raw"]

        for row in replay(name, recorded_answer):
            rows[name, row["step"]] = row
    if source.readline():
        raise ValueError(f"{path} has extra answers")
    return header, rows


def cell(value):
    return str(value).replace("|", "\\|").replace("\n", " ")


def describe(row, memory):
    if row is None:
        return "—"
    words = [row["state"]["current"] or "(untitled)"]
    if row["transition"]:
        words.append(row["transition"])
    words.extend(row["flags"])
    if memory and row["state"].get("responsibility"):
        words.append(row["state"]["responsibility"])
    return " · ".join(words)


def compare(paths, memory):
    runs = [read(path) for path in paths]
    for header, _ in runs:
        versions = ", ".join(f"{k} {v[:8]}" for k, v in header["prompts"].items())
        print(f"{header['label']} ({versions})")
    print()
    print("| Case | Expectation | Subject |", " | ".join(cell(h["label"]) for h, _ in runs), "|")
    print("| --- " * (3 + len(runs)) + "|")
    for name, step in dict.fromkeys(key for _, run in runs for key in run):
        target = CASES[name][step - 1]
        values = [f"{name} {step}", target.expect, target.subject]
        values.extend(describe(run.get((name, step)), memory) for _, run in runs)
        print("| " + " | ".join(map(cell, values)) + " |")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    commands.add_parser("list", help="show cases and call counts offline")
    live = commands.add_parser("run", help="make one model call per step")
    live.add_argument("--case", choices=CASES, action="append", help="repeat to select cases, default all")
    live.add_argument("--label", required=True, help="provider, requested model and effort")
    live.add_argument("--out", type=Path, required=True)
    live.add_argument("command", nargs=argparse.REMAINDER, help="-- PROGRAM [ARG ...]")
    table = commands.add_parser("compare", help="print one or more runs as a Markdown table")
    table.add_argument("--memory", action="store_true", help="show the inferred chat responsibilities")
    table.add_argument("files", nargs="+", type=Path)
    args = parser.parse_args()
    if args.action == "list":
        for name, steps in CASES.items():
            print(f"{name:20} {len(steps):2}   {steps[0].subject}")
        print(f"Total calls per model: {sum(map(len, CASES.values()))}")
    elif args.action == "compare":
        compare(args.files, args.memory)
    else:
        if args.command[:1] == ["--"]:
            args.command.pop(0)
        run(args)


if __name__ == "__main__":
    os.umask(0o077)
    try:
        main()
    except subprocess.CalledProcessError as error:
        sys.exit(f"Model command exited with code {error.returncode}")
    except subprocess.TimeoutExpired:
        sys.exit("Model command timed out")
    except (OSError, ValueError, KeyError) as error:
        sys.exit(str(error))
