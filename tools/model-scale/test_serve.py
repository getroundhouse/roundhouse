from contextlib import closing
import copy
import http.client
import json
import tempfile
import unittest
from pathlib import Path
from threading import Thread

import serve


class ReviewTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.output = Path(temp.name) / "review.json"
        self.catalog = serve.load(serve.HERE / "catalog.json")
        self.proposal = serve.load(serve.HERE / "proposal.json")

    def test_every_choice_in_the_proposal_is_available_and_used_once(self):
        serve.validate(self.proposal, self.catalog)

    def test_empty_levels_unsupported_efforts_and_repeated_choices_are_rejected(self):
        for invalid in ("empty", "unknown", "duplicate", "start"):
            with self.subTest(invalid=invalid):
                scale = copy.deepcopy(self.proposal)
                rows = scale["levels"]
                if invalid == "empty":
                    rows[0]["choices"] = []
                elif invalid == "unknown":
                    rows[0]["choices"][0]["effort"] = "Unknown"
                elif invalid == "duplicate":
                    rows[1]["choices"].append(rows[0]["choices"][0])
                else:
                    scale["start"] = 0
                with self.assertRaises(ValueError):
                    serve.validate(scale, self.catalog)

    def test_missing_scores_stay_missing_and_efforts_match_by_agent(self):
        path = self.output.with_name("metrics.csv")
        path.write_text(
            "agent,model,effort,index,repo_qa,frontiercode,terminal_bench,usd_per_task,seconds\n"
            "First,Sample,Xhigh,50,42,48,60,1.15,100\n"
            "Second,Sample,Xhigh,,,,,,\n"
        )
        results = serve.load_evidence(path)
        self.assertEqual([serve.choice(r) for r in results], [("First", "Sample", "Extra high")])
        self.assertEqual(results[0]["usd_per_task"], 1.15)

    def test_another_tab_and_a_foreign_origin_cannot_overwrite_a_review(self):
        config = dict(catalog=self.catalog, proposal=self.proposal)
        server = serve.ThreadingHTTPServer(("127.0.0.1", 0), serve.handler(config, self.output))
        self.addCleanup(server.server_close)
        Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.shutdown)
        host = f"127.0.0.1:{server.server_port}"

        def request(method, scale=None, revision="new", origin="http://" + host):
            with closing(http.client.HTTPConnection(host, timeout=3)) as connection:
                data = json.dumps(dict(scale=scale, revision=revision)) if scale else None
                headers = {"Origin": origin, "Content-Type": "application/json"}
                connection.request(method, "/review", data, headers)
                response = connection.getresponse()
                return response.status, response.read()

        draft = copy.deepcopy(self.proposal)
        draft["notes"] = "First review"
        code, body = request("POST", draft)
        self.assertEqual(code, 200)
        current = json.loads(body)
        self.assertEqual(request("POST", self.proposal)[0], 409)
        self.assertEqual(request("POST", self.proposal, current, "https://example.com")[0], 403)
        data = json.loads(request("GET")[1])
        self.assertEqual(data["saved"], draft)
        self.assertEqual(data["proposal"], self.proposal)
        self.assertEqual(request("POST", self.proposal, current)[0], 200)
        self.assertEqual(serve.load(self.output), self.proposal)


if __name__ == "__main__":
    unittest.main()
