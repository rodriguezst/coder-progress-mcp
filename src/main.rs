use rustls as _; // Enable the ring provider for tokio-tungstenite.
mod coder;
mod wire;

use rmcp::{
    ServerHandler, ServiceExt,
    handler::server::wrapper::Parameters,
    model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig},
    schemars, tool, tool_handler, tool_router,
};
use serde::Deserialize;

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

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let server = Reporter;
    server
        .serve(rmcp::transport::stdio())
        .await?
        .waiting()
        .await?;
    Ok(())
}
