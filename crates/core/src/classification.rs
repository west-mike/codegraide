//! Source recognition is independent of installed analysis capabilities.
use crate::source_model::LanguageId;
use std::path::Path;

pub fn detect_language(path: &Path) -> Option<LanguageId> {
    let raw_extension = path.extension()?.to_str()?;
    if raw_extension == "C" {
        return Some(LanguageId::new("cpp"));
    }
    let extension = raw_extension.to_ascii_lowercase();

    let language = match extension.as_str() {
        "py" | "pyi" => "python",
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "ts" | "mts" | "cts" | "tsx" => "typescript",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "go" => "go",
        "cs" => "csharp",
        "rb" => "ruby",
        "php" => "php",
        "swift" => "swift",
        "scala" => "scala",
        "sh" | "bash" | "zsh" => "shell",
        "lua" => "lua",
        "sql" => "sql",
        "html" | "htm" => "html",
        "css" => "css",
        "scss" | "sass" => "sass",
        "vue" => "vue",
        "svelte" => "svelte",
        "rs" => "rust",
        "c" => "c",
        "cc" | "cpp" | "cxx" | "h" | "hh" | "hpp" | "hxx" | "inl" | "ipp" | "tpp" | "cppm"
        | "ixx" | "mpp" | "ccm" | "cxxm" => "cpp",
        _ => return None,
    };

    Some(LanguageId::new(language))
}
