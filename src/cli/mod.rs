pub mod exit;
#[path = "ndjsonSafeStringify.rs"]
pub mod ndjson_safe_stringify;
pub mod print;
#[path = "remoteIO.rs"]
pub mod remote_io;
#[path = "structuredIO.rs"]
pub mod structured_io;
pub mod update;

pub fn module_names() -> &'static [&'static str] {
    &[
        "exit",
        "ndjsonSafeStringify",
        "print",
        "remoteIO",
        "structuredIO",
        "update",
    ]
}

pub fn command_names() -> Vec<String> {
    crate::entrypoints::cli::public_cli_commands()
}
