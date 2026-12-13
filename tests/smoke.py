"""Exercise stdio without network access unless explicitly run with --live."""
import json
import os
import subprocess
import sys

live = "--live" in sys.argv
env = os.environ.copy()
if not live:
    env.update(CODER_AGENT_TOKEN="fake-secret", CODER_AGENT_URL="invalid",
               CODER_PROGRESS_APP_SLUG="test")
    for args, code, expected in [
        (["--help"], 0, "Usage:"),
        (["report"], 2, "Usage:"),
        (["report", "complete", "done", "--uri"], 2, "Usage:"),
        (["report", "complete", "done", "--uri", "https://example.org"], 1, "CODER_AGENT_URL"),
        (["report", "idle", "test", "--uri", "ftp://example.org"], 1, "URI"),
        (["report", "idle", "test", "--uri", "https://example.org/fake-secret"], 1, "credential"),
        (["report", "unknown", "test"], 2, "Usage:"),
        (["report", "working", " "], 1, "nonblank"),
        (["report", "failure", "🙂" * 41], 1, "160 UTF-8 bytes"),
        (["report", "idle", "fake-secret"], 1, "credential"),
        (["report", "complete", "🙂" * 40], 1, "CODER_AGENT_URL"),
    ]:
        proc = subprocess.run([sys.argv[1], *args], input="", text=True, env=env,
                              capture_output=True, timeout=5)
        assert proc.returncode == code, proc
        assert expected in (proc.stderr if code else proc.stdout), proc
        assert "fake-secret" not in proc.stdout + proc.stderr

command = [sys.argv[1]]
if "--serve" in sys.argv:
    command.append("serve")
server = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          text=True, env=env)


def rpc(method, params, request_id=None):
    data = dict(jsonrpc="2.0", method=method, params=params)
    if request_id is not None:
        data["id"] = request_id
    print(json.dumps(data), file=server.stdin, flush=True)
    if request_id is not None:
        line = server.stdout.readline()
        assert env["CODER_AGENT_TOKEN"] not in line
        response = json.loads(line)
        assert response["id"] == request_id, response
        return response


def call(n, **args):
    return rpc("tools/call", {"name": "report_progress", "arguments": args}, n)


try:
    init = rpc("initialize", dict(protocolVersion="2025-06-18", capabilities={},
                                  clientInfo=dict(name="smoke", version="1")), 1)
    print(init["result"]["serverInfo"])
    rpc("notifications/initialized", {})
    tools = rpc("tools/list", {}, 2)["result"]["tools"]
    assert [t["name"] for t in tools] == ["report_progress"], tools
    assert set(tools[0]["inputSchema"]["required"]) == {"state", "message"}
    assert "uri" in tools[0]["inputSchema"]["properties"]
    if live:
        result = call(3, state="complete", message="coder-progress-mcp live RPC test")
        print(result)
        assert result["result"]["isError"] is False
    else:
        for uri, expected in [("file:///tmp/results", "CODER_AGENT_URL"),
                              ("javascript:alert(1)", "URI"),
                              ("https://example.org/fake-secret", "credential")]:
            result = call(10, state="complete", message="done", uri=uri)["result"]
            assert result["isError"] and expected in result["content"][0]["text"], result
        for i, args in enumerate([
            dict(state="working", message=" "),
            dict(state="idle", message="🙂" * 41),
            dict(state="complete", message="fake-secret"),
            dict(state="failure", message="valid message, invalid URL"),
            dict(state="unknown", message="bad state"),
            dict(state="working", message="test", slug="other"),
        ], 3):
            result = call(i, **args)
            assert "error" in result or result["result"]["isError"], result
finally:
    server.stdin.close()
    assert server.wait(timeout=5) == 0
