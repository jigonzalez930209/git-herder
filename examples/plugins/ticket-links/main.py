#!/usr/bin/env python3
"""Ticket links: a Git Herder plugin (JSON-RPC 2.0, one message per line on stdio).

Set TICKET_URL to your tracker, e.g. https://example.atlassian.net/browse/{id}
(default: https://tracker.example.com/{id}).
"""
import json
import os
import re
import sys

URL = os.environ.get("TICKET_URL", "https://tracker.example.com/{id}")
TICKET = re.compile(r"\b[A-Z][A-Z0-9]+-\d+\b")
next_id = 0
messages = {}  # oid -> summary, filled from repo/log
queued = []  # requests from the app that arrived while we waited for a host answer


def send(msg):
    sys.stdout.write(json.dumps(msg) + "\n")
    sys.stdout.flush()


def call(method, params):
    """A host call: send it and wait for its answer. Requests from the app that arrive
    meanwhile are queued and handled afterwards."""
    global next_id
    next_id += 1
    send({"jsonrpc": "2.0", "id": next_id, "method": method, "params": params})
    for line in sys.stdin:
        msg = json.loads(line)
        if "method" in msg:
            queued.append(msg)
        elif msg.get("id") == next_id:
            if "error" in msg:
                raise RuntimeError(msg["error"]["message"])
            return msg["result"]
    raise EOFError


def messages_in():
    while True:
        if queued:
            yield queued.pop(0)
            continue
        line = sys.stdin.readline()
        if not line:
            return
        yield json.loads(line)


def summary(repo, oid):
    if oid not in messages:
        for c in call("repo/log", {"repo": repo, "max": 1000})["commits"]:
            messages[c["oid"]] = c["summary"]
    return messages.get(oid, "")


def tickets(repo, oid):
    return TICKET.findall(summary(repo, oid))


def handle(method, params):
    if method == "initialize":
        return {"capabilities": {}}
    if method == "shutdown":
        return None
    if method == "decorate/commits":
        return {"badges": {o: [{"text": t, "tooltip": "Open " + t, "url": URL.format(id=t)}
                               for t in tickets(params["repo"], o)] for o in params["oids"]}}
    if method == "decorate/commit-lines":
        return {"badges": {o: [{"text": "Ticket " + t, "url": URL.format(id=t)}
                               for t in tickets(params["repo"], o)] for o in params["oids"]}}
    if method == "command/run" and params["command"] == "open-ticket":
        ctx = params["context"]
        found = tickets(ctx["repo"], ctx["commit"])
        if not found:
            return {"result": {"text": "No ticket id in this commit's message."}}
        call("ui/open-url", {"url": URL.format(id=found[0])})
        return {"result": {"text": "Opened " + found[0]}}
    raise KeyError(method)


for msg in messages_in():
    method, mid = msg.get("method"), msg.get("id")
    if method == "exit":
        break
    if method is None:
        continue  # a late answer to a host call
    try:
        result = handle(method, msg.get("params") or {})
        if mid is not None:
            send({"jsonrpc": "2.0", "id": mid, "result": result})
    except Exception as e:  # noqa: BLE001 - report every failure to the app
        if mid is not None:
            send({"jsonrpc": "2.0", "id": mid, "error": {"code": -32000, "message": str(e)}})
