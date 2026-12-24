"""fetch.py MODEL ENGINE FOLDER: downloads a model file of models.json, checks its SHA-256 and
prints its path."""

import hashlib
import json
import os
import subprocess
import sys

model, engine, folder = sys.argv[1:4]
entry = json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "models.json")))[model][engine]
path = os.path.join(folder, entry["url"].rsplit("/", 1)[1])
os.makedirs(folder, exist_ok=True)
if not os.path.exists(path):
    subprocess.run(["curl", "-sSL", "--fail", "--retry", "5", "--retry-all-errors", "-C", "-", "-o", path + ".part", entry["url"]], check=True)
    os.rename(path + ".part", path)
digest = hashlib.sha256()
with open(path, "rb") as f:
    while chunk := f.read(1 << 22):
        digest.update(chunk)
if digest.hexdigest() != entry["sha256"]:
    sys.exit("%s is not the file models.json names (SHA-256 %s)" % (path, digest.hexdigest()))
print(path)
