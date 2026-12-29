"""Run a sequence once, carrying only that run's generated state between calls."""

import json
import re
from pathlib import Path

from cases import CHATS, WORKSPACES

HERE = Path(__file__).resolve().parent
PROMPTS = {name: (HERE / f"{name}.txt").read_text(encoding="utf-8").strip() for name in ("chat", "workspace")}
CASES = {name: case.turns for name, case in CHATS.items()} | WORKSPACES


def initial(name):
    if name in WORKSPACES:
        return {"current": None}
    return dict(current=None, goal=None, focus=None, earlier_goals=[], responsibility=None,
                started_by=CHATS[name].started_by)


def context(name, index):
    if name in WORKSPACES:
        return {"chats": WORKSPACES[name][index].chats}
    # Keep fixture turns short so a change to the text never silently changes what the model sees.
    turns = CHATS[name].turns[max(0, index - 4):index + 1]
    return {"turns": [dict(user=t.user, assistant=t.assistant) for t in turns]}


def advance(state, answer):
    title = answer["chat"] or state["current"]
    move = answer["transition"]
    history = state["earlier_goals"].copy()
    saved = state["responsibility"]
    if move == "same":
        saved = saved or answer["goal"]
    elif move == "refine":
        saved = answer["goal"]
    else:
        if move == "new":
            saved = answer["goal"]
        else:
            position = int(move[-1]) - 1
            if position >= len(history):
                raise ValueError("Missing assignment for " + move)
            saved = history.pop(position)
        if state["responsibility"]:
            history.insert(0, state["responsibility"])
        history = list(dict.fromkeys(x for x in history if x != saved))[:2]
    return dict(current=title, goal=answer["goal"], focus=answer["focus"], earlier_goals=history,
                responsibility=saved, started_by=state["started_by"])


# Match protocol's one_line and Title::from_first_line, including the cut at a word.
HIDDEN = re.compile(r"[\x00-\x08\x0e-\x1f\x7f-\x84\x86-\x9f\u061c\u200b\u200e\u200f"
                    r"\u202a-\u202e\u2060-\u2064\u2066-\u2069\ufeff]")


def one_line(text, limit):
    return " ".join(HIDDEN.sub("", text).split())[:limit].rstrip()


def title(text):
    lines = (" ".join(part.split()) for part in HIDDEN.sub("", text).splitlines())
    line = next((part for part in lines if part), "")
    if not line:
        raise ValueError("Empty title")
    if len(line) <= 48:
        return line
    return line[:48].rsplit(" ", 1)[0] + "…"


def parse(raw, kind, state):
    if len(raw.encode()) > 16 * 1024:
        raise ValueError("Answer exceeds 16 KiB")
    fence = re.fullmatch(r"```(?:json)?\s*(.*?)\s*```", raw.strip(), re.S)
    answer = json.loads(fence[1] if fence else raw)
    fields = {"workspace"} if kind == "workspace" else {"chat", "goal", "focus", "transition"}
    if not isinstance(answer, dict) or set(answer) != fields:
        raise ValueError("Expected fields " + ", ".join(sorted(fields)))
    for k, value in answer.items():
        if value is not None and (not isinstance(value, str) or value.strip().lower() in ("", "null")):
            raise ValueError(f"Expected text or null in {k}")
    if answer[kind] is not None:
        answer[kind] = title(answer[kind])
    if kind == "workspace":
        return {"current": answer["workspace"] or state["current"]}, None
    answer["goal"] = one_line(answer["goal"] or "", 360)
    if answer["focus"] is not None:
        answer["focus"] = one_line(answer["focus"], 160)
    move = answer["transition"]
    if move not in ("same", "refine", "new", "resume_1", "resume_2"):
        raise ValueError("Unknown transition")
    if not answer["goal"]:
        raise ValueError("Missing goal for " + move)
    return advance(state, answer), move


def flags(expect, before, after, move):
    """Mechanical checks cannot tell whether a title still names the intended work."""
    title = after["current"]
    if not title:
        yield "missing title"
    elif not 2 <= len(title.split()) <= 6:
        yield "title length"
    if expect in ("switch", "resume", "widen") and before["current"] == title:
        yield "unchanged title"
    if move is None:
        return
    if not after["responsibility"]:
        yield "missing responsibility"
    allowed = {
        "start": ("same",),
        "hold": ("same", "refine"),
        "switch": ("new",),
        "resume": ("resume_1", "resume_2"),
        "widen": ("refine",),
    }
    if move not in allowed[expect]:
        yield f"unexpected {move}"


def replay(name, ask):
    kind = "workspace" if name in WORKSPACES else "chat"
    state = initial(name)
    for index, step in enumerate(CASES[name]):
        request = state | context(name, index)
        raw = ask(PROMPTS[kind], request)
        try:
            after, move = parse(raw, kind, state)
        except ValueError as error:
            # Preserve the last good state so the next turn can recover without a retry.
            after, move, issues = state, None, [f"invalid response ({error})"]
        else:
            issues = list(flags(step.expect, state, after, move))
        yield dict(case=name, step=index + 1, expected=step.expect, subject=step.subject, request=request,
                   raw=raw, state=after, transition=move, flags=issues)
        state = after
