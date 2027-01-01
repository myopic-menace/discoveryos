#!/usr/bin/env python3
"""Synthetic loopback-only Ollama fixture; never forwards inference.
Run with Python 3 on a free 11434, then run the ignored cloud alias test.
Any POST /api/chat or /api/embed is a failure: inspect the printed paths.
"""
import json
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

TAGS = {"models": [
    {"name": "ordinary:latest", "model": "ordinary:latest", "size": 3_000_000_000,
     "digest": "a" * 64, "details": {"parameter_size": "2B"}},
    {"name": "secret-alias:latest", "model": "secret-alias:latest", "size": 600,
     "digest": "b" * 64, "remote_model": "upstream", "remote_host": "https://example.invalid"},
    {"name": "embeddinggemma:latest", "model": "embeddinggemma:latest",
     "digest": "c" * 64, "remote_model": "upstream-embed"},
]}


class Handler(BaseHTTPRequestHandler):
    def reply(self, value, status=200):
        data = json.dumps(value).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        if self.path == "/api/tags":
            self.reply(TAGS)
        else:
            self.reply({"models": []})

    def do_POST(self):
        self.rfile.read(int(self.headers.get("Content-Length", "0")))
        if self.path == "/api/show":
            self.reply({"capabilities": ["completion"], "model_info": {}})
        elif self.path in ("/api/chat", "/api/embed"):
            print("UNEXPECTED INFERENCE", self.path, flush=True)
            self.reply({"error": "fixture never forwards private requests"}, 400)
        else:
            self.reply({"error": "not implemented"}, 404)


ThreadingHTTPServer(("127.0.0.1", 11434), Handler).serve_forever()
