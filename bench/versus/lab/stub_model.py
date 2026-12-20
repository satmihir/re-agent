"""A fake model speaking the Responses API, for running the bench end to end at no cost.

It answers every POST with one streamed tool call, `git status` through whichever shell tool the
request offers, and once the request carries a tool output (or offers no tools), with a final
message. Like the metered proxy, it serves each run's totals at GET /run/ID/usage and accepts any
POST path under /run/ID.

    python3 lab/stub_model.py [--listen HOST:PORT] [--log FILE]

--log appends each request body as one JSON line, to see what an agent sends.
"""

import argparse
import collections
import http.server
import json

USAGE = collections.defaultdict(collections.Counter)


def run_id(path):
    parts = path.strip("/").split("/")
    return parts[1] if len(parts) > 1 and parts[0] == "run" else ""


def declared_tools(request):
    """Tools by name, from the request's tools and from Codex's additional_tools input item and namespaces."""
    tools = list(request.get("tools") or [])
    for item in request.get("input") or []:
        if isinstance(item, dict) and item.get("type") == "additional_tools":
            tools += item.get("tools") or []
    names = {}
    while tools:
        tool = tools.pop()
        tools += tool.get("tools") or [] if tool.get("type") == "namespace" else []
        names[tool.get("name")] = tool
    return names


def tool_call(names):
    """A `git status` call shaped for the first shell tool the agent declares."""
    if "exec_command" in names:
        return {"type": "function_call", "call_id": "call_stub", "name": "exec_command",
                "arguments": json.dumps({"cmd": "git status --short"})}
    if "shell" in names:
        return {"type": "function_call", "call_id": "call_stub", "name": "shell",
                "arguments": json.dumps({"command": ["git", "status", "--short"]})}
    if names.get("exec", {}).get("type") == "custom":
        return {"type": "custom_tool_call", "call_id": "call_stub", "name": "exec",
                "input": 'text(await tools.exec_command({cmd: "git status --short"}));'}
    return {"type": "function_call", "call_id": "call_stub", "name": "exec",
            "arguments": json.dumps({"argv": ["git", "status", "--short"]})}


def reply(request):
    answered = any(item.get("type", "").endswith("_output") for item in request.get("input") or []
                   if isinstance(item, dict))
    if answered:
        return {"type": "message", "id": "msg_stub", "role": "assistant", "status": "completed",
                "content": [{"type": "output_text", "text": "Done: the stub ran one tool call.", "annotations": []}]}
    return tool_call(declared_tools(request))


class Handler(http.server.BaseHTTPRequestHandler):
    log_path = None

    def do_GET(self):
        if not self.path.rstrip("/").endswith("/usage"):
            self.send_error(404)
            return
        run = run_id(self.path)
        body = json.dumps({"run": run, **USAGE[run]}).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))))
        if self.log_path:
            with open(self.log_path, "a") as f:
                f.write(json.dumps({"path": self.path, "body": request}) + "\n")
        item = reply(request)
        usage = {"input_tokens": 1000, "input_tokens_details": {"cached_tokens": 0},
                 "output_tokens": 20, "output_tokens_details": {"reasoning_tokens": 5}, "total_tokens": 1020}
        totals = USAGE[run_id(self.path)]
        totals.update(requests=1, input_tokens=1000, output_tokens=20, reasoning_tokens=5)
        response = {"id": "resp_stub", "object": "response", "status": "completed", "model": request.get("model"),
                    "output": [item], "usage": usage}
        events = [{"type": "response.created", "response": {**response, "status": "in_progress", "output": []}},
                  {"type": "response.output_item.added", "output_index": 0, "item": item},
                  {"type": "response.output_item.done", "output_index": 0, "item": item},
                  {"type": "response.completed", "response": response}]
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for event in events:
            self.wfile.write(f"event: {event['type']}\ndata: {json.dumps(event)}\n\n".encode())
        self.wfile.flush()

    def log_message(self, *args):
        pass


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--listen", default="127.0.0.1:8788")
    parser.add_argument("--log")
    args = parser.parse_args()
    host, port = args.listen.rsplit(":", 1)
    Handler.log_path = args.log
    print(f"stub model on http://{host}:{port}", flush=True)
    http.server.ThreadingHTTPServer((host, int(port)), Handler).serve_forever()


if __name__ == "__main__":
    main()
