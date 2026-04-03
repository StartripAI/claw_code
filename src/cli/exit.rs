pub fn should_exit(input: &str) -> bool {
    matches!(input.trim(), "/exit" | "exit" | ":q")
}
