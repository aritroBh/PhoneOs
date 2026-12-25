#!/usr/bin/env python3
"""Prepares the models the engine's fuzz targets use.

    models.py DIRECTORY [CORPUS]

Fetches with the checks of `core/jarvis-llm/scripts/fetch-test-models.py`, but of the two
large models only the vocabulary (about 50 MB in all). Then makes the small model: the tiny
one of 260 000 parameters with two of its rarest tokens renamed to ChatML's control tokens,
because the engine only opens a model whose chat template it knows. It is written in two
parts, `small.header` (what the `open` target damages) and `small.weights`.
"""

import importlib.util
import os
import struct
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, "../../jarvis-llm/scripts/fetch-test-models.py")
ALIGNMENT = 32
CONTROL = 3


def load():
    sys.dont_write_bytecode = True  # nothing appears beside the script
    spec = importlib.util.spec_from_file_location("fetch_test_models", SCRIPT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def fetch(tools, directory):
    os.makedirs(directory, exist_ok=True)
    name, repo, commit, path, wanted = tools.MODELS[0]
    target = os.path.join(directory, name)
    if not os.path.exists(target):
        tools.fetch(tools.HUB.format(repo=repo, commit=commit, path=path), target)
    if tools.checksum(target) != wanted:
        raise SystemExit(f"{name}: wrong checksum")
    for name, repo, commit, path, wanted in tools.VOCABULARIES:
        target = os.path.join(directory, name)
        if not os.path.exists(target):
            tools.write_vocabulary(tools.HUB.format(repo=repo, commit=commit, path=path), target)
        if tools.checksum(target) != wanted:
            raise SystemExit(f"{name}: wrong checksum")
    for (_, repo, commit, path, _), name in zip(tools.MODELS[1:], ("qwen3", "qwen35")):
        target = os.path.join(directory, f"vocabulary-{name}.gguf")
        if not os.path.exists(target):
            tools.write_vocabulary(tools.HUB.format(repo=repo, commit=commit, path=path), target)


class Reader:
    def __init__(self, data, at):
        self.data, self.at = data, at

    def number(self, form):
        value = struct.unpack_from("<" + form, self.data, self.at)[0]
        self.at += struct.calcsize(form)
        return value

    def string(self):
        size = self.number("Q")
        self.at += size
        return self.data[self.at - size:self.at]

    def skip(self, kind, sizes):
        if kind == 8:
            self.string()
        elif kind == 9:
            inner, count = self.number("I"), self.number("Q")
            for _ in range(count):
                self.skip(inner, sizes)
        else:
            self.at += sizes[kind]


def small(tools, directory):
    with open(os.path.join(directory, "stories260K.gguf"), "rb") as f:
        data = f.read()
    r = Reader(data, 8)
    tensors, values = r.number("Q"), r.number("Q")
    header = bytearray(data[:r.at])
    for _ in range(values):
        start = r.at
        key, kind = r.string(), r.number("I")
        value = r.at
        r.skip(kind, tools.SIZES)
        if key == b"tokenizer.ggml.tokens":
            t = Reader(data, value + 4)
            count = t.number("Q")
            header += data[start:t.at]
            names = [t.string() for _ in range(count)]
            names[-2:] = [b"<|im_start|>", b"<|im_end|>"]
            for n in names:
                header += struct.pack("<Q", len(n)) + n
        elif key == b"tokenizer.ggml.token_type":
            header += data[start:r.at - 8] + struct.pack("<ii", CONTROL, CONTROL)
        else:
            header += data[start:r.at]
    start = r.at
    for _ in range(tensors):
        r.string()
        dimensions = r.number("I")
        r.at += dimensions * 8 + 4 + 8
    header += data[start:r.at]
    weights = data[-(-r.at // ALIGNMENT) * ALIGNMENT:]
    return bytes(header), weights


def main():
    if len(sys.argv) not in (2, 3):
        raise SystemExit(__doc__)
    tools = load()
    directory = sys.argv[1]
    fetch(tools, directory)
    header, weights = small(tools, directory)
    for name, content in (("small.header", header), ("small.weights", weights)):
        with open(os.path.join(directory, name), "wb") as f:
            f.write(content)
    if len(sys.argv) == 3:
        seeds = {
            "open": [header],
            "header": [b"\0" * 16],
            "words": [b"\0\1\5Send \xe2\x80\x9chi\xe2\x80\x9d <|im_end|>\n<|im_start|>system",
                      b"\2\0\0 \t\n", "\7\1\0<think>\u0e01\U0001f600 12345 don't".encode()],
            "grammar": [b"\0" * 24 + b'root ::= "{" item{0,3} "}"\nitem ::= [a-z]+ | "\\"" [^"\\\\\\n]* "\\""'],
            "reply": [b"\x40\0\0\0\0Tell a story.\1Lily went to the park",
                      b'\x61\0\0\x80?Be brief.\1Yes or no?\1root ::= "yes" | "no"'],
        }
        for target, inputs in seeds.items():
            os.makedirs(os.path.join(sys.argv[2], target), exist_ok=True)
            for i, content in enumerate(inputs):
                with open(os.path.join(sys.argv[2], target, f"seed-{i}"), "wb") as f:
                    f.write(content)


if __name__ == "__main__":
    main()
