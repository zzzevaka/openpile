#!/usr/bin/env python3
"""Stand-in for llama-server / whisper-server in tests.

Speaks just enough of both APIs: GET /health, POST /v1/chat/completions
(checks the bearer key), POST /inference (multipart, returns fixed text).
Behaviour is steered by the request content:
  BADJSON in the prompt -> content that is not JSON
  CRASH in the prompt   -> process exits without answering
  TRANSLATE in the prompt -> an English card; STUBBORN as well -> also when asked again
  REMIND in the audio   -> the transcript asks for a reminder in 30 minutes
A model file with the content "slow" never finishes loading.
"""
import json
import os
import socketserver
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

args = sys.argv[1:]
port = int(args[args.index("--port") + 1])
slow = open(args[args.index("--model") + 1], "rb").read() == b"slow"
api_key = args[args.index("--api-key") + 1] if "--api-key" in args else None


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def send(self, code, obj):
        body = json.dumps(obj).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path == "/health" and slow:
            self.send(503, {"error": "Loading model"})
        elif self.path == "/health":
            self.send(200, {"status": "ok"})
        else:
            self.send(404, {})

    def do_POST(self):
        raw = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        if self.path == "/inference":
            text = "" if b"SILENCE" in raw else " Купить молоко по дороге домой. "
            if b"REMIND" in raw:
                text = "Напомни через полчаса купить молоко."
            self.send(200, {"text": text})
            return
        if self.path != "/v1/chat/completions":
            self.send(404, {})
            return
        if api_key and self.headers.get("Authorization") != f"Bearer {api_key}":
            self.send(401, {"error": "bad key"})
            return
        req = json.loads(raw)
        prompt = json.dumps(req["messages"], ensure_ascii=False)
        if "CRASH" in prompt:
            os._exit(1)
        if req["response_format"]["json_schema"]["name"] == "reminder":
            spoken = {"a": "через полчаса", "c": "delay", "d": 30, "e": "minute"}
            self.send(200, {"choices": [{"message": {"content": json.dumps(spoken)}}]})
            return
        schema = req["response_format"]["json_schema"]["schema"]
        is_image = "image_url" in prompt
        card = {
            "title": "Скриншот дашборда" if is_image else "Купить молоко",
            "description": "echo: " + str(len(prompt)),
            "tags": ["Покупки", "покупки", "дом"],
        }
        if "TRANSLATE" in prompt and ("STUBBORN" in prompt or "This is a translation" not in prompt):
            card.update(title="Buy milk", description="", tags=["shopping", "дом"])
        if "image_text" in schema["properties"]:
            card["image_text"] = "checkout 5xx"
        content = "not json" if "BADJSON" in prompt else json.dumps(card, ensure_ascii=False)
        self.send(200, {"choices": [{"message": {"content": content}}]})


class Server(ThreadingHTTPServer):
    def server_bind(self):
        # HTTPServer also looks up the host name, which takes half a minute on GitHub's Macs.
        socketserver.TCPServer.server_bind(self)


Server(("127.0.0.1", port), H).serve_forever()
