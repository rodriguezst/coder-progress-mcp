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
server = subprocess.Popen([sys.argv[1]], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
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
    if live:
        result = call(3, state="complete", message="coder-progress-mcp v0.1.0 live RPC test")
        print(result)
        assert result["result"]["isError"] is False
    else:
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
