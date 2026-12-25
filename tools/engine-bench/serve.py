"""Serves one local model to jarvis-sim (POST /v1/chat/completions) with one of two engines, and
writes what every step cost. Both engines get the same prompt text, the same constraint (the
GBNF grammar the core sends) and the same way of keeping the system prompt: it is evaluated once, and every
step starts from that state and evaluates the user part only, as the app does.

  serve.py --engine litert --model FILE.litertlm --template gemma4 --log steps.jsonl
  serve.py --engine llama --llama-server PATH --model FILE.gguf --template qwen3.5 --log steps.jsonl

The grammar, the temperature and the seed come with each request (jarvis-sim eval --gbnf
--temperature T --seed N). One line per step: processor seconds of the engine (all its threads, user and system), wall
seconds, prompt tokens that were new, reply tokens.
"""

import argparse
import atexit
import ctypes
import http.client
import http.server
import json
import os
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time

from gbnf_regex import gbnf_to_regex

# The templates as text, without the start token (each engine adds its own).
TEMPLATES = {
    # Gemma 4, thinking off. The published template trims both texts.
    "gemma4": (lambda s: "<|turn>system\n" + s.strip() + "<turn|>\n",
               lambda u: "<|turn>user\n" + u.strip() + "<turn|>\n<|turn>model\n"),
    # Qwen3.5: an empty thinking block opens the reply.
    "qwen3.5": (lambda s: "<|im_start|>system\n" + s.strip() + "<|im_end|>\n",
                lambda u: "<|im_start|>user\n" + u.strip() + "<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n"),
}


def process_seconds(pid):
    """Processor time of another process, all threads, from its CPU clock (nanoseconds)."""
    return time.clock_gettime(((~pid) << 3) | 2)


def threads_seconds(pid):
    """Processor seconds per thread, by thread id."""
    out = {}
    for t in os.listdir("/proc/%d/task" % pid):
        try:
            with open("/proc/%d/task/%s/schedstat" % (pid, t)) as f:
                out[t] = int(f.read().split()[0]) / 1e9
        except OSError:
            pass
    return out


def resident_mb(pid):
    """Resident memory: what the process owns, and what is mapped from files."""
    own = files = peak = 0
    with open("/proc/%d/status" % pid) as f:
        for line in f:
            if line.startswith("RssAnon"):
                own = int(line.split()[1]) // 1024
            elif line.startswith("RssFile"):
                files = int(line.split()[1]) // 1024
            elif line.startswith("VmHWM"):
                peak = int(line.split()[1]) // 1024
    return {"own": own, "files": files, "peak": peak}


class LiteRT:
    """LiteRT-LM through its C interface: the same functions the iOS library exports."""

    # The texts arrive with the turn markers in them, so the template passes them on.
    # The library may hand a text over as a list of parts.
    PASS_THROUGH = (
        "{%- macro text(m) -%}{%- if m.content is string -%}{{ m.content }}{%- else -%}"
        "{%- for p in m.content -%}{{ p.text }}{%- endfor -%}{%- endif -%}{%- endmacro -%}"
        "{%- if is_appending_to_prefill -%}{{ text(message) }}"
        "{%- else -%}{%- for m in messages -%}{{ text(m) }}{%- endfor -%}{%- endif -%}")

    def __init__(self, a):
        import litert_lm
        from litert_lm import _ffi
        litert_lm.set_min_log_severity(litert_lm.LogSeverity.ERROR)
        self.lib = lib = _ffi._get_lib()
        self.regexes = {}
        self.a = a
        # Not declared by the Python package.
        f = lib.litert_lm_conversation_optional_args_set_has_pending_message
        f.restype, f.argtypes = ctypes.c_int, [ctypes.c_void_p, ctypes.c_bool]
        self.callback_type = _ffi.STREAM_CALLBACK_TYPE
        self.call = lambda name, *args: _ffi.call_checked(lib, name, *args)
        self.create = lambda name, *args: _ffi.create_checked(lib, name, *args)
        self.get = lambda name, kind, *args: _ffi.get_checked(lib, name, kind, *args)
        s = self.create("litert_lm_engine_settings_create", a.model, "cpu", None, None)
        self.call("litert_lm_engine_settings_set_num_threads", s, a.threads)
        self.call("litert_lm_engine_settings_set_max_num_tokens", s, a.context)
        self.call("litert_lm_engine_settings_set_cache_dir", s, a.cache)
        # The iOS library runs XNNPACK (its automatic choice never takes YNNPACK there).
        self.call("litert_lm_engine_settings_set_enable_ynnpack", s, False)
        if a.prefill_chunk:
            self.call("litert_lm_engine_settings_set_prefill_chunk_size", s, a.prefill_chunk)
        if a.signatures:
            names = a.signatures.split(",")
            self.call("litert_lm_engine_settings_set_selected_signatures", s,
                      (ctypes.c_char_p * len(names))(*(n.encode() for n in names)), len(names))
        if a.draft:
            d = self.create("litert_lm_speculative_decoding_config_create")
            self.call("litert_lm_speculative_decoding_config_set_mode", d, 1)
            self.call("litert_lm_engine_settings_set_speculative_decoding_config", s, d)
            lib.litert_lm_speculative_decoding_config_delete(d)
        self.engine = self.create("litert_lm_engine_create", s)
        lib.litert_lm_engine_settings_delete(s)
        self.base, self.guard, self.system = None, None, None
        self.pid = os.getpid()

    def seconds(self):
        return time.process_time()

    def _prefill(self, conversation, text):
        """Evaluates a text without asking for a reply."""
        o = self.create("litert_lm_conversation_optional_args_create")
        try:
            self.call("litert_lm_conversation_optional_args_set_has_pending_message", o, True)
            message = json.dumps({"role": "user", "content": text})
            r = self.create("litert_lm_conversation_send_message", conversation, message, None, o)
            self.lib.litert_lm_json_response_delete(r)
        finally:
            self.lib.litert_lm_conversation_optional_args_delete(o)

    def _tokens(self, conversation):
        return self.get("litert_lm_conversation_get_token_count", ctypes.c_size_t, conversation)

    def _length(self, text):
        r = self.create("litert_lm_engine_tokenize", self.engine, text)
        try:
            return self.get("litert_lm_tokenize_result_get_num_tokens", ctypes.c_size_t, r)
        finally:
            self.lib.litert_lm_tokenize_result_delete(r)

    def _regex(self, grammar):
        if grammar not in self.regexes:
            self.regexes[grammar] = gbnf_to_regex(grammar).encode()
        return self.regexes[grammar]

    def _stream(self, conversation, text, reply_tokens, grammar):
        """Sends the user part and collects the reply. -> text, why it ended, processor seconds
        when the first piece of the reply arrived."""
        parts, first, end, done = [], [], {}, threading.Event()

        def on_chunk(_, chunk):
            try:
                error = self.get("litert_lm_stream_chunk_get_error", ctypes.c_char_p, chunk)
                piece = self.get("litert_lm_stream_chunk_get_text", ctypes.c_char_p, chunk)
                if error:
                    end["error"] = error.decode()
                elif piece:
                    first.append(self.seconds()) if not first else None
                    parts.extend(p.get("text", "") for p in json.loads(piece).get("content", []))
                if self.get("litert_lm_stream_chunk_is_final", ctypes.c_bool, chunk):
                    if not error:
                        reason = self.get("litert_lm_stream_chunk_get_finish_reason", ctypes.c_char_p, chunk)
                        end["stop"] = reason and reason.decode()
                    done.set()
            except Exception as e:
                end["error"] = repr(e)
                done.set()

        callback = self.callback_type(on_chunk)
        o = self.create("litert_lm_conversation_optional_args_create")
        try:
            self.call("litert_lm_conversation_optional_args_set_max_output_tokens", o, reply_tokens)
            if grammar:
                self.call("litert_lm_conversation_optional_args_set_constraint", o, 1, self._regex(grammar))
            message = json.dumps({"role": "user", "content": text})
            self.call("litert_lm_conversation_send_message_stream", conversation, message, None, o, callback, None)
            done.wait()
        finally:
            self.lib.litert_lm_conversation_optional_args_delete(o)
        if "error" in end:
            raise RuntimeError(end["error"])
        return "".join(parts), end.get("stop"), first[0] if first else self.seconds()

    def _conversation(self, sampling):
        temperature, seed = sampling
        c = self.create("litert_lm_conversation_config_create")
        sc = self.create("litert_lm_session_config_create")
        p = self.create("litert_lm_sampler_params_create", 2 if temperature > 0 else 3)
        if temperature > 0:
            self.call("litert_lm_sampler_params_set_top_k", p, self.a.top_k)
            self.call("litert_lm_sampler_params_set_top_p", p, self.a.top_p)
            self.call("litert_lm_sampler_params_set_temperature", p, temperature)
            self.call("litert_lm_sampler_params_set_seed", p, seed)
        self.call("litert_lm_session_config_set_sampler_params", sc, p)
        self.call("litert_lm_conversation_config_set_session_config", c, sc)
        self.call("litert_lm_conversation_config_set_prompt_template", c, self.PASS_THROUGH.encode())
        self.call("litert_lm_conversation_config_set_constraint_provider", c, 1)
        k = self.create("litert_lm_conversation_create", self.engine, c)
        self.lib.litert_lm_sampler_params_delete(p)
        self.lib.litert_lm_session_config_delete(sc)
        self.lib.litert_lm_conversation_config_delete(c)
        return k

    def warm_up(self, system, sampling):
        if self.a.fresh or (system, sampling) == self.system:
            return
        if self.base:
            self.lib.litert_lm_conversation_delete(self.base)
            if self.guard:
                self.lib.litert_lm_conversation_delete(self.guard)
        self.base = self._conversation(sampling)
        self._prefill(self.base, system)
        if self.a.guard:
            self.guard = self.create("litert_lm_conversation_clone", self.base)
            self._prefill(self.guard, "0")
        self.system = (system, sampling)

    def step(self, system, user, reply_tokens, grammar, sampling):
        if self.a.fresh:
            user = system + user
        new = self._length(user)
        c0 = self.seconds()
        k = self._conversation(sampling) if self.a.fresh else self.create("litert_lm_conversation_clone", self.base)
        c1 = self.seconds()
        try:
            before = self._tokens(k)
            text, stop, first = self._stream(k, user, reply_tokens, grammar)
            c2 = self.seconds()
            reply = self._tokens(k) - before - new
        finally:
            self.lib.litert_lm_conversation_delete(k)
        # The first piece arrives after one token was computed: that one belongs to the reply.
        token = (c2 - first) / max(reply - 1, 1)
        return {"text": text, "kept": before, "new": new, "reply": reply, "stop": stop, "cpu_start": c1 - c0,
                "cpu_prompt": max(first - c1 - token, 0), "cpu_reply": c2 - first + token}


class Llama:
    """llama.cpp through its server: the state after the system prompt is saved once and
    restored for every step."""

    def __init__(self, a):
        self.a, self.system = a, None
        self.slots = tempfile.mkdtemp(prefix="slots-", dir=a.cache)
        with socket.socket() as free:
            free.bind(("127.0.0.1", 0))
            self.port = free.getsockname()[1]
        command = [a.llama_server, "-m", a.model, "--host", "127.0.0.1", "--port", str(self.port),
                   "-c", str(a.context), "-t", str(a.threads), "-tb", str(a.threads), "-np", "1",
                   "--poll", "0", "--poll-batch", "0", "-ngl", "0", "--slot-save-path", self.slots + "/",
                   "--no-webui"] + a.llama_args.split()
        self.child = subprocess.Popen(command, stdout=open(a.log + ".llama.log", "w"), stderr=subprocess.STDOUT)
        self.pid = self.child.pid
        atexit.register(self.child.kill)
        for _ in range(600):
            # Asked first: another server on this port would answer in its place.
            if self.child.poll() is not None:
                break
            try:
                if self._ask("GET", "/health")[0] == 200 and self.child.poll() is None:
                    return
            except OSError:
                pass
            time.sleep(0.5)
        raise SystemExit("llama-server did not start: see %s.llama.log" % a.log)

    def _ask(self, method, path, body=None):
        if self.child.poll() is not None:
            raise RuntimeError("llama-server ended with %s" % self.child.returncode)
        c = http.client.HTTPConnection("127.0.0.1", self.port, timeout=1200)
        c.request(method, path, json.dumps(body) if body is not None else None, {"Content-Type": "application/json"})
        r = c.getresponse()
        data = r.read()
        c.close()
        return r.status, json.loads(data or b"{}")

    def seconds(self):
        return process_seconds(self.pid)

    def _complete(self, prompt, reply_tokens, grammar, sampling):
        body = {"prompt": prompt, "n_predict": reply_tokens, "cache_prompt": True, "temperature": sampling[0],
                "seed": sampling[1], "samplers": ["top_k", "top_p", "temperature"], "top_k": self.a.top_k, "top_p": self.a.top_p}
        if grammar:
            body["grammar"] = grammar
        status, r = self._ask("POST", "/completion", body)
        if status != 200:
            raise RuntimeError("llama-server: %s %s" % (status, r))
        return r

    def warm_up(self, system, sampling):
        if system == self.system:
            return
        self._ask("POST", "/slots/0?action=erase")
        self._complete(system, 0, None, sampling)
        status, r = self._ask("POST", "/slots/0?action=save", {"filename": "system.bin"})
        if status != 200:
            raise RuntimeError("the state was not saved: %s" % r)
        self.system = system

    def step(self, system, user, reply_tokens, grammar, sampling):
        c0 = self.seconds()
        status, r = self._ask("POST", "/slots/0?action=restore", {"filename": "system.bin"})
        if status != 200:
            raise RuntimeError("the state was not restored: %s" % r)
        c1 = self.seconds()
        r = self._complete(system + user, reply_tokens, grammar, sampling)
        c2 = self.seconds()
        t = r["timings"]
        # The server measures wall time per phase; processor time is split in that proportion.
        share = t["prompt_ms"] / max(t["prompt_ms"] + t["predicted_ms"], 1e-9)
        return {"text": r["content"], "kept": t.get("cache_n", 0), "new": t["prompt_n"], "reply": t["predicted_n"],
                "stop": r.get("stop_type"), "cpu_start": c1 - c0,
                "cpu_prompt": (c2 - c1) * share, "cpu_reply": (c2 - c1) * (1 - share)}


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--engine", choices=["litert", "llama"], required=True)
    p.add_argument("--model", required=True)
    p.add_argument("--template", choices=sorted(TEMPLATES), required=True)
    p.add_argument("--log", required=True)
    p.add_argument("--port", type=int, default=8100)
    p.add_argument("--threads", type=int, default=4)
    p.add_argument("--context", type=int, default=4096)
    p.add_argument("--top-k", type=int, default=40)
    p.add_argument("--top-p", type=float, default=0.95)
    # LiteRT-LM 0.21.0 lets a clone go on in the state of the clone before it. An attention
    # cache is overwritten from the place where they part, but a recurrent state (Qwen3.5) still
    # holds the step before: the replies are wrong. Two ways around it:
    p.add_argument("--fresh", action="store_true", help="LiteRT-LM: evaluate the whole prompt at every step")
    p.add_argument("--guard", action="store_true", help="LiteRT-LM: keep a second clone that is one token longer than the "
                   "system prompt. The library then copies the state before a step changes it; the last token of the "
                   "system prompt is fed to the recurrent layers a second time")
    p.add_argument("--cache", default=tempfile.gettempdir(), help="folder for the files the engines keep")
    p.add_argument("--draft", action="store_true", help="LiteRT-LM: guess tokens ahead with the model's own draft model")
    p.add_argument("--prefill-chunk", type=int, default=0)
    p.add_argument("--signatures", default="")
    p.add_argument("--llama-server", default="llama-server")
    p.add_argument("--llama-args", default="")
    p.add_argument("--replay", help="a file of steps ({system, user, max_tokens, grammar} per line) to run instead of serving")
    a = p.parse_args()
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))  # So that the child is ended too.
    start = time.monotonic()
    engine = LiteRT(a) if a.engine == "litert" else Llama(a)
    head, body = TEMPLATES[a.template]
    log = open(a.log, "w")

    def note(row):
        log.write(json.dumps(row) + "\n")
        log.flush()

    note({"start": vars(a), "load_wall": time.monotonic() - start, "load_cpu": engine.seconds(), "memory": resident_mb(engine.pid)})

    def step(system, user, reply_tokens, grammar, sampling):
        c, w = engine.seconds(), time.monotonic()
        engine.warm_up(head(system), sampling)
        warm = engine.seconds() - c
        c, w = engine.seconds(), time.monotonic()
        per_thread = threads_seconds(engine.pid)
        r = engine.step(head(system), body(user), reply_tokens, grammar, sampling)
        after = threads_seconds(engine.pid)
        r.update({"cpu": engine.seconds() - c, "wall": time.monotonic() - w, "cpu_warm_up": warm,
                  "busiest_thread": max((after[t] - per_thread.get(t, 0) for t in after), default=0),
                  "memory": resident_mb(engine.pid)})
        note(r)
        return r

    if a.replay:
        for line in open(a.replay):
            s = json.loads(line)
            r = step(s["system"], s["user"], s.get("max_tokens", 256), s.get("grammar"), (0.0, 1))
            print("cpu %.2f (start %.2f prompt %.2f reply %.2f) wall %.2f kept %d new %d reply %d %s | %s" % (
                r["cpu"], r["cpu_start"], r["cpu_prompt"], r["cpu_reply"], r["wall"], r["kept"], r["new"], r["reply"], r["stop"], r["text"][:160]), flush=True)
        print("memory", resident_mb(engine.pid))
        return

    class Handler(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, *_):
            pass

        def answer(self, status, value):
            data = json.dumps(value).encode()
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def do_GET(self):
            self.answer(200, {"status": "ok"})

        def do_POST(self):
            q = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            try:
                system, user = (m["content"] for m in q["messages"])
                r = step(system, user, q.get("max_tokens", 256), q.get("grammar"), (q.get("temperature", 0), q.get("seed", 1)))
            except Exception as e:  # The caller is a test run: it must see the reason.
                note({"error": repr(e)})
                self.answer(500, {"error": repr(e)})
                return
            self.answer(200, {
                "choices": [{"message": {"role": "assistant", "content": r["text"]}}],
                "usage": {"prompt_tokens": r["kept"] + r["new"], "completion_tokens": r["reply"]},
                "timings": {"prompt_n": r["new"], "cache_n": r["kept"]}})

    print("serving on %d" % a.port, flush=True)
    http.server.HTTPServer(("127.0.0.1", a.port), Handler).serve_forever()


if __name__ == "__main__":
    sys.exit(main())
