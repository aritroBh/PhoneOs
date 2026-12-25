#!/usr/bin/env python3
"""Gets the files the tests with real models need, and checks every one of them.

    scripts/fetch-test-models.py DIRECTORY

About 1.1 GB. A file that is already there with the right checksum is kept, so the directory
can be cached. Every address names a commit, so the content behind it cannot change, and a
file with another checksum is refused.

Of some models only the vocabulary is needed, to test that a text cannot turn into control
tokens. There the header is fetched and written as a file without weights.
"""

import hashlib
import os
import struct
import sys
import urllib.request

HUB = "https://huggingface.co/{repo}/resolve/{commit}/{path}"

# name, repository, commit, path, SHA-256
MODELS = [
    # 260 000 parameters (MIT).
    ("stories260K.gguf", "ggml-org/models-moved", "499bc8821c6b12b4e53c5bffcb21ec206f212d81",
     "tinyllamas/stories260K.gguf",
     "270cba1bd5109f42d03350f60406024560464db173c0e387d91f0426d3bd256d"),
    # Apache 2.0, 397 MB. Ordinary attention.
    ("Qwen3-0.6B-Q4_K_M.gguf", "unsloth/Qwen3-0.6B-GGUF", "50968a4468ef4233ed78cd7c3de230dd1d61a56b",
     "Qwen3-0.6B-Q4_K_M.gguf",
     "ac2d97712095a558e31573f62f466a3f9d93990898b0ec79d7c974c1780d524a"),
    # Apache 2.0, 492 MB. Attention and recurrent layers.
    ("Qwen3.5-0.8B-UD-Q3_K_XL.gguf", "unsloth/Qwen3.5-0.8B-GGUF", "6ab461498e2023f6e3c1baea90a8f0fe38ab64d0",
     "Qwen3.5-0.8B-UD-Q3_K_XL.gguf",
     "30a1353e67c9795e375dac8a19d25429ace0ec2b6ca55436406ee02d2603a218"),
    # Gemma terms, 180 MB. Attention with a sliding window of 512 tokens, as in Gemma 4.
    ("gemma-3-270m-it-UD-IQ2_XXS.gguf", "unsloth/gemma-3-270m-it-GGUF", "c90975dbd40c0c7b275fefaae758c3415c906238",
     "gemma-3-270m-it-UD-IQ2_XXS.gguf",
     "8da08e4459fbeafd30851c831cbd48e1a8d931c469594d4178492ea2c0a9f655"),
]

# The same, but only the header is kept; the SHA-256 is that of the file written here.
VOCABULARIES = [
    # Apache 2.0.
    ("vocabulary-gemma4.gguf", "unsloth/gemma-4-E2B-it-GGUF", "0314792d7f1f7e229411f620751375812bb9faf2",
     "gemma-4-E2B-it-Q4_K_M.gguf",
     "cab51c971431716cbee2cc9e0e508acd57a18e998cecdb6fd1466c375059ca93"),
    # Gemma terms.
    ("vocabulary-gemma3.gguf", "ggml-org/vocabs", "5160d4e134084aea7d5cf615b95bb84e1739285a",
     "SPM/ggml-vocab-gemma-3.gguf",
     "68d854494379ec3133f08de356ae37c7ad2c8a0cdcd23ded05e90eeee2c79924"),
    # Apache 2.0. The tokeniser of Llama 3 with a few tokens renamed: it has the control
    # tokens of Llama 3's template and of ChatML.
    ("vocabulary-llama3.gguf", "ggml-org/SmolLM3-3B-GGUF", "4965cb60b150737b68a0408c36aeefb65078f894",
     "SmolLM3-Q4_K_M.gguf",
     "98a41270c2afe7b218744757b1e131aa528ea1464898713030d65cc45f7483ef"),
]


def checksum(path):
    digest = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def fetch(url, to, wanted_bytes=None):
    request = urllib.request.Request(url)
    if wanted_bytes:
        request.add_header("Range", f"bytes=0-{wanted_bytes - 1}")
    with urllib.request.urlopen(request, timeout=60) as reply, open(to, "wb") as f:
        while block := reply.read(1 << 20):
            f.write(block)


# GGUF value types by number, with their sizes; 8 is a string and 9 an array.
SIZES = {0: 1, 1: 1, 2: 2, 3: 2, 4: 4, 5: 4, 6: 4, 7: 1, 10: 8, 11: 8, 12: 8}


def header_end(data):
    """Where the key-value part of a GGUF file ends, or None when `data` ends before it."""
    at = 0

    def number(form):
        nonlocal at
        size = struct.calcsize(form)
        value = struct.unpack_from("<" + form, data, at)[0]
        at += size
        return value

    def skip(kind):
        nonlocal at
        if kind == 8:
            length = number("Q")
            at += length
        elif kind == 9:
            inner, count = number("I"), number("Q")
            if inner in SIZES:
                at += SIZES[inner] * count
            else:
                for _ in range(count):
                    skip(inner)
        else:
            at += SIZES[kind]

    try:
        if data[:4] != b"GGUF":
            raise SystemExit("not a GGUF file")
        at = 16
        for _ in range(number("Q")):
            skip(8)
            skip(number("I"))
    except struct.error:
        return None
    return at if at <= len(data) else None


def write_vocabulary(url, to):
    size = 1 << 24
    while True:
        fetch(url, to, size)
        with open(to, "rb") as f:
            data = f.read()
        if (end := header_end(data)) is not None:
            break
        if len(data) < size:
            raise SystemExit(f"{url}: cut short")
        size *= 2
    # The same header with a tensor count of zero, then padding to the alignment of 32.
    head = data[:8] + struct.pack("<Q", 0) + data[16:end]
    with open(to, "wb") as f:
        f.write(head + b"\0" * (-len(head) % 32))


def main():
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    directory = sys.argv[1]
    os.makedirs(directory, exist_ok=True)
    wrong = []
    for name, repo, commit, path, wanted in MODELS + VOCABULARIES:
        target = os.path.join(directory, name)
        if os.path.exists(target) and checksum(target) == wanted:
            print(f"{name}: there")
            continue
        url = HUB.format(repo=repo, commit=commit, path=path)
        partial = target + ".part"
        if name.startswith("vocabulary-"):
            write_vocabulary(url, partial)
        else:
            fetch(url, partial)
        got = checksum(partial)
        if got != wanted:
            wrong.append(f"{name}: SHA-256 {got}, wanted {wanted}")
            os.remove(partial)
            continue
        os.replace(partial, target)
        print(f"{name}: fetched, {os.path.getsize(target)} bytes")
    if wrong:
        raise SystemExit("\n".join(wrong))


if __name__ == "__main__":
    main()
