# coder-progress-mcp

A local Rust MCP server that reports coding progress in the Coder workspace dashboard.
It exposes one stdio tool, `report_progress`. It needs an existing workspace app and the
workspace agent credential. No user login or separate service is required.

## Install inside a Linux workspace

Run this in a Coder image build or startup script before launching your MCP client.
Pin the release version in your template. The static binary uses the system CA store for TLS.

```sh
(
  set -eu
  case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64|arm64) arch=arm64 ;;
    *) echo "Unsupported CPU" >&2; exit 1 ;;
  esac
  base=https://github.com/rodriguezst/coder-progress-mcp/releases/download/v0.1.0
  asset=coder-progress-mcp-linux-$arch
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  cd "$tmp"
  curl -fsSLO "$base/$asset"
  curl -fsSLO "$base/checksums.txt"
  sha256sum --check --ignore-missing checksums.txt
  install -Dm755 "$asset" "$HOME/.local/bin/coder-progress-mcp"
)
```

## Configure

Pass these environment variables to the local MCP process.

| Variable | Value |
| --- | --- |
| `CODER_AGENT_URL` | Trusted deployment base URL. Use HTTPS in production. |
| `CODER_AGENT_TOKEN` | Workspace agent token, inherited at runtime. Keep it out of files and command arguments. |
| `CODER_PROGRESS_APP_SLUG` | Existing app slug on the same agent, for example `t3-code`. |

For Codex, add this to `~/.codex/config.toml`, adjusting the home directory as needed.

```toml
[mcp_servers.coder-progress]
command = "/home/coder/.local/bin/coder-progress-mcp"
env_vars = ["CODER_AGENT_URL", "CODER_AGENT_TOKEN", "CODER_PROGRESS_APP_SLUG"]
```

For other stdio clients, launch the same command without arguments and forward those
three variables. Set the slug in the template or client environment. Only trusted
workspace configuration should control the deployment URL because it receives the token.

## Use

Ask the coding agent to call `report_progress` at the start, meaningful milestones and
the end of a task. Registration alone does not trigger updates.

```json
{"state":"working","message":"Running integration tests"}
```

Use `working` for active work, `idle` while waiting for input, `complete` for success and
`failure` for a terminal error. Messages must be nonblank and at most 160 UTF-8 bytes.
Each call appends to visible app history. Avoid secrets and heartbeat loops.

The server uses [UpdateAppStatus](https://github.com/coder/coder/blob/348c2b321bc34047d67be1f0cedb432fad333e19/agent/proto/agent.proto)
over Agent RPC 2.9 (dRPC over yamux over WebSocket) with role `progress-reporter`.
It opens one connection per call and expects an empty protobuf acknowledgment.
It does not retry or fall back to HTTP. If the connection drops or the 20-second
timeout expires, check the dashboard before resending. Other Agent API versions
may require changes to the wire implementation.

## Develop

```sh
cargo test --locked
cargo build --locked
python3 tests/smoke.py target/debug/coder-progress-mcp
```

With the three variables configured, append `--live` to the smoke command to write
one real `complete` status. The default smoke test uses fake credentials and no network.
Pushing a tag matching the package version (for example `v0.1.0`) runs the release workflow.
