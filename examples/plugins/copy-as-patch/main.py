#!/usr/bin/env python3
"""Copy as patch: a Git Herder plugin. It runs `git format-patch` itself — a plugin is
a program you installed and may run programs; it needs no permission for that, only to
ask Git Herder for things."""
import json
import subprocess
import sys


def send(msg):
    sys.stdout.write(json.dumps(msg) + "\n")
    sys.stdout.flush()


for line in sys.stdin:
    msg = json.loads(line)
    method, mid, params = msg.get("method"), msg.get("id"), msg.get("params") or {}
    if method == "exit":
        break
    if mid is None:
        continue
    if method == "initialize":
        result = {"capabilities": {}}
    elif method == "command/run":
        ctx = params["context"]
        out = subprocess.run(
            ["git", "format-patch", "-1", "--stdout", ctx["commit"]],
            cwd=ctx["repo"], capture_output=True, text=True, check=False,
        )
        text = out.stdout if out.returncode == 0 else out.stderr
        result = {"result": {"text": text, "long": True}}
    else:
        result = None
    send({"jsonrpc": "2.0", "id": mid, "result": result})
