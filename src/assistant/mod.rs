#[path = "sessionHistory.rs"]
pub mod session_history;

pub fn module_names() -> &'static [&'static str] {
    &["sessionHistory"]
}
