use rustls as _; // Enable the ring provider for tokio-tungstenite.
mod coder;
mod wire;

use rmcp::{
    ServerHandler, ServiceExt,
    handler::server::wrapper::Parameters,
    model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig},
    schemars, tool, tool_handler, tool_router,
};
use serde::{Deserialize, de::value::StrDeserializer};
use std::process::ExitCode;

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
#[repr(i32)]
enum State {
    Working = 0,
    Idle = 1,
    Complete = 2,
    Failure = 3,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Progress {
    state: State,
    /// Public summary, 1–160 UTF-8 bytes. Never include secrets.
    #[schemars(length(min = 1, max = 160))]
    message: String,
    /// Optional public link (http, https or file). Never include credentials.
    uri: Option<String>,
}

struct Reporter;

#[tool_router]
impl Reporter {
    /// Append a status to this Coder workspace app. Use working at start and meaningful milestones,
    /// idle when blocked on input, complete on success, failure on terminal errors. Avoid heartbeats.
    #[tool]
    async fn report_progress(
        &self,
        Parameters(progress): Parameters<Progress>,
    ) -> Result<CallToolResult, rmcp::ErrorData> {
        Ok(match coder::report(progress).await {
            Ok(()) => CallToolResult::success(vec![ContentBlock::text("Progress reported.")]),
            Err(message) => CallToolResult::error(vec![ContentBlock::text(message)]),
        })
    }
}

#[tool_handler]
impl ServerHandler for Reporter {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(
            Implementation::new(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION")),
        )
    }
}

const USAGE: &str = "Usage:
  coder-progress-mcp [serve]
  coder-progress-mcp report <working|idle|complete|failure> <message> [--uri <URI>]

Start the stdio MCP server or publish one status (1–160 UTF-8 bytes).
Set CODER_AGENT_URL, CODER_AGENT_TOKEN and CODER_PROGRESS_APP_SLUG.";

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let result = match args.as_slice() {
        [] => serve().await,
        [cmd] if cmd == "serve" => serve().await,
        [cmd] if cmd == "--help" || cmd == "-h" => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        [cmd, state, message, rest @ ..] if cmd == "report" => {
            let uri = match rest {
                [] => None,
                [flag, value] if flag == "--uri" && value.to_str().is_some() => {
                    value.to_str().map(str::to_owned)
                }
                _ => {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                }
            };
            let state = state.to_str().and_then(|s| {
                State::deserialize(StrDeserializer::<serde::de::value::Error>::new(s)).ok()
            });
            let (Some(state), Some(message)) = (state, message.to_str()) else {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            };
            coder::report(Progress {
                state,
                message: message.to_owned(),
                uri,
            })
            .await
            .map(|()| println!("Progress reported."))
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

async fn serve() -> Result<(), &'static str> {
    Reporter
        .serve(rmcp::transport::stdio())
        .await
        .map_err(|_| "MCP initialization failed.")?
        .waiting()
        .await
        .map_err(|_| "MCP server failed.")?;
    Ok(())
}
