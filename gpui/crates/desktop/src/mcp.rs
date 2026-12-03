//! The GPUI build's MCP server. The tools are upstream's; this binary points
//! them at this build's data folder, where the running app publishes its
//! command channel.

use std::sync::Arc;

use rmcp::ServiceExt;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    mdm_ipc::set_data_dir(mdm_core::store::data_dir());
    if let Some(arg) = std::env::args().nth(1) {
        match arg.as_str() {
            "--version" | "-V" => {
                println!("misterdownloadmanager-mcp {}", env!("CARGO_PKG_VERSION"))
            }
            _ => println!(
                "misterdownloadmanager-mcp: Mister Download Manager's MCP server, for AI \
                 assistants. The assistant starts it (no arguments) and talks to it on stdin and \
                 stdout. Setup: \
                 https://misterdownloadmanager.com/help/ai-assistants.html"
            ),
        }
        return Ok(());
    }
    let server = mdm_mcp::Server::new(Arc::new(mdm_ipc::request));
    server
        .serve(rmcp::transport::stdio())
        .await?
        .waiting()
        .await?;
    Ok(())
}
