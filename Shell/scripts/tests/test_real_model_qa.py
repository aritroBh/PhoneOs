#!/usr/bin/env python3
"""Runs the real real-model-qa.sh and real-model-host.py from the first download to the results
table, with stand-ins for macOS's commands, for sim-qa.sh, for llama-server and for the model, on
Linux and on a Mac:

    python3 Shell/scripts/tests/test_real_model_qa.py

A Mac in CI is scarce and a try takes the better part of an hour: what can go wrong in the script
itself has to go wrong here. What is checked: both kinds of Mac, from an empty cache and from a
full one; a download with another content is not used; the server listens on 127.0.0.1 only, is up
while the tests run and gone afterwards; the exit code is that of the tests, and the results are
there even when a test failed; everything runs under the bash 3.2 of macOS (on a Mac the tests use
/bin/bash; elsewhere JARVIS_TEST_BASH names one).

The stand-ins are this file too (`--as TOOL`).
"""
import hashlib
import io
import json
import os
import platform
import re
import shutil
import signal
import socket
import subprocess
import sys
import tarfile
import tempfile
import time
import unittest

HERE = os.path.dirname(os.path.realpath(__file__))
SCRIPTS = os.path.dirname(HERE)
BASH = os.environ.get("JARVIS_TEST_BASH") or ("/bin/bash" if platform.system() == "Darwin" else shutil.which("bash"))
UDID = "11111111-2222-3333-4444-555555555555"
RUNNER = "dev.jarvis.app.uitests.xctrunner"


# ---------------------------------------------------------------- the stand-ins
def put(path, content, program=False):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(content if isinstance(content, bytes) else content.encode())
    if program:
        os.chmod(path, 0o755)


def read(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


def program(tool):
    return f'#!{sys.executable}\nimport os, sys\nos.execv(sys.executable, [sys.executable, "-I", {os.path.realpath(__file__)!r}, "--as", "{tool}"] + sys.argv[1:])\n'


def note(tool, args):
    with open(os.path.join(os.environ["FAKE_ROOT"], "calls.log"), "a", encoding="utf-8") as f:
        f.write(tool + " " + " ".join(args) + "\n")


def after(args, name):
    return args[args.index(name) + 1] if name in args else None


def uname(args):
    print("Darwin" if args == ["-s"] else os.environ["FAKE_ARCH"])


def shasum(args):
    for path in args[2:]:
        with open(path, "rb") as f:
            print(hashlib.sha256(f.read()).hexdigest() + "  " + path)


def curl(args):
    """Serves the two downloads; asks the stand-in server for real."""
    url = next(a for a in args if a.startswith("http"))
    out = after(args, "-o")
    if out:
        note("curl", [url])
        shutil.copyfile(os.path.join(os.environ["FAKE_ROOT"], "github" if "github.com" in url else "huggingface"), out)
        return
    host, port = re.match(r"http://([^:/]+):(\d+)", url).groups()
    try:
        with socket.create_connection((host, int(port)), timeout=2) as s:
            s.sendall(b"GET /health HTTP/1.0\r\n\r\n")
            answer = b""
            while True:
                part = s.recv(4096)
                if not part:
                    break
                answer += part
        print(answer.split(b"\r\n\r\n", 1)[1].decode())
    except OSError:
        sys.exit(7)


def sysctl(args):
    print((3 if os.environ["FAKE_ARCH"] == "arm64" else 4) if "hw.ncpu" in args else 1)


def xcrun(args):
    note("xcrun", args)
    if args[:2] == ["simctl", "listapps"]:
        print("".join('    "%s" =     {\n        ApplicationType = System;\n    };\n' % a for a in ("com.apple.mobilecal", "com.apple.reminders")))
    if args[:4] == ["simctl", "list", "devices", "available"]:
        print(f"    iPhone 17 Pro Max ({UDID}) (Booted)")


def plist_buddy(args):
    note("PlistBuddy", args)
    if args[1] == "Print :CFBundleIdentifier":
        print(RUNNER)
    elif args[1].startswith("Print :"):
        sys.exit("Does Not Exist")


def plutil(_):
    print('"CFBundleIdentifier" => "%s"' % RUNNER)


def git(args):
    if "rev-parse" in args:
        script = read(os.path.join(os.environ["FAKE_ROOT"], "Shell/scripts/real-model-qa.sh"))
        print(re.search(r"^commit=(\w+)$", script, re.M).group(1))
    if "log" in args:
        print("commit 0123abc of a day")


def cmake(args):
    note("cmake", args)
    if "--build" in args:
        put(os.path.join(after(args, "--build"), "bin/llama-server"), program("llama-server"), program=True)


def llama_server(args):
    if "--version" in args:
        print("version: a stand-in", file=sys.stderr)
        return
    from http.server import BaseHTTPRequestHandler, HTTPServer
    note("llama-server", args)
    stuck = "--gpu-layers" in args and os.environ.get("FAKE_GPU_STUCK") == "1"
    if stuck:
        signal.signal(signal.SIGTERM, signal.SIG_IGN)

    class Answers(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def answer(self, body):
            data = json.dumps(body).encode()
            self.send_response(200)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def do_GET(self):
            self.answer({"status": "ok"})

        def do_POST(self):
            self.rfile.read(int(self.headers["Content-Length"]))
            # Two threads are the fastest here.
            time.sleep(60 if stuck else 0 if "--threads" in args and after(args, "--threads") == "2" else 0.3)
            slow = 2.0 if "--gpu-layers" in args else 1.0  # the GPU is the slower one here
            self.answer({
                "choices": [{"message": {"content": '{"thought":"x","action":"done","summary":"y"}'}, "finish_reason": "stop"}],
                "usage": {"prompt_tokens": 900, "completion_tokens": 30, "total_tokens": 930},
                "timings": {"prompt_n": 300, "cache_n": 600, "prompt_ms": 3000.0 * slow, "prompt_per_second": 100.0 / slow,
                            "predicted_n": 30, "predicted_ms": 1500.0 * slow, "predicted_per_second": 20.0 / slow},
            })

    HTTPServer((after(args, "--host"), int(after(args, "--port"))), Answers).serve_forever()


def sim_qa(args):
    """Builds nothing. A test run leaves the results the export would leave."""
    note("sim-qa", args)
    root, out = os.environ["FAKE_ROOT"], after(args, "--out")
    put(os.path.join(out, "device.txt"), f"iPhone 17 Pro Max|26.5|{UDID}\n")
    if "--build-only" in args:
        put(os.path.join(root, "Shell/build/DerivedData/Build/Products/Debug-iphonesimulator/JarvisUITests-Runner.app/Info.plist"), "")
        return
    if "JarvisUITests/RealModelFirstOpening" in args:
        note("opened", os.environ["TEST_RUNNER_JARVIS_FIRST_APPS"].split())
        sys.exit(65 if os.environ.get("FAKE_APPS_ASK") == "1" else 0)
    names = ("URL", "NAME", "UNTIL")
    note("tests", [f"{n}={os.environ.get('TEST_RUNNER_JARVIS_MODEL_' + n)}" for n in names])
    host, port = re.match(r"http://([^:/]+):(\d+)", os.environ["TEST_RUNNER_JARVIS_MODEL_URL"]).groups()
    socket.create_connection((host, int(port)), timeout=2).close()
    failed = os.environ.get("FAKE_TESTS_FAIL") == "1"
    refusal = "Blocked: the owner did not allow it."
    row = {"name": "read-a-page", "test": "testReadAPage", "words": "What does it cost?",
           "end": "stopped by Jarvis" if failed else "finished", "why": refusal if failed else "",
           "evidence": "the page says 34.90", "status": "blocked" if failed else "success",
           "summary": refusal if failed else "34.90 euros", "steps": 3, "model_calls": 4, "ios": "26.5", "questions": [],
           "ms": {"model": 60000, "runner": 6000, "core": 9.0, "slowest_core_step": 4.0, "first_action": 9000, "whole": 70000}}
    whole = {"name": "product-first-run", "test": "testFromJustInstalled", "words": "Open Settings", "end": "finished", "why": "",
             "evidence": "iOS says 26.5", "status": "Done",
             "summary": "26.5", "steps": 5, "ios": "26.5", "ms": {"whole": 240000, "first_action": 9000},
             "questions": [{"category": "First time in this app", "app": "Settings", "summary": "Let Jarvis act in Settings?", "approved": True}]}
    # As Xcode 27 writes it: two tests with a result, one that did not begin, one that broke.
    at, name = "/x/RealTaskSupport.swift:20: ", "-[JarvisUITests.RealModelAgentTests %s]"
    put(os.path.join(out, "xcodebuild-test.log"), "\n".join(
        [f"Test Case '{name % t}' started." for t in ("testReadAPage", "testRenameContact", "testAddContact")]
        + [f"{at}{name % 'testRenameContact'} : Test skipped - not started: the time given to this run is used up",
           f"{at}error: {name % 'testAddContact'} : failed - contacts could not be read"]) + "\n")
    folder = os.path.join(out, "attachments")
    put(os.path.join(folder, "1.json"), json.dumps(row))
    put(os.path.join(folder, "2.json"), json.dumps(whole))
    put(os.path.join(folder, "manifest.json"), json.dumps([{"attachments": [
        {"exportedFileName": "1.json", "suggestedHumanReadableName": "real-read-a-page.real-task_0_A.json"},
        {"exportedFileName": "2.json", "suggestedHumanReadableName": "real-product-first-run.real-task_0_B.json"}]}]))
    sys.exit(65 if failed else 0)


TOOLS = {"uname": uname, "shasum": shasum, "curl": curl, "sysctl": sysctl, "xcrun": xcrun, "PlistBuddy": plist_buddy,
         "plutil": plutil, "git": git, "cmake": cmake, "llama-server": llama_server, "sim-qa.sh": sim_qa}


# ---------------------------------------------------------------- the tests
class RealModelScript(unittest.TestCase):
    def setUp(self):
        self.root = tempfile.mkdtemp(prefix="jarvis-real-model-")
        self.addCleanup(shutil.rmtree, self.root, ignore_errors=True)
        model = b"GGUF, a stand-in"
        put(os.path.join(self.root, "huggingface"), model)
        put(os.path.join(self.root, "github"), self.release())
        # The script as it is, but for the hashes of the two downloads and the one command it
        # calls by its full path.
        script = read(os.path.join(SCRIPTS, "real-model-qa.sh"))
        for name, content in (("release_sha=", self.release()), ("Qwen3.5-4B-Q4_K_M.gguf 2740937888 ", model)):
            script, n = re.subn(re.escape(name) + r"[0-9a-f]{64}", name + hashlib.sha256(content).hexdigest(), script)
            self.assertEqual(n, 1, name)
        self.script = os.path.join(self.root, "Shell/scripts/real-model-qa.sh")
        put(self.script, script.replace("/usr/libexec/PlistBuddy", "PlistBuddy"))
        shutil.copy(os.path.join(SCRIPTS, "real-model-host.py"), os.path.dirname(self.script))
        put(os.path.join(os.path.dirname(self.script), "sim-qa.sh"), program("sim-qa.sh"), program=True)
        for tool in TOOLS:
            if tool not in ("sim-qa.sh", "llama-server"):
                put(os.path.join(self.root, "bin", tool), program(tool), program=True)
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            self.port = s.getsockname()[1]
        self.out = os.path.join(self.root, "Shell/build/real-model")

    @staticmethod
    def release():
        """The release file for Apple silicon: the server in a folder of its own."""
        data, server = io.BytesIO(), program("llama-server").encode()
        with tarfile.open(fileobj=data, mode="w:gz", format=tarfile.USTAR_FORMAT) as archive:
            entry = tarfile.TarInfo("llama-b13705/llama-server")
            entry.size, entry.mode = len(server), 0o755
            archive.addfile(entry, io.BytesIO(server))
        # The time in gzip's header would give every call another hash.
        packed = bytearray(data.getvalue())
        packed[4:8] = bytes(4)
        return bytes(packed)

    def run_script(self, *args, arch="arm64", expect=0, **more):
        environment = {"PATH": os.path.join(self.root, "bin") + ":/usr/bin:/bin:/usr/sbin:/sbin", "HOME": self.root,
                       "FAKE_ROOT": self.root, "FAKE_ARCH": arch, "JARVIS_MODEL_CACHE": os.path.join(self.root, "cache"),
                       "JARVIS_MODEL_PORT": str(self.port), **more}
        done = subprocess.run([BASH, self.script, *args], env=environment, capture_output=True, text=True, timeout=60)
        self.assertEqual(done.returncode, expect, done.stdout + done.stderr)
        return done.stdout + done.stderr

    def calls(self, tool):
        log = os.path.join(self.root, "calls.log")
        return [line for line in read(log).splitlines() if line.startswith(tool + " ")] if os.path.exists(log) else []

    def assert_no_server(self):
        # The script waits for its server to end before it does.
        with socket.socket() as s:
            self.assertNotEqual(s.connect_ex(("127.0.0.1", self.port)), 0, "a server outlived the script")

    def test_apple_silicon_from_an_empty_cache_to_the_results(self):
        self.run_script("prepare", "--part", "get")
        self.assertEqual(len(self.calls("curl")), 2)
        self.run_script("prepare", "--part", "build", "--skip-bootstrap")
        self.assertIn("--build-only", self.calls("sim-qa")[0])
        self.assertEqual(read(os.path.join(self.out, "tested.txt")), "commit 0123abc of a day\n")
        for service in ("contacts", "calendar", "reminders"):
            self.assertIn(f"xcrun simctl privacy {UDID} grant {service} {RUNNER}", self.calls("xcrun"))
        # Every app of the tasks that is there is opened once, with what simctl can grant.
        self.run_script("prepare", "--part", "open")
        self.assertEqual(self.calls("opened"), ["opened com.apple.mobilecal com.apple.reminders"])
        self.assertIn(f"xcrun simctl privacy {UDID} grant location com.apple.mobilecal", self.calls("xcrun"))
        self.run_script("prepare", "--part", "measure")
        # Both ways to run the model are timed, neither on every processor, and the faster is taken.
        self.assertEqual(["--gpu-layers" in c for c in self.calls("llama-server")], [False, True])
        self.assertEqual(read(os.path.join(self.out, "backend.txt")).strip(), "cpu-2")

        said = self.run_script("run", "--name", "first", "--minutes", "25", "--only-testing", "testReadAPage",
                               "--only-testing", "RealModelProductTests/testAFormFromAskToHistory")
        self.assertEqual(len(self.calls("curl")), 2, "something was downloaded twice")
        self.assertIn("--only-testing JarvisUITests/RealModelAgentTests/testReadAPage"
                      " --only-testing JarvisUITests/RealModelProductTests/testAFormFromAskToHistory", self.calls("sim-qa")[2])
        url, name, until = self.calls("tests")[0].split()[1:]
        self.assertEqual((url, name), (f"URL=http://127.0.0.1:{self.port}", "NAME=qwen3.5-4b"))
        self.assertAlmostEqual(int(until[len("UNTIL="):]), time.time() + 25 * 60, delta=60)
        self.assertIn("### Real tasks: 2 of 2 finished, 1 not started, 1 without a result", said)
        self.assertIn("| read-a-page | finished | 3 | 4 | 20.0 / 2.0 / 0.003 | 70 | 0 |", said)
        self.assertIn("| product-first-run | finished | 5 | not seen | not seen / not seen / not seen | 240 | 1 |", said)
        # What did not begin, or broke, is named as well.
        self.assertIn("**testRenameContact, round 1: not started.** \n- why: the time given to this run is used up\n", said)
        self.assertIn("**testAddContact, round 1: no result.** \n- why: failed - contacts could not be read\n", said)
        self.assertEqual(len(json.loads(read(os.path.join(self.out, "first.json")))), 4)
        self.assertTrue(all("--host 127.0.0.1 " in c for c in self.calls("llama-server")), self.calls("llama-server"))
        self.assert_no_server()

    def test_a_gpu_that_does_not_answer_costs_no_task(self):
        self.run_script("prepare", "--skip-bootstrap", FAKE_GPU_STUCK="1", JARVIS_MEASURE_LIMIT="1")
        self.assertIn("metal: not usable, no reply within 1 s", read(os.path.join(self.out, "measure.txt")))
        self.assertEqual(read(os.path.join(self.out, "backend.txt")).strip(), "cpu-2")
        self.assert_no_server()

    def test_intel_builds_the_server_once(self):
        self.run_script("prepare", "--skip-bootstrap", arch="x86_64")
        self.assertEqual(len(self.calls("cmake")), 2)  # configure and build
        self.assertEqual(len(self.calls("curl")), 1, "Intel has no release file to fetch")
        self.assertEqual([after(c.split(), "--threads") for c in self.calls("llama-server")], ["2", "3"])
        self.assertEqual(read(os.path.join(self.out, "backend.txt")).strip(), "cpu-2")
        self.run_script("run", "--rounds", "2", arch="x86_64")
        self.assertEqual(len(self.calls("cmake")), 2)
        self.assertEqual(len(self.calls("tests")), 2)
        self.assert_no_server()

    def test_a_download_with_another_content_is_not_used(self):
        cache = os.path.join(self.root, "cache")
        put(os.path.join(self.root, "github"), b"something else")
        self.assertIn("has another SHA-256 than expected", self.run_script("prepare", "--part", "get", expect=2))
        self.assertEqual(os.listdir(cache), [])
        put(os.path.join(self.root, "github"), self.release())
        put(os.path.join(self.root, "huggingface"), b"something else")
        self.assertIn("not used", self.run_script("prepare", "--part", "get", expect=2))
        self.assertEqual([f for f in os.listdir(cache) if "gguf" in f], [])
        self.assertEqual(self.calls("llama-server"), [])

    def test_a_failed_test_is_the_exit_code_and_its_result_is_there(self):
        self.run_script("prepare", "--skip-bootstrap")
        said = self.run_script("run", "--name", "first", expect=65, FAKE_TESTS_FAIL="1")
        self.assertIn("| read-a-page | stopped by Jarvis |", said)
        self.assertIn("**read-a-page, round 1: stopped by Jarvis.** What does it cost?\n- why: Blocked: the owner did not allow it.\n", said)
        self.assert_no_server()

    def test_an_app_that_still_asks_costs_no_task(self):
        said = self.run_script("prepare", "--skip-bootstrap", arch="x86_64", FAKE_APPS_ASK="1")
        self.assertIn("WARNING: an app still asks", said)
        self.run_script("run", arch="x86_64")

    def test_without_a_measurement_one_processor_stays_free(self):
        for part in ("get", "build"):
            self.run_script("prepare", "--part", part, "--skip-bootstrap")
        until = int(time.time()) + 600
        self.run_script("run", "--until", str(until))
        self.assertEqual([after(c.split(), "--threads") for c in self.calls("llama-server")], ["2"])
        self.assertTrue(self.calls("tests")[0].endswith(f"UNTIL={until}"), self.calls("tests"))

    def test_the_parts_say_what_is_missing(self):
        self.assertIn("start with prepare", self.run_script("run", expect=2))
        self.assertIn("--part takes", self.run_script("prepare", "--part", "all-of-it", expect=2))
        self.run_script("prepare", "--part", "get")
        for part in ("open", "measure"):
            self.assertIn("--part build comes first", self.run_script("prepare", "--part", part, expect=2))


if __name__ == "__main__":
    if sys.argv[1:2] == ["--as"]:
        TOOLS[sys.argv[2]](sys.argv[3:])
    else:
        unittest.main()
