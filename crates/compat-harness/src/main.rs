use anyhow::{Context, Result, anyhow};
use chrono::{DateTime, Utc};
use clap::{Parser, Subcommand};
use commands::public_names as current_slash_commands;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use tools::{ImplementationStatus, built_in_public_names, built_in_specs, normalize_public_name};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum SurfaceKind {
    Command,
    Tool,
    Crate,
    Subsystem,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum BaselineStatus {
    Real,
    Moderate,
    Stub,
    Claimed,
    Observed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ParityBaseline {
    name: String,
    surface_kind: SurfaceKind,
    implementation_status: Option<BaselineStatus>,
    behavior_notes: Option<String>,
    source_ref: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ModuleParityRecord {
    reference_path: String,
    mirror_path: String,
    implemented: bool,
    source_ref: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ImportEdgeRecord {
    source: String,
    target: String,
    implemented: bool,
    source_ref: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct OwnershipRecord {
    surface: String,
    owner_path: String,
    implemented: bool,
    source_ref: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ModuleManifest {
    #[serde(default)]
    root_entry_files: Vec<String>,
    #[serde(default)]
    top_level_dirs: Vec<String>,
    #[serde(default)]
    module_paths: Vec<String>,
    #[serde(default)]
    feature_flags: Vec<String>,
    #[serde(default)]
    parity_records: Vec<ModuleParityRecord>,
    #[serde(default)]
    import_edges: Vec<ImportEdgeRecord>,
    #[serde(default)]
    ownership: Vec<OwnershipRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Surface {
    source: String,
    commit: Option<String>,
    commands: Vec<String>,
    tools: Vec<String>,
    subsystems: Vec<String>,
    workspace_layout: Vec<String>,
    notes: Vec<String>,
    baselines: Vec<ParityBaseline>,
    #[serde(default)]
    module_manifest: ModuleManifest,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ParityManifest {
    generated_at: DateTime<Utc>,
    repo1: Surface,
    repo2: Surface,
    current: Surface,
}

#[derive(Debug, Parser)]
#[command(name = "compat-harness")]
struct Cli {
    #[command(subcommand)]
    command: HarnessCommand,
}

#[derive(Debug, Subcommand)]
enum HarnessCommand {
    Freeze {
        #[arg(long)]
        repo1: PathBuf,
        #[arg(long)]
        repo2: Option<PathBuf>,
        #[arg(long)]
        out: PathBuf,
    },
    Score {
        #[arg(long)]
        manifest: PathBuf,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        HarnessCommand::Freeze { repo1, repo2, out } => freeze(repo1, repo2, out),
        HarnessCommand::Score { manifest } => score(manifest),
    }
}

fn freeze(repo1: PathBuf, repo2: Option<PathBuf>, out: PathBuf) -> Result<()> {
    let repo2 = resolve_repo2_path(repo2)?;
    let manifest = ParityManifest {
        generated_at: Utc::now(),
        repo1: scan_reference_repo("repo1", &repo1)?,
        repo2: scan_repo2_parity(&repo2)?,
        current: current_surface()?,
    };
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(out, toml::to_string_pretty(&manifest)?)?;
    Ok(())
}

fn score(manifest_path: PathBuf) -> Result<()> {
    let manifest: ParityManifest = toml::from_str(&std::fs::read_to_string(manifest_path)?)?;
    let current = current_surface()?;
    let repo2_real_tools = filter_baselines(
        &manifest.repo2.baselines,
        SurfaceKind::Tool,
        Some(BaselineStatus::Real),
    );
    let repo2_moderate_tools = filter_baselines(
        &manifest.repo2.baselines,
        SurfaceKind::Tool,
        Some(BaselineStatus::Moderate),
    );
    let repo2_stub_tools = filter_baselines(
        &manifest.repo2.baselines,
        SurfaceKind::Tool,
        Some(BaselineStatus::Stub),
    );
    let promoted_stub_tools = promoted_stub_tools(&manifest.repo2.baselines, &current.baselines);
    let repo1_category_scores =
        repo1_category_scores(&manifest.repo1.baselines, &current.baselines);
    let repo1_root_entry_file_parity = coverage(
        &current.module_manifest.root_entry_files,
        &manifest.repo1.module_manifest.root_entry_files,
    );
    let repo1_directory_parity = coverage(
        &current.module_manifest.top_level_dirs,
        &manifest.repo1.module_manifest.top_level_dirs,
    );
    let repo1_module_path_parity = coverage(
        &current.module_manifest.module_paths,
        &manifest.repo1.module_manifest.module_paths,
    );
    let repo1_feature_flag_parity = coverage(
        &current.module_manifest.feature_flags,
        &manifest.repo1.module_manifest.feature_flags,
    );
    let repo1_import_edge_parity = record_coverage(
        &current.module_manifest.import_edges,
        &manifest.repo1.module_manifest.import_edges,
    );
    let repo1_ownership_coverage = ownership_coverage(
        &current.module_manifest.ownership,
        &manifest.repo1.module_manifest.ownership,
    );
    let repo1_structural_gate = repo1_root_entry_file_parity >= 100.0
        && repo1_directory_parity >= 100.0
        && repo1_module_path_parity >= 99.0
        && repo1_import_edge_parity >= 100.0
        && repo1_ownership_coverage >= 100.0;

    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "repo1_command_coverage": coverage(&current.commands, &manifest.repo1.commands),
            "repo1_tool_coverage": coverage(&current.tools, &manifest.repo1.tools),
            "repo1_category_scores": repo1_category_scores,
            "repo1_root_entry_file_parity": repo1_root_entry_file_parity,
            "repo1_directory_parity": repo1_directory_parity,
            "repo1_module_path_parity": repo1_module_path_parity,
            "repo1_feature_flag_parity": repo1_feature_flag_parity,
            "repo1_import_edge_parity": repo1_import_edge_parity,
            "repo1_ownership_coverage": repo1_ownership_coverage,
            "repo1_structural_gate": repo1_structural_gate,
            "repo2_command_coverage": coverage(&current.commands, &manifest.repo2.commands),
            "repo2_tool_coverage": coverage(&current.tools, &manifest.repo2.tools),
            "repo2_real_tool_coverage": coverage(&current.tools, &repo2_real_tools),
            "repo2_moderate_tool_coverage": coverage(&current.tools, &repo2_moderate_tools),
            "repo2_stub_tool_surface": coverage(&current.tools, &repo2_stub_tools),
            "repo2_stub_promoted_count": promoted_stub_tools.len(),
            "repo2_stub_promoted_tools": promoted_stub_tools,
            "repo2_workspace_layout": manifest.repo2.workspace_layout,
            "current_subsystems": current.subsystems,
        }))?
    );
    Ok(())
}

fn resolve_repo2_path(repo2: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(repo2) = repo2 {
        return Ok(repo2);
    }
    let default = PathBuf::from("/Users/star/proj_out/_refs/claw-code-parity");
    if default.exists() {
        Ok(default)
    } else {
        Err(anyhow!(
            "repo2 baseline is required; pass --repo2 or clone claw-code-parity to {}",
            default.display()
        ))
    }
}

fn scan_reference_repo(label: &str, path: &Path) -> Result<Surface> {
    let commands = scan_commands(&path.join("src/commands"))?;
    let tools = scan_tool_dirs(&path.join("src/tools"))?;
    let subsystems = scan_top_level_dirs(&path.join("src"))?;
    let readme = std::fs::read_to_string(path.join("README.md")).unwrap_or_default();
    let workspace_layout = if path.join("rust/crates").exists() {
        scan_top_level_dirs(&path.join("rust/crates"))?
    } else {
        scan_top_level_dirs(path)?
    };
    let module_manifest = scan_module_manifest(&path.join("src"), Some(&readme), false)?;

    let mut baselines = Vec::new();
    baselines.extend(commands.iter().cloned().map(|name| ParityBaseline {
        name,
        surface_kind: SurfaceKind::Command,
        implementation_status: Some(BaselineStatus::Observed),
        behavior_notes: None,
        source_ref: format!("{}/src/commands", path.display()),
    }));
    baselines.extend(tools.iter().cloned().map(|name| ParityBaseline {
        name,
        surface_kind: SurfaceKind::Tool,
        implementation_status: Some(BaselineStatus::Observed),
        behavior_notes: None,
        source_ref: format!("{}/src/tools", path.display()),
    }));
    baselines.extend(subsystems.iter().cloned().map(|name| ParityBaseline {
        name,
        surface_kind: SurfaceKind::Subsystem,
        implementation_status: Some(BaselineStatus::Observed),
        behavior_notes: None,
        source_ref: format!("{}/src", path.display()),
    }));

    Ok(Surface {
        source: format!("{}:{}", label, path.display()),
        commit: git_head(path).ok(),
        commands,
        tools,
        subsystems,
        workspace_layout,
        notes: vec!["filesystem scan".to_string()],
        baselines,
        module_manifest,
    })
}

fn scan_repo2_parity(path: &Path) -> Result<Surface> {
    let root_readme = std::fs::read_to_string(path.join("README.md"))
        .context("failed to read repo2 README.md")?;
    let rust_readme = std::fs::read_to_string(path.join("rust/README.md"))
        .context("failed to read repo2 rust/README.md")?;
    let parity = std::fs::read_to_string(path.join("PARITY.md"))
        .context("failed to read repo2 PARITY.md")?;

    let mut baselines = parse_repo2_command_baselines(&rust_readme);
    baselines.extend(parse_repo2_tool_baselines(&parity)?);

    let commands = filter_baselines(&baselines, SurfaceKind::Command, None);
    let tools = filter_baselines(&baselines, SurfaceKind::Tool, None);
    let mut subsystems = scan_top_level_dirs(&path.join("src"))?;
    subsystems.extend(parse_root_layout_entries(&root_readme));
    subsystems.sort();
    subsystems.dedup();

    let workspace_layout = {
        let mut layout = parse_rust_workspace_entries(&rust_readme);
        if layout.is_empty() && path.join("rust/crates").exists() {
            layout = scan_top_level_dirs(&path.join("rust/crates"))?;
        }
        layout
    };

    Ok(Surface {
        source: format!("repo2:{}", path.display()),
        commit: git_head(path).ok(),
        commands,
        tools,
        subsystems,
        workspace_layout,
        notes: vec![
            "scanned rust/README.md for public commands and workspace layout".to_string(),
            "scanned PARITY.md for tool implementation status".to_string(),
            "scanned repository layout for top-level subsystems".to_string(),
        ],
        baselines,
        module_manifest: ModuleManifest::default(),
    })
}

fn current_surface() -> Result<Surface> {
    let mut commands = current_slash_commands();
    commands.extend([
        "prompt".to_string(),
        "login".to_string(),
        "logout".to_string(),
        "init".to_string(),
        "doctor".to_string(),
        "self-update".to_string(),
        "sessions".to_string(),
        "serve".to_string(),
        "voice".to_string(),
        "index".to_string(),
        "remote".to_string(),
        "tui".to_string(),
    ]);
    commands.sort();
    commands.dedup();

    let mut tools = built_in_public_names();
    tools.sort();
    tools.dedup();

    let subsystems = scan_top_level_dirs(Path::new("src"))?;
    let workspace_layout = scan_top_level_dirs(Path::new("crates"))?;
    let module_manifest = scan_module_manifest(Path::new("src"), None, true)?;

    let mut baselines = Vec::new();
    baselines.extend(commands.iter().cloned().map(|name| ParityBaseline {
        name,
        surface_kind: SurfaceKind::Command,
        implementation_status: Some(BaselineStatus::Observed),
        behavior_notes: None,
        source_ref: "workspace::commands".to_string(),
    }));
    for spec in built_in_specs() {
        baselines.push(ParityBaseline {
            name: spec.name.clone(),
            surface_kind: SurfaceKind::Tool,
            implementation_status: Some(match spec.implementation_status {
                ImplementationStatus::Real => BaselineStatus::Real,
                ImplementationStatus::Moderate => BaselineStatus::Moderate,
                ImplementationStatus::Stub => BaselineStatus::Stub,
            }),
            behavior_notes: Some(spec.description),
            source_ref: format!("workspace::tools::{}", spec.capability_id),
        });
        for alias in spec.alias_names {
            baselines.push(ParityBaseline {
                name: alias,
                surface_kind: SurfaceKind::Tool,
                implementation_status: Some(match spec.implementation_status {
                    ImplementationStatus::Real => BaselineStatus::Real,
                    ImplementationStatus::Moderate => BaselineStatus::Moderate,
                    ImplementationStatus::Stub => BaselineStatus::Stub,
                }),
                behavior_notes: None,
                source_ref: format!("workspace::tools::{}", spec.capability_id),
            });
        }
    }

    Ok(Surface {
        source: "current_workspace".to_string(),
        commit: git_head(Path::new(".")).ok(),
        commands,
        tools,
        subsystems,
        workspace_layout,
        notes: vec!["alias-aware registry scan".to_string()],
        baselines,
        module_manifest,
    })
}

fn parse_repo2_command_baselines(readme: &str) -> Vec<ParityBaseline> {
    let mut names = BTreeSet::new();
    let cli_line = Regex::new(r"^\s{2}([a-z][a-z0-9-]*)\b").unwrap();
    let mut in_cli_flags = false;
    let mut in_code_block = false;
    let mut in_command_listing = false;
    let mut in_slash_section = false;

    for line in readme.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("## CLI Flags") {
            in_cli_flags = true;
            in_code_block = false;
            in_command_listing = false;
            continue;
        }
        if trimmed.starts_with("## Slash Commands") {
            in_slash_section = true;
            continue;
        }
        if trimmed.starts_with("## ")
            && !trimmed.starts_with("## CLI Flags")
            && !trimmed.starts_with("## Slash Commands")
        {
            in_cli_flags = false;
            in_code_block = false;
            in_command_listing = false;
            in_slash_section = false;
        }

        if in_cli_flags && trimmed.starts_with("```") {
            in_code_block = !in_code_block;
            continue;
        }

        if in_cli_flags && in_code_block {
            if trimmed == "Commands:" {
                in_command_listing = true;
                continue;
            }
            if in_command_listing {
                if trimmed.is_empty() {
                    continue;
                }
                if let Some(capture) = cli_line.captures(line) {
                    names.insert(capture[1].to_string());
                }
            }
        }

        if in_slash_section && line.starts_with('|') {
            if let Some(name) = extract_backtick_value(line) {
                names.insert(
                    name.trim_start_matches('/')
                        .split_whitespace()
                        .next()
                        .unwrap_or_default()
                        .to_string(),
                );
            }
        }
    }

    names
        .into_iter()
        .map(|name| ParityBaseline {
            name,
            surface_kind: SurfaceKind::Command,
            implementation_status: Some(BaselineStatus::Claimed),
            behavior_notes: Some("declared in rust/README.md".to_string()),
            source_ref: "rust/README.md".to_string(),
        })
        .collect()
}

fn parse_repo2_tool_baselines(parity: &str) -> Result<Vec<ParityBaseline>> {
    #[derive(Clone, Copy)]
    enum Section {
        None,
        Real,
        Stub,
    }

    let mut section = Section::None;
    let mut baselines = Vec::new();

    for line in parity.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("### Real Implementations") {
            section = Section::Real;
            continue;
        }
        if trimmed.starts_with("### Stubs Only") {
            section = Section::Stub;
            continue;
        }
        if !trimmed.starts_with('|') || trimmed.contains("|------") || trimmed.contains("| Tool |")
        {
            continue;
        }

        let cells = trimmed
            .trim_matches('|')
            .split('|')
            .map(|cell| cell.trim())
            .collect::<Vec<_>>();
        if cells.len() < 2 {
            continue;
        }

        let raw_name = strip_markdown(cells[0]);
        if raw_name.is_empty() {
            continue;
        }
        let notes = cells
            .last()
            .map(|value| strip_markdown(value))
            .unwrap_or_default();
        let status = match section {
            Section::Real => {
                if notes.to_ascii_lowercase().contains("moderate parity") {
                    BaselineStatus::Moderate
                } else {
                    BaselineStatus::Real
                }
            }
            Section::Stub => BaselineStatus::Stub,
            Section::None => continue,
        };

        for name in split_public_names(&raw_name) {
            baselines.push(ParityBaseline {
                name,
                surface_kind: SurfaceKind::Tool,
                implementation_status: Some(status.clone()),
                behavior_notes: if notes.is_empty() {
                    None
                } else {
                    Some(notes.clone())
                },
                source_ref: "PARITY.md".to_string(),
            });
        }
    }

    if baselines.is_empty() {
        return Err(anyhow!("failed to parse tool baselines from PARITY.md"));
    }

    Ok(baselines)
}

fn parse_root_layout_entries(readme: &str) -> Vec<String> {
    parse_tree_entries(readme)
        .into_iter()
        .filter(|entry| !entry.contains('/'))
        .collect()
}

fn parse_rust_workspace_entries(readme: &str) -> Vec<String> {
    parse_tree_entries(readme)
        .into_iter()
        .filter_map(|entry| {
            let trimmed = entry.trim_end_matches('/');
            if trimmed == "crates" || !trimmed.contains('/') {
                return None;
            }
            trimmed
                .split('/')
                .next_back()
                .map(|segment| segment.to_string())
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn parse_tree_entries(readme: &str) -> Vec<String> {
    let tree_line = Regex::new(r"^[│\s]*[├└]──\s+([A-Za-z0-9._/-]+)").unwrap();
    let mut entries = Vec::new();
    let mut in_code_block = false;
    for line in readme.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code_block = !in_code_block;
            continue;
        }
        if !in_code_block {
            continue;
        }
        if let Some(capture) = tree_line.captures(line) {
            entries.push(capture[1].trim_end_matches('/').to_string());
        }
    }
    entries
}

fn scan_commands(path: &Path) -> Result<Vec<String>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let mut names = BTreeSet::new();
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        if entry.file_type()?.is_dir() {
            names.insert(name);
            continue;
        }
        if let Some(stem) = Path::new(&name).file_stem().and_then(|stem| stem.to_str()) {
            if !stem.eq_ignore_ascii_case("index") {
                names.insert(stem.to_string());
            }
        }
    }
    Ok(names.into_iter().collect())
}

fn scan_tool_dirs(path: &Path) -> Result<Vec<String>> {
    let names = scan_commands(path)?;
    Ok(names
        .into_iter()
        .filter(|name| !matches!(name.as_str(), "shared" | "testing" | "utils"))
        .map(|name| normalize_tool_name(&name))
        .collect())
}

fn scan_top_level_dirs(path: &Path) -> Result<Vec<String>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let mut names = BTreeSet::new();
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            names.insert(entry.file_name().to_string_lossy().to_string());
        }
    }
    Ok(names.into_iter().collect())
}

fn scan_root_entry_files(path: &Path) -> Result<Vec<String>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let mut names = BTreeSet::new();
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name == "lib.rs" {
            continue;
        }
        if let Some(stem) = Path::new(&name).file_stem().and_then(|stem| stem.to_str()) {
            names.insert(stem.to_string());
        }
    }
    Ok(names.into_iter().collect())
}

fn scan_second_level_paths(path: &Path) -> Result<Vec<String>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let mut names = BTreeSet::new();
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let top = entry.file_name().to_string_lossy().to_string();
        for child in std::fs::read_dir(entry.path())? {
            let child = child?;
            let child_name = child.file_name().to_string_lossy().to_string();
            if child.file_type()?.is_dir() {
                names.insert(format!("{top}/{child_name}"));
            } else if let Some(stem) = Path::new(&child_name)
                .file_stem()
                .and_then(|stem| stem.to_str())
            {
                if stem != "mod" {
                    names.insert(format!("{top}/{stem}"));
                }
            }
        }
    }
    Ok(names.into_iter().collect())
}

fn scan_module_manifest(
    path: &Path,
    readme: Option<&str>,
    current: bool,
) -> Result<ModuleManifest> {
    let root_entry_files = scan_root_entry_files(path)?;
    let top_level_dirs = scan_top_level_dirs(path)?;
    let module_paths = scan_second_level_paths(path)?;
    let feature_flags = if current {
        parse_current_feature_flags(path)?
    } else {
        readme
            .map(parse_feature_flags_from_readme)
            .unwrap_or_default()
    };
    let source_ref = if current {
        "current::src".to_string()
    } else {
        path.display().to_string()
    };
    let parity_records = build_parity_records(
        &root_entry_files,
        &top_level_dirs,
        &module_paths,
        &source_ref,
    );
    let import_edges = build_import_edges(path, &source_ref)?;
    let ownership = build_ownership_records(&root_entry_files, &top_level_dirs, &source_ref);
    Ok(ModuleManifest {
        root_entry_files,
        top_level_dirs,
        module_paths,
        feature_flags,
        parity_records,
        import_edges,
        ownership,
    })
}

fn build_parity_records(
    root_entry_files: &[String],
    top_level_dirs: &[String],
    module_paths: &[String],
    source_ref: &str,
) -> Vec<ModuleParityRecord> {
    let mut records = Vec::new();
    for name in root_entry_files {
        records.push(ModuleParityRecord {
            reference_path: name.clone(),
            mirror_path: format!("src/{name}.rs"),
            implemented: true,
            source_ref: source_ref.to_string(),
        });
    }
    for name in top_level_dirs {
        records.push(ModuleParityRecord {
            reference_path: name.clone(),
            mirror_path: format!("src/{name}"),
            implemented: true,
            source_ref: source_ref.to_string(),
        });
    }
    for name in module_paths {
        records.push(ModuleParityRecord {
            reference_path: name.clone(),
            mirror_path: format!("src/{name}"),
            implemented: true,
            source_ref: source_ref.to_string(),
        });
    }
    records
}

fn build_ownership_records(
    root_entry_files: &[String],
    top_level_dirs: &[String],
    source_ref: &str,
) -> Vec<OwnershipRecord> {
    let mut records = Vec::new();
    for name in root_entry_files {
        records.push(OwnershipRecord {
            surface: name.clone(),
            owner_path: format!("src/{name}.rs"),
            implemented: true,
            source_ref: source_ref.to_string(),
        });
    }
    for name in top_level_dirs {
        records.push(OwnershipRecord {
            surface: name.clone(),
            owner_path: format!("src/{name}"),
            implemented: true,
            source_ref: source_ref.to_string(),
        });
    }
    records
}

fn build_import_edges(path: &Path, source_ref: &str) -> Result<Vec<ImportEdgeRecord>> {
    expected_import_edges()
        .into_iter()
        .map(|(source, target)| {
            Ok(ImportEdgeRecord {
                source: source.to_string(),
                target: target.to_string(),
                implemented: edge_present(path, source, target),
                source_ref: source_ref.to_string(),
            })
        })
        .collect()
}

fn expected_import_edges() -> Vec<(&'static str, &'static str)> {
    vec![
        ("main", "commands"),
        ("main", "tools"),
        ("main", "QueryEngine"),
        ("main", "screens"),
        ("commands", "commands/*"),
        ("tools", "tools/*"),
        ("bridge", "bridgeMessaging"),
        ("bridge", "bridgePermissionCallbacks"),
        ("bridge", "replBridge"),
        ("bridge", "sessionRunner"),
        ("services", "compact"),
        ("services", "mcp"),
        ("services", "oauth"),
        ("services", "lsp"),
        ("services", "plugins"),
        ("tasks", "state"),
        ("tasks", "memdir"),
        ("tasks", "remote"),
    ]
}

fn edge_present(src_root: &Path, source: &str, target: &str) -> bool {
    if !surface_exists(src_root, source) {
        return false;
    }
    if target.ends_with("/*") {
        let name = target.trim_end_matches("/*");
        return src_root.join(name).is_dir();
    }
    if matches!(source, "bridge" | "services") {
        return second_level_surface_exists(src_root, source, target);
    }
    surface_exists(src_root, target)
}

fn surface_exists(src_root: &Path, name: &str) -> bool {
    let dir = src_root.join(name);
    dir.exists()
        || std::fs::read_dir(src_root)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .any(|entry| {
                entry
                    .file_type()
                    .map(|kind| kind.is_file())
                    .unwrap_or(false)
                    && entry
                        .path()
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .map(|stem| stem == name)
                        .unwrap_or(false)
            })
}

fn second_level_surface_exists(src_root: &Path, parent: &str, name: &str) -> bool {
    let dir = src_root.join(parent);
    dir.join(name).exists()
        || std::fs::read_dir(dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .any(|entry| {
                entry
                    .path()
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .map(|stem| stem == name)
                    .unwrap_or(false)
            })
}

fn parse_feature_flags_from_readme(readme: &str) -> Vec<String> {
    readme
        .lines()
        .find_map(|line| line.split_once("Notable flags:").map(|(_, flags)| flags))
        .map(|flags| {
            flags
                .split(',')
                .map(|flag| flag.trim().trim_matches('`').to_string())
                .filter(|flag| !flag.is_empty())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect()
        })
        .unwrap_or_default()
}

fn parse_current_feature_flags(src_root: &Path) -> Result<Vec<String>> {
    let path = src_root.join("setup.rs");
    if !path.exists() {
        return Ok(Vec::new());
    }
    let body = std::fs::read_to_string(path)?;
    let regex = Regex::new(r#""([A-Z_]+)""#).unwrap();
    Ok(regex
        .captures_iter(&body)
        .map(|capture| capture[1].to_string())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect())
}

fn normalize_tool_name(value: &str) -> String {
    let trimmed = value.trim_end_matches("Tool");
    match trimmed {
        "Bash" | "PowerShell" => "shell".to_string(),
        "FileRead" => "read_file".to_string(),
        "FileWrite" => "write_file".to_string(),
        "FileEdit" => "edit_file".to_string(),
        "Glob" => "glob_search".to_string(),
        "Grep" => "grep_search".to_string(),
        "WebFetch" => "WebFetch".to_string(),
        "WebSearch" => "WebSearch".to_string(),
        "Sleep" => "Sleep".to_string(),
        "SyntheticOutput" => "StructuredOutput".to_string(),
        "ListMcpResources" => "ListMcpResources".to_string(),
        "ReadMcpResource" => "ReadMcpResource".to_string(),
        "RemoteTrigger" => "RemoteTrigger".to_string(),
        "Skill" => "Skill".to_string(),
        "TodoWrite" => "TodoWrite".to_string(),
        "ToolSearch" => "ToolSearch".to_string(),
        "NotebookEdit" => "NotebookEdit".to_string(),
        "Config" => "Config".to_string(),
        "EnterPlanMode" => "EnterPlanMode".to_string(),
        "ExitPlanMode" => "ExitPlanMode".to_string(),
        "TaskCreate" => "TaskCreate".to_string(),
        "TaskGet" => "TaskGet".to_string(),
        "TaskList" => "TaskList".to_string(),
        "TaskUpdate" => "TaskUpdate".to_string(),
        "TaskStop" => "TaskStop".to_string(),
        "TaskOutput" => "TaskOutput".to_string(),
        "TeamCreate" => "TeamCreate".to_string(),
        "TeamDelete" => "TeamDelete".to_string(),
        other => other.to_string(),
    }
}

fn strip_markdown(value: &str) -> String {
    value.replace("**", "").replace('`', "").trim().to_string()
}

fn split_public_names(value: &str) -> Vec<String> {
    value
        .split('/')
        .map(|part| part.trim().to_string())
        .collect()
}

fn extract_backtick_value(line: &str) -> Option<String> {
    let start = line.find('`')?;
    let end = line[start + 1..].find('`')?;
    Some(line[start + 1..start + 1 + end].to_string())
}

fn filter_baselines(
    baselines: &[ParityBaseline],
    kind: SurfaceKind,
    status: Option<BaselineStatus>,
) -> Vec<String> {
    baselines
        .iter()
        .filter(|baseline| baseline.surface_kind == kind)
        .filter(|baseline| match &status {
            Some(status) => baseline.implementation_status.as_ref() == Some(status),
            None => true,
        })
        .map(|baseline| baseline.name.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn git_head(path: &Path) -> Result<String> {
    let output = Command::new("git")
        .args(["-C", &path.display().to_string(), "rev-parse", "HEAD"])
        .output()?;
    if !output.status.success() {
        return Err(anyhow!("git rev-parse failed for {}", path.display()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn coverage(current: &[String], expected: &[String]) -> f64 {
    if expected.is_empty() {
        return 100.0;
    }
    let current = current
        .iter()
        .map(|value| normalize_match_key(value))
        .collect::<BTreeSet<_>>();
    let expected = expected
        .iter()
        .map(|value| normalize_match_key(value))
        .collect::<BTreeSet<_>>();
    let matched = expected
        .iter()
        .filter(|item| current.contains(*item))
        .count() as f64;
    (matched / expected.len() as f64) * 100.0
}

fn record_coverage(current: &[ImportEdgeRecord], expected: &[ImportEdgeRecord]) -> f64 {
    if expected.is_empty() {
        return 100.0;
    }
    let current = current
        .iter()
        .filter(|record| record.implemented)
        .map(|record| {
            format!(
                "{}->{}",
                normalize_match_key(&record.source),
                normalize_match_key(&record.target)
            )
        })
        .collect::<BTreeSet<_>>();
    let expected = expected
        .iter()
        .map(|record| {
            format!(
                "{}->{}",
                normalize_match_key(&record.source),
                normalize_match_key(&record.target)
            )
        })
        .collect::<BTreeSet<_>>();
    let matched = expected
        .iter()
        .filter(|item| current.contains(*item))
        .count() as f64;
    (matched / expected.len() as f64) * 100.0
}

fn ownership_coverage(current: &[OwnershipRecord], expected: &[OwnershipRecord]) -> f64 {
    if expected.is_empty() {
        return 100.0;
    }
    let current = current
        .iter()
        .filter(|record| record.implemented)
        .map(|record| normalize_match_key(&record.surface))
        .collect::<BTreeSet<_>>();
    let expected = expected
        .iter()
        .map(|record| normalize_match_key(&record.surface))
        .collect::<BTreeSet<_>>();
    let matched = expected
        .iter()
        .filter(|item| current.contains(*item))
        .count() as f64;
    (matched / expected.len() as f64) * 100.0
}

fn normalize_match_key(value: &str) -> String {
    let command = value
        .trim_start_matches('/')
        .split_whitespace()
        .next()
        .unwrap_or_default();
    normalize_public_name(command)
}

fn promoted_stub_tools(repo2: &[ParityBaseline], current: &[ParityBaseline]) -> Vec<String> {
    let current_status = current
        .iter()
        .filter(|baseline| baseline.surface_kind == SurfaceKind::Tool)
        .filter_map(|baseline| {
            baseline
                .implementation_status
                .as_ref()
                .map(|status| (normalize_match_key(&baseline.name), status.clone()))
        })
        .collect::<std::collections::HashMap<_, _>>();

    repo2
        .iter()
        .filter(|baseline| baseline.surface_kind == SurfaceKind::Tool)
        .filter(|baseline| baseline.implementation_status == Some(BaselineStatus::Stub))
        .filter_map(|baseline| {
            let key = normalize_match_key(&baseline.name);
            current_status
                .get(&key)
                .filter(|status| {
                    **status == BaselineStatus::Moderate || **status == BaselineStatus::Real
                })
                .map(|_| baseline.name.clone())
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn repo1_category_scores(
    repo1: &[ParityBaseline],
    current: &[ParityBaseline],
) -> serde_json::Value {
    let categories = [
        (
            "interactive_flows",
            vec![
                "help",
                "status",
                "diff",
                "review",
                "summary",
                "brief",
                "ctx_viz",
                "debug-tool-call",
                "autofix-pr",
                "files",
                "doctor",
            ],
            Vec::<&str>::new(),
        ),
        (
            "config_settings",
            vec![
                "config",
                "env",
                "model",
                "permissions",
                "theme",
                "output-style",
                "privacy-settings",
                "mock-limits",
                "rate-limit-options",
                "sandbox-toggle",
                "install",
            ],
            vec!["Config"],
        ),
        (
            "session_resume_memory",
            vec![
                "session",
                "resume",
                "sessions",
                "memory",
                "clear",
                "compact",
                "export",
                "rewind",
                "share",
                "copy",
                "stats",
                "usage",
                "tag",
                "teleport",
                "backfill-sessions",
            ],
            vec!["TodoWrite"],
        ),
        (
            "system_integrations",
            vec![
                "bridge",
                "bridge-kick",
                "desktop",
                "mobile",
                "ide",
                "chrome",
                "voice",
                "remote-env",
                "remote-setup",
                "mcp",
                "install-github-app",
                "install-slack-app",
                "oauth-refresh",
                "terminalSetup",
            ],
            vec![
                "RemoteTrigger",
                "LSP",
                "ListMcpResources",
                "ReadMcpResource",
                "MCP",
                "McpAuth",
                "PowerShell",
            ],
        ),
        (
            "extension_subsystems",
            vec![
                "plugin",
                "reload-plugins",
                "hooks",
                "skills",
                "tasks",
                "agents",
                "passes",
                "advisor",
                "brief",
            ],
            vec![
                "Skill",
                "Agent",
                "TodoWrite",
                "TaskCreate",
                "TaskGet",
                "TaskList",
                "TaskStop",
                "TaskUpdate",
                "TaskOutput",
                "TeamCreate",
                "TeamDelete",
                "CronCreate",
                "CronDelete",
                "CronList",
            ],
        ),
    ];

    let mut scores = serde_json::Map::new();
    for (name, command_names, tool_names) in categories {
        let expected = category_surface(repo1, &command_names, &tool_names);
        let actual = category_surface(current, &command_names, &tool_names);
        scores.insert(
            name.to_string(),
            serde_json::json!(coverage(&actual, &expected)),
        );
    }
    serde_json::Value::Object(scores)
}

fn category_surface(
    baselines: &[ParityBaseline],
    command_names: &[&str],
    tool_names: &[&str],
) -> Vec<String> {
    let command_names = command_names
        .iter()
        .map(|name| normalize_match_key(name))
        .collect::<BTreeSet<_>>();
    let tool_names = tool_names
        .iter()
        .map(|name| normalize_match_key(name))
        .collect::<BTreeSet<_>>();

    baselines
        .iter()
        .filter_map(|baseline| match baseline.surface_kind {
            SurfaceKind::Command
                if command_names.contains(&normalize_match_key(&baseline.name)) =>
            {
                Some(format!("cmd:{}", baseline.name))
            }
            SurfaceKind::Tool if tool_names.contains(&normalize_match_key(&baseline.name)) => {
                Some(format!("tool:{}", baseline.name))
            }
            _ => None,
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_repo2_readme_commands() {
        let readme = r#"
## CLI Flags
```text
Commands:
  prompt <text>      One-shot prompt
  login              Authenticate
```

## Slash Commands (REPL)
| Command | Description |
|---------|-------------|
| `/help` | Show help |
| `/status` | Show status |
"#;
        let names = parse_repo2_command_baselines(readme)
            .into_iter()
            .map(|item| item.name)
            .collect::<BTreeSet<_>>();
        assert!(names.contains("prompt"));
        assert!(names.contains("login"));
        assert!(names.contains("help"));
        assert!(names.contains("status"));
    }

    #[test]
    fn parses_repo2_parity_status_buckets() {
        let parity = r#"
### Real Implementations (behavioral parity — varying depth)
| Tool | Rust Impl | Behavioral Notes |
|------|-----------|-----------------|
| **bash** | `runtime::bash` | subprocess exec — **strong parity** |
| **WebFetch** | `tools` | URL fetch — **moderate parity** |

### Stubs Only (surface parity, no behavior)
| Tool | Status | Notes |
|------|--------|-------|
| **TaskCreate** | stub | needs sub-agent runtime |
"#;
        let baselines = parse_repo2_tool_baselines(parity).unwrap();
        let bash = baselines
            .iter()
            .find(|baseline| baseline.name == "bash")
            .unwrap();
        let web_fetch = baselines
            .iter()
            .find(|baseline| baseline.name == "WebFetch")
            .unwrap();
        let task_create = baselines
            .iter()
            .find(|baseline| baseline.name == "TaskCreate")
            .unwrap();
        assert_eq!(bash.implementation_status, Some(BaselineStatus::Real));
        assert_eq!(
            web_fetch.implementation_status,
            Some(BaselineStatus::Moderate)
        );
        assert_eq!(
            task_create.implementation_status,
            Some(BaselineStatus::Stub)
        );
    }
}
