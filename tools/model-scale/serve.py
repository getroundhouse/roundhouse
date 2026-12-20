"""Serve a local review of a proposed intelligence scale. Python 3.9+."""

import argparse
import csv
import hashlib
import json
import math
import re
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Lock

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
FILES = {
    "/": (HERE / "index.html", "text/html"),
    "/editor.js": (HERE / "editor.js", "text/javascript"),
    "/style.css": (HERE / "style.css", "text/css"),
    "/icon.png": (ROOT / "site/assets/favicon.png", "image/png"),
}
METRICS = ("index", "repo_qa", "frontiercode", "terminal_bench", "usd_per_task", "seconds")


def choice(row):
    return row["agent"], row["model"], row["effort"]


def load_evidence(path):
    if not path:
        return []
    seen = set()
    results = []
    with path.open(encoding="utf-8-sig", newline="") as f:
        for row in csv.DictReader(f):
            if not row["index"]:
                continue
            if row["effort"] == "Xhigh":
                row["effort"] = "Extra high"
            key = choice(row)
            if key in seen:
                raise ValueError(f"Ambiguous benchmark result for {key}")
            seen.add(key)
            values = {k: float(row[k]) for k in METRICS}
            if not all(math.isfinite(v) and v >= 0 for v in values.values()):
                raise ValueError(f"Invalid measurements for {key}")
            results.append(dict(zip(("agent", "model", "effort"), key), **values))
    return results


def validate(scale, catalog):
    valid = {(m["agent"], m["model"], e) for m in catalog for e in m["efforts"]}
    levels = scale["levels"]
    start = scale["start"]
    if not isinstance(levels, list) or not 3 <= len(levels) <= 7:
        raise ValueError("Use three to seven levels.")
    if type(start) is not int or not 1 <= start <= len(levels):
        raise ValueError("Choose a starting level.")
    if not isinstance(scale["notes"], str):
        raise ValueError("Notes must be text.")
    used = set()
    for level in levels:
        if not all(isinstance(level[k], str) for k in ("title", "description", "why", "notes")):
            raise ValueError("Invalid level text.")
        if not level["title"].strip() or not isinstance(level["choices"], list) or not level["choices"]:
            raise ValueError("Give each level a title and at least one model.")
        for row in level["choices"]:
            key = choice(row)
            if key not in valid or key in used:
                raise ValueError(f"Unknown or repeated choice {key}")
            used.add(key)


def revision(path):
    return hashlib.sha256(path.read_bytes()).hexdigest() if path.exists() else "new"


def load(path):
    return json.loads(path.read_text(encoding="utf-8")) if path else None


def handler(config, output):
    # A browser may open several connections in advance. Serialize only the file operations.
    lock = Lock()

    class Review(BaseHTTPRequestHandler):
        def respond(self, code, data, mime="application/json"):
            if mime == "application/json":
                data = json.dumps(data).encode()
            self.send_response(code)
            self.send_header("Content-Type", mime)
            self.send_header("Content-Length", str(len(data)))
            self.send_header("Cache-Control", "no-store")
            self.send_header("X-Content-Type-Options", "nosniff")
            self.send_header("Referrer-Policy", "no-referrer")
            self.send_header("Content-Security-Policy", "default-src 'self'; frame-ancestors 'none'; base-uri 'none'")
            self.end_headers()
            self.wfile.write(data)

        def local(self):
            host = f"127.0.0.1:{self.server.server_port}"
            return self.headers.get("Host") == host and self.headers.get("Origin", f"http://{host}") == f"http://{host}"

        def do_GET(self):
            if not self.local():
                return self.send_error(403)
            if self.path == "/review":
                with lock:
                    saved = load(output) if output.exists() else None
                    current = revision(output)
                return self.respond(200, dict(config, saved=saved, revision=current))
            if self.path not in FILES:
                return self.send_error(404)
            path, mime = FILES[self.path]
            self.respond(200, path.read_bytes(), mime)

        def do_POST(self):
            if (self.path != "/review" or not self.local() or not self.headers.get("Origin")
                    or self.headers.get_content_type() != "application/json"):
                return self.send_error(403)
            try:
                size = int(self.headers.get("Content-Length", "0"))
                if not 0 < size <= 262144:
                    return self.send_error(413)
                body = json.loads(self.rfile.read(size))
                validate(body["scale"], config["catalog"])
                with lock:
                    if body["revision"] != revision(output):
                        return self.respond(409, "Another tab saved a review. Copy your changes before reloading.")
                    output.parent.mkdir(parents=True, exist_ok=True)
                    tmp = output.with_suffix(".tmp")
                    tmp.write_text(json.dumps(body["scale"], indent=2) + "\n", encoding="utf-8")
                    tmp.replace(output)
                    current = revision(output)
            except (KeyError, TypeError, ValueError, RecursionError):
                return self.respond(400, "Check that each level has a title and a unique choice.")
            except OSError:
                return self.respond(500, "Couldn’t write the review. Download a copy to keep your changes.")
            self.respond(200, current)

    return Review


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=0)
    parser.add_argument("--session", default="draft", help="Local review folder name")
    parser.add_argument("--catalog", type=Path, default=HERE / "catalog.json")
    parser.add_argument("--proposal", type=Path, default=HERE / "proposal.json")
    parser.add_argument("--previous", type=Path, help="Optional answers from the original questionnaire")
    parser.add_argument("--evidence", type=Path, help="Optional coding agent results CSV")
    parser.add_argument("--source", default="Artificial Analysis Coding Agent Index", help="Index version and date")
    args = parser.parse_args()
    if not re.fullmatch(r"[a-zA-Z0-9_-]+", args.session):
        parser.error("Use letters, numbers, underscores or dashes for the session.")
    output = ROOT / ".context/model-scale" / args.session / "review.json"
    try:
        config = dict(catalog=load(args.catalog), proposal=load(args.proposal), previous=load(args.previous),
                      evidence=load_evidence(args.evidence), source=args.source, session=args.session)
        validate(config["proposal"], config["catalog"])
        if output.exists():
            validate(load(output), config["catalog"])
    except (KeyError, ValueError, TypeError, OSError) as error:
        parser.error(f"{error} Check the inputs or choose a new --session.")
    with ThreadingHTTPServer(("127.0.0.1", args.port), handler(config, output)) as server:
        print(f"http://127.0.0.1:{server.server_port}/", flush=True)
        print(f"Saving to {output.relative_to(ROOT)}", flush=True)
        server.serve_forever()


if __name__ == "__main__":
    main()
