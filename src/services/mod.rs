pub mod compact;
pub mod lsp;
pub mod mcp;
pub mod oauth;
pub mod plugins;

pub fn service_names() -> &'static [&'static str] {
    &["compact", "mcp", "oauth", "lsp", "plugins"]
}
