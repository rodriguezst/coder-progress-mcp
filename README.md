# coder-progress-mcp

A local Rust MCP server and CLI for reporting progress in the Coder workspace dashboard.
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
  base=https://github.com/rodriguezst/coder-progress-mcp/releases/download/v0.2.0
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

Pass these environment variables to the MCP process or export them in the shell running the CLI.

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

## Use the MCP tool

Ask the coding agent to call `report_progress` at the start, meaningful milestones and
the end of a task. Registration alone does not trigger updates.

```json
{"state":"working","message":"Running integration tests"}
```

Optionally attach a link with `uri` (available in source builds after v0.2.0).

```json
{"state":"complete","message":"PR ready for review","uri":"https://github.com/owner/repo/pull/42"}
```

Use an absolute `https://`, `http://` or `file://` URI. Encode spaces as `%20`.
The link is part of the status history. Omit credentials, tokens and signed URLs.

Use `working` for active work, `idle` while waiting for input, `complete` for success and
`failure` for a terminal error. Messages must be nonblank and at most 160 UTF-8 bytes.
Each call appends to visible app history. Avoid secrets and heartbeat loops.

The server uses [UpdateAppStatus](https://github.com/coder/coder/blob/348c2b321bc34047d67be1f0cedb432fad333e19/agent/proto/agent.proto)
over Agent RPC 2.9 (dRPC over yamux over WebSocket) with role `progress-reporter`.
It opens one connection per call and expects an empty protobuf acknowledgment.
It does not retry or fall back to HTTP. If the connection drops or the 20-second
timeout expires, check the dashboard before resending. Other Agent API versions
may require changes to the wire implementation.

## Use the CLI

The CLI is available starting with v0.2.0. After installation, add
`$HOME/.local/bin` to your `PATH` and set the three environment variables above.

```sh
# Start the stdio MCP server. Omitting "serve" has the same effect.
coder-progress-mcp serve

# Or send one status directly from a shell, script or hook.
coder-progress-mcp report working "Running integration tests"
coder-progress-mcp report idle "Waiting for a deployment target"
coder-progress-mcp report complete "All tests passed"
coder-progress-mcp report complete "PR ready for review" --uri "https://github.com/owner/repo/pull/42"
coder-progress-mcp report failure "Build failed during dependency resolution"
```

Choose the command that matches the actual state. Each `report` invocation
writes one visible update and exits. Quote the message as a single argument.
The CLI prints `Progress reported.` after Coder acknowledges the update.
Exit codes are 0 for success, 1 for validation, configuration or delivery errors,
and 2 for incorrect command syntax or an unknown state. Use `--help` for usage.

## Optional progress instructions

Save the following as `coder-progress/SKILL.md` in your agent's skills directory.

**You can also put the instructions directly in `AGENTS.md` or `CLAUDE.md`.**
Copy only the text below the second `---` line and skip the separate skill file.

```markdown
---
name: coder-progress
description: Report coding task progress in the Coder workspace dashboard.
---

Use the report_progress MCP tool to keep the workspace dashboard up to date.

- Send working when starting a task and at meaningful milestones.
- Send idle when waiting for input or a dependency.
- Send complete when the requested work is finished.
- Send failure when an unresolved error prevents completion.

Keep each message nonblank and within 160 UTF-8 bytes. Omit secrets and
sensitive details. Avoid repetitive updates. If a call times out, check
the dashboard before retrying. Continue the main task when possible.
```

## Develop

```sh
cargo test --locked
cargo build --locked
python3 tests/smoke.py target/debug/coder-progress-mcp
```

With the three variables configured, append `--live` to the smoke command to write
one real `complete` status. The default smoke test uses fake credentials and no network.
Pushing a tag matching the package version (for example `v0.2.0`) runs the release workflow.
