pub mod doctor;
pub mod repl;
pub mod resume;

pub fn screen_names() -> Vec<String> {
    vec![
        "doctor".to_string(),
        "repl".to_string(),
        "resume".to_string(),
    ]
}
