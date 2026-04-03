#[path = "costHook.rs"]
pub mod cost_hook;
#[path = "cost-tracker.rs"]
pub mod cost_tracker;
#[path = "dialogLaunchers.rs"]
pub mod dialog_launchers;
#[path = "interactiveHelpers.rs"]
pub mod interactive_helpers;
#[path = "projectOnboardingState.rs"]
pub mod project_onboarding_state;
#[path = "QueryEngine.rs"]
pub mod query_engine;
#[path = "replLauncher.rs"]
pub mod repl_launcher;
#[path = "Tool.rs"]
pub mod tool;

pub mod assistant;
pub mod bootstrap;
pub mod bridge;
pub mod buddy;
pub mod cli;
#[path = "commands/mod.rs"]
pub mod command_modules;
#[path = "commands.rs"]
pub mod commands;
pub mod constants;
pub mod context;
pub mod coordinator;
pub mod entrypoints;
pub mod history;
pub mod hooks;
#[path = "ink/mod.rs"]
pub mod ink;
#[path = "ink.rs"]
pub mod ink_entry;
pub mod keybindings;
pub mod memdir;
pub mod migrations;
#[path = "native-ts/mod.rs"]
pub mod native_ts;
#[path = "outputStyles/mod.rs"]
pub mod output_styles;
pub mod plugins;
pub mod query;
pub mod remote;
pub mod schemas;
pub mod screens;
pub mod server;
pub mod services;
pub mod setup;
pub mod skills;
pub mod state;
pub mod tasks;
#[path = "tools/mod.rs"]
pub mod tool_modules;
#[path = "tools.rs"]
pub mod tools;
pub mod types;
pub mod upstreamproxy;
pub mod utils;
pub mod vim;
pub mod voice;

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn mirrored_entrypoints_and_cli_modules_are_live() {
        assert!(entrypoints::names().contains(&"cli"));
        assert!(cli::module_names().contains(&"structuredIO"));
        assert!(cli::command_names().contains(&"doctor".to_string()));
        assert!(cli::exit::should_exit("/exit"));
    }

    #[test]
    fn mirrored_support_modules_report_expected_shapes() {
        assert!(assistant::module_names().contains(&"sessionHistory"));
        assert!(bootstrap::module_names().contains(&"state"));
        assert!(hooks::permission_modes().contains(&"workspace-write"));
        assert!(schemas::schema_names().contains(&"config"));
        assert_eq!(utils::module_count_hint(), 329);
    }

    #[tokio::test]
    async fn root_commands_dispatch_stateful_reports() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let cwd = std::env::temp_dir().join(format!("clawcode-root-cmd-{unique}"));
        std::fs::create_dir_all(&cwd).unwrap();
        let mut engine = query_engine::QueryEngine::bootstrap(cwd.clone())
            .await
            .unwrap();

        let status = commands::dispatch(&mut engine, "/status").await.unwrap();
        let session = commands::dispatch(&mut engine, "/session").await.unwrap();
        let skills = commands::dispatch(&mut engine, "/skills").await.unwrap();

        assert!(status.output.contains("\"session_id\""));
        assert!(session.output.contains("\"current\""));
        assert!(skills.output.contains("\"skills\""));

        let _ = std::fs::remove_dir_all(cwd);
    }

    #[tokio::test]
    async fn root_tools_dispatch_stateful_reports() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let cwd = std::env::temp_dir().join(format!("clawcode-root-tool-{unique}"));
        std::fs::create_dir_all(&cwd).unwrap();
        std::fs::write(cwd.join("note.txt"), "alpha\nbeta\n").unwrap();

        let engine = query_engine::QueryEngine::bootstrap(cwd.clone())
            .await
            .unwrap();

        let read = engine
            .run_tool("read_file", serde_json::json!({"path": "note.txt"}))
            .await
            .unwrap();
        let todos = engine
            .run_tool(
                "TodoWrite",
                serde_json::json!({"todos": [{"id": "1", "content": "root-owned"}]}),
            )
            .await
            .unwrap();
        let search = engine
            .run_tool("ToolSearch", serde_json::json!({"query": "config"}))
            .await
            .unwrap();

        assert!(read.content.contains("alpha"));
        assert!(todos.content.contains("root-owned"));
        assert!(search.content.contains("Config"));

        let _ = std::fs::remove_dir_all(cwd);
    }
}
