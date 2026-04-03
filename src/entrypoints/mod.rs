#[path = "agentSdkTypes.rs"]
pub mod agent_sdk_types;
pub mod cli;
pub mod init;
pub mod mcp;
pub mod remote;
pub mod repl;
#[path = "sandboxTypes.rs"]
pub mod sandbox_types;
pub mod server;
pub mod voice;

pub fn names() -> &'static [&'static str] {
    &[
        "cli",
        "init",
        "mcp",
        "remote",
        "repl",
        "server",
        "voice",
        "agentSdkTypes",
        "sandboxTypes",
    ]
}
