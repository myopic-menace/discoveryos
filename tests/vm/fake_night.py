"""A stand-in for Ollama for the "overnight" situation: one model that writes
a long answer slowly, and goes on from the words it is handed back."""
import http.server
import json
import threading
import time

PORT = 8097
MODEL = "muse-glimmer:1.5-30b"
WORDS = [f"Point {i} says something new about harbour number {i * 7}. " for i in range(60)]


class Model:
    def __init__(self):
        self.pace = 2.0      # seconds between two sentences
        self.begun = []      # for every long answer: how many sentences were there already
        me = self

        class Answers(http.server.BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def send(self, what):
                b = json.dumps(what).encode()
                self.send_response(200)
                self.send_header("content-length", str(len(b)))
                self.end_headers()
                self.wfile.write(b)

            def do_GET(self):
                if "version" in self.path:
                    return self.send({"version": "0.40.26"})
                self.send({"models": [{"name": MODEL, "model": MODEL, "digest": "a1", "size": 1 << 30, "modified_at": "2026-01-01T00:00:00Z",
                                       "capabilities": ["completion"], "details": {"parameter_size": "30B"}}] if "tags" in self.path else []})

            def do_POST(self):
                asked = json.loads(self.rfile.read(int(self.headers.get("content-length", 0))) or b"{}")
                if "show" in self.path:
                    return self.send({"capabilities": ["completion"], "model_info": {"general.architecture": "x", "x.context_length": 65536}, "details": {"parameter_size": "30B"}})
                if "chat" not in self.path:
                    return self.send({"done": True})
                last = (asked.get("messages") or [{"role": "", "content": ""}])[-1]
                if not asked.get("stream", True) or asked.get("format") or not any("harbours" in m.get("content", "") for m in asked["messages"]):
                    return self.send({"message": {"role": "assistant", "content": "{}"}, "done": True, "done_reason": "stop"})
                there = sum(w.strip() in last["content"] for w in WORDS) if last["role"] == "assistant" else 0
                me.begun.append(there)
                self.send_response(200)
                self.end_headers()
                try:
                    for w in WORDS[there:] + [""]:
                        self.wfile.write((json.dumps({"message": {"role": "assistant", "content": w}, "done": not w, **({} if w else {"done_reason": "stop"})}) + "\n").encode())
                        self.wfile.flush()
                        time.sleep(me.pace)
                except OSError:
                    pass
        s = http.server.ThreadingHTTPServer(("127.0.0.1", PORT), Answers)
        s.daemon_threads = True
        threading.Thread(target=s.serve_forever, daemon=True).start()
