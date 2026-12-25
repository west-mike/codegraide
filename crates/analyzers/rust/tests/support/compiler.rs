//! Offline compiler and runtime oracles for module-layout fixtures.
use std::path::Path;

pub(super) fn check(directory: &Path, features: &str) {
    execute(directory, features, &["check", "--all-targets"]);
}

pub(super) fn run(directory: &Path, features: &str) -> String {
    String::from_utf8(execute(directory, features, &["run"]).stdout).unwrap()
}

fn execute(directory: &Path, features: &str, command: &[&str]) -> std::process::Output {
    let compiler = std::process::Command::new("cargo")
        .args(command)
        .args(["--offline", "--quiet", "--features", features])
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(
        compiler.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&compiler.stdout),
        String::from_utf8_lossy(&compiler.stderr)
    );
    compiler
}
