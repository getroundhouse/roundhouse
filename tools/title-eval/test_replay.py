import io
import json
import unittest
from contextlib import redirect_stdout
from unittest.mock import patch

import run
from cases import CHATS, WORKSPACES
from replay import CASES, HERE, PROMPTS, context, initial, parse, replay


def answer(title, goal, move="same"):
    return json.dumps(dict(chat=title, goal=goal, focus=None, transition=move))


class Cases(unittest.TestCase):
    def test_the_model_only_gets_the_window_and_its_generated_state(self):
        for name, steps in CASES.items():
            with self.subTest(name=name):
                calls = []

                def ask(prompt, data):
                    calls.append((prompt, data))
                    if name in WORKSPACES:
                        return '{"workspace":"Test workspace"}'
                    return answer("Test chat", "Generated goal")

                rows = list(replay(name, ask))
                self.assertEqual(len(rows), len(steps))
                self.assertEqual(steps[0].expect, "start")
                self.assertTrue(all(t.expect in {"hold", "widen", "switch", "resume"} for t in steps[1:]))
                for i, (prompt, data) in enumerate(calls):
                    self.assertEqual(data["current"], rows[i - 1]["state"]["current"] if i else None)
                    if name in CHATS:
                        self.assertEqual(prompt, PROMPTS["chat"])
                        self.assertEqual(set(data), {"current", "goal", "focus", "earlier_goals",
                                                      "responsibility", "started_by", "turns"})
                        self.assertEqual(data["responsibility"], "Generated goal" if i else None)
                        self.assertEqual(data["turns"], [dict(user=t.user, assistant=t.assistant)
                                                         for t in steps[max(0, i - 4):i + 1]])
                        for pair in data["turns"]:
                            self.assertLessEqual(len(pair["user"]) + len(pair["assistant"]),
                                                 1400 if pair is data["turns"][-1] else 650)
                    else:
                        self.assertEqual(prompt, PROMPTS["workspace"])
                        self.assertEqual(set(data), {"current", "chats"})
                        for chat in data["chats"]:
                            self.assertEqual(set(chat), {"title", "summary", "started_by", "label"})

    def test_the_two_assignments_are_distinguishable_only_from_memory_after_turn_five(self):
        self.assertNotEqual(context("pipeline", 4), context("boards", 4))
        for i in (5, 6, 7):
            self.assertEqual(context("pipeline", i), context("boards", i))
        self.assertNotIn("payroll", json.dumps(context("payroll", 6)).lower())

    def test_samples_replay_without_a_provider(self):
        samples = sorted((HERE / "samples").glob("*.jsonl"))
        self.assertTrue(samples)
        for sample in samples:
            with self.subTest(sample=sample.name):
                header, rows = run.read(sample)
                self.assertTrue(rows)
                self.assertEqual(len(rows), sum(len(CASES[name]) for name in header["cases"]))

    def test_payroll_is_restored_after_the_opening_has_left_the_window(self):
        _, rows = run.read(HERE / "samples" / "codex.jsonl")
        self.assertEqual(rows["payroll", 7]["state"]["responsibility"],
                         rows["payroll", 1]["state"]["responsibility"])
        self.assertEqual(rows["payroll", 7]["transition"], "resume_1")


class Memory(unittest.TestCase):
    def test_the_hub_and_the_eval_read_the_same_answers(self):
        state = initial("downloads")
        for line in (HERE / "answers.jsonl").read_text(encoding="utf-8").splitlines():
            case = json.loads(line)
            with self.subTest(raw=case["raw"]):
                if "task" in case:
                    state, _ = parse(case["raw"], "chat", state)
                    self.assertEqual(state, case["task"] | dict(current=case["chat"], started_by=state["started_by"]))
                elif "workspace" in case and not case.get("invalid"):
                    updated, _ = parse(case["raw"], "workspace", initial("workspace-csv"))
                    self.assertEqual(updated["current"], case["workspace"])
                else:
                    with self.assertRaises(ValueError):
                        parse(case["raw"], "workspace" if "workspace" in case else "chat", state)

    def test_a_bad_answer_leaves_the_last_good_state_for_the_next_turn(self):
        for bad in ("not json", "{}", '{"workspace":null}', answer(None, "Unknown", "resume_1"),
                    answer("Other work", None, "new"), answer(None, None, "same")):
            with self.subTest(bad=bad):
                replies = iter([answer("Orders CSV", "Orders"), bad, answer(None, "Orders")])
                first, invalid, recovery = replay("downloads", lambda *_: next(replies))
                self.assertTrue(invalid["flags"])
                self.assertEqual(first["state"], invalid["state"])
                self.assertEqual(recovery["request"]["current"], "Orders CSV")
                self.assertEqual(recovery["flags"], ["unchanged title", "unexpected same"])

    def test_a_hold_can_change_wording_and_a_side_question_should_not_start_a_new_assignment(self):
        replies = iter([answer("CI feasibility", "Faster CI"), answer("CI plan", "Plan faster CI", "refine"),
                        answer(None, "Build time"), answer("Board tests", "New work", "new"),
                        answer(None, "New work")])
        rows = list(replay("ci-phases", lambda *_: next(replies)))
        self.assertEqual(rows[1]["flags"], [])
        self.assertEqual(rows[2]["state"]["current"], "CI plan")
        self.assertEqual(rows[2]["state"]["responsibility"], "Plan faster CI")
        self.assertEqual(rows[3]["flags"], ["unexpected new"])

    def test_a_workspace_can_keep_its_title_with_null(self):
        replies = iter(['{"workspace":"CSV export"}', '```json\n{"workspace":null}\n```', '{"workspace":null}'])
        _, hold, widen = replay("workspace-csv", lambda *_: next(replies))
        self.assertEqual(hold["flags"], [])
        self.assertEqual(widen["request"]["current"], "CSV export")
        self.assertEqual(widen["flags"], ["unchanged title"])


class Recordings(unittest.TestCase):
    def test_replay_rejects_a_partial_run_or_an_edit_to_the_input(self):
        data = io.StringIO()
        with redirect_stdout(io.StringIO()):
            run.record(data, "example", ["workspace-ci"], lambda *_: '{"workspace":"CI speed"}')
        lines = data.getvalue().splitlines(keepends=True)
        with self.assertRaises(ValueError):
            run.restore(io.StringIO("".join(lines[:-1])), "partial")
        with patch.dict(CASES, {"workspace-ci": CASES["workspace-ci"][1:]}):
            with self.assertRaises(ValueError):
                run.restore(io.StringIO(data.getvalue()), "different")
