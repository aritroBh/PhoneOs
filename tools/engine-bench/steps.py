"""steps.py JARVIS_SIM TASKS COUNT > steps.jsonl: picks COUNT steps out of a scripted run of
Jarvis's tasks (TASKS: builtin or everyday), from the shortest screens to the longest one, each
with the grammar the core sends. Each is a whole prompt: the app's sessions go on in one
conversation, whose later turns mean nothing alone."""

import http.server
import json
import subprocess
import sys
import threading

sim, tasks, count = sys.argv[1], sys.argv[2], int(sys.argv[3])


def grammar():
    """Asks the simulator to use a model that writes down what it is sent."""
    seen = []

    class Model(http.server.BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def do_POST(self):
            seen.append(json.loads(self.rfile.read(int(self.headers["Content-Length"])))["grammar"])
            # The first request only checks that grammars are enforced: it allows <00> to <99>.
            text = "<42>" if len(seen) == 1 else '{"action":"fail","reason":"seen"}'
            data = json.dumps({"choices": [{"message": {"content": text}}]}).encode()
            self.send_response(200)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    server = http.server.HTTPServer(("127.0.0.1", 0), Model)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    subprocess.run([sim, "eval", "builtin", "--filter", "wifi_off", "--gbnf", "--model", "x",
                    "--model-url", "http://127.0.0.1:%d/v1" % server.server_port], check=True, stdout=subprocess.DEVNULL)
    return seen[1]


core = grammar()
steps = []
run = subprocess.run([sim, "eval", tasks, "--json", "--whole-prompts"], check=True, capture_output=True, text=True).stdout
for line in run.splitlines():
    row = json.loads(line)
    for user in row.get("transcript", {}).get("prompts", []):
        steps.append({"task": row["id"], "system": row["transcript"]["system"], "user": user, "max_tokens": 256, "grammar": core})
steps.sort(key=lambda s: (len(s["user"]), s["user"]))
for i in range(count):
    print(json.dumps(steps[round(i * (len(steps) - 1) / (count - 1))]))
