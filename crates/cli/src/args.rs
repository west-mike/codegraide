//! Command-line grammar and validation, independent of execution.
use crate::review_context;
use clap::{Parser, Subcommand, ValueEnum};
use codegraide_core::{CallDirection, DependencyDirection, FileCategory};
use std::path::PathBuf;
#[derive(Debug, Parser)]
#[command(
    name = "codegraide",
    version,
    about = "Tool to analyze a code repository",
    after_help = "Run codegraide <COMMAND> --help for all options, examples and configuration formats.\nUse -h for a short option list; --help includes the full reference."
)]
pub(crate) struct Args {
    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Compare committed Python, C++ and Rust functions and retrieve bounded review context
    #[command(after_help = "Use --help for examples and reference retrieval details.", after_long_help = include_str!("help/review-context.txt"))]
    ReviewContext(review_context::ReviewContextArgs),
    /// Inventory the files and languages found in a repository
    #[command(after_help = "Use --help for examples and configuration details.", after_long_help = include_str!("help/inventory.txt"))]
    Inventory {
        /// Path to the repository
        #[arg(value_name = "PATH", default_value = ".")]
        path: PathBuf,

        /// Include files matching a repository-relative glob even when Git ignores them
        #[arg(long, value_name = "GLOB", action = clap::ArgAction::Append)]
        include_ignored: Vec<String>,

        /// Layer an explicit JSON ruleset over codegraide's embedded defaults
        #[arg(long, value_name = "PATH")]
        config: Option<PathBuf>,

        /// Enumerate Git-ignored files and directories for exact counts and paths
        #[arg(long)]
        audit_ignored: bool,

        /// Suppress nonfatal configuration and categorization warnings
        #[arg(long)]
        no_warnings: bool,

        /// Print category paths (source/documentation/configuration/data/assets/uncategorized/all); terminal-only, may repeat
        #[arg(long, value_name = "CATEGORY", action = clap::ArgAction::Append)]
        list_files: Vec<FileListSelection>,

        /// Output format
        #[arg(long, value_enum, default_value_t = InventoryOutputFormat::Terminal)]
        format: InventoryOutputFormat,
    },
    /// Parse supported source files and report syntax recovery diagnostics
    #[command(after_help = "Use --help for examples and configuration details.", after_long_help = concat!(include_str!("help/analyze.txt"), include_str!("help/policy.txt")))]
    Analyze {
        /// File or directory to analyze
        #[arg(value_name = "PATH", default_value = ".")]
        path: PathBuf,

        /// Select repository-relative paths with a full-match regular expression; may repeat
        #[arg(long = "match", value_name = "REGEX", action = clap::ArgAction::Append)]
        match_patterns: Vec<String>,

        /// Include files matching a repository-relative glob even when Git ignores them
        #[arg(long, value_name = "GLOB", action = clap::ArgAction::Append)]
        include_ignored: Vec<String>,

        /// Print all diagnostics, or diagnostics for one exact file; may repeat
        #[arg(
            long,
            value_name = "FILE",
            num_args = 0..=1,
            action = clap::ArgAction::Append,
            default_missing_value = "__ALL_DIAGNOSTICS__"
        )]
        diagnostics: Vec<String>,

        /// Print complete symbols, imports, and measurements, or details for one exact file
        #[arg(
            long,
            value_name = "FILE",
            num_args = 0..=1,
            action = clap::ArgAction::Append,
            default_missing_value = "__ALL_DETAILS__"
        )]
        details: Vec<String>,

        /// Load an explicit review policy file
        #[arg(long, value_name = "PATH")]
        policy: Option<PathBuf>,

        /// Require human review at this cyclomatic-complexity score
        #[arg(long, value_name = "SCORE")]
        complexity_review_at: Option<u64>,

        /// Block at this cyclomatic-complexity score
        #[arg(long, value_name = "SCORE")]
        complexity_block_at: Option<u64>,

        /// Disable the policy-file cyclomatic-complexity block threshold
        #[arg(long, conflicts_with = "complexity_block_at")]
        no_complexity_block: bool,

        /// Disable documentation coverage extraction and reporting
        #[arg(long, conflicts_with = "documentation_review_below")]
        no_documentation_coverage: bool,

        /// Include conventional Python test files in documentation coverage
        #[arg(long, conflicts_with = "no_documentation_coverage")]
        include_tests: bool,

        /// Require human review when documentation coverage is below this percentage
        #[arg(long, value_name = "PERCENT", value_parser = parse_percentage)]
        documentation_review_below: Option<u8>,

        /// Exit 0 for pass, 2 for review required, 3 for blocked (errors use 1)
        #[arg(long)]
        gate: bool,

        /// JSON profile; review requires --format json, full preserves all facts
        #[arg(long, value_enum, default_value_t = ReportProfile::Full)]
        profile: ReportProfile,

        /// Limit rankings and findings in compact output profiles
        #[arg(long, value_name = "COUNT", value_parser = parse_positive_usize)]
        top: Option<usize>,

        /// Output format
        #[arg(long, value_enum, default_value_t = AnalyzeOutputFormat::Terminal)]
        format: AnalyzeOutputFormat,
    },
    /// Report Python module, class, function, and method docstring coverage
    #[command(after_help = "Use --help for examples and configuration details.", after_long_help = concat!(include_str!("help/comments.txt"), include_str!("help/policy.txt")))]
    Comments {
        /// File or directory to analyze
        #[arg(value_name = "PATH", default_value = ".")]
        path: PathBuf,

        /// Select repository-relative paths with a full-match regular expression; may repeat
        #[arg(long = "match", value_name = "REGEX", action = clap::ArgAction::Append)]
        match_patterns: Vec<String>,

        /// Include files matching a repository-relative glob even when Git ignores them
        #[arg(long, value_name = "GLOB", action = clap::ArgAction::Append)]
        include_ignored: Vec<String>,

        /// Load an explicit review policy file
        #[arg(long, value_name = "PATH")]
        policy: Option<PathBuf>,

        /// Require human review when documentation coverage is below this percentage
        #[arg(long, value_name = "PERCENT", value_parser = parse_percentage)]
        documentation_review_below: Option<u8>,

        /// Include conventional Python test files in documentation coverage
        #[arg(long)]
        include_tests: bool,

        /// Limit missing and unavailable symbol details
        #[arg(long, value_name = "COUNT", value_parser = parse_positive_usize)]
        top: Option<usize>,

        /// Return 0 when the configured threshold passes and 2 when review is required
        #[arg(long)]
        gate: bool,

        /// Output format
        #[arg(long, value_enum, default_value_t = CommentsOutputFormat::Terminal)]
        format: CommentsOutputFormat,
    },
    /// Resolve supported language dependencies and build language-pure graphs
    #[command(after_help = "Use --help for examples and configuration details.", after_long_help = include_str!("help/dependencies.txt"))]
    Dependencies {
        /// Project directory to analyze
        #[arg(value_name = "PATH", default_value = ".")]
        path: PathBuf,

        /// Analyze only this dependency language; may repeat
        #[arg(long, value_name = "LANGUAGE", action = clap::ArgAction::Append)]
        language: Vec<String>,

        /// C++ compilation database used for header search paths
        #[arg(long, value_name = "FILE")]
        compile_commands: Option<PathBuf>,

        /// Python interpreter used for standard-library and installed-package resolution
        #[arg(long, value_name = "EXECUTABLE", conflicts_with = "venv")]
        python: Option<PathBuf>,

        /// Virtual-environment directory used for installed-package resolution
        #[arg(long, value_name = "DIRECTORY", conflicts_with = "python")]
        venv: Option<PathBuf>,

        /// Focus the view on one local dependency unit; may repeat
        #[arg(
            long,
            value_name = "UNIT",
            action = clap::ArgAction::Append,
            conflicts_with_all = ["path_from", "path_to", "closure"]
        )]
        focus: Vec<String>,

        /// Traverse dependencies, dependents, or both from a focus or closure root
        #[arg(long, value_enum, conflicts_with_all = ["path_from", "path_to"])]
        direction: Option<DependencyDirectionArgument>,

        /// Traversal depth from focused units; zero shows only the focus and its cycle
        #[arg(long, value_name = "N", requires = "focus")]
        depth: Option<usize>,

        /// Find the shortest exact local dependency path from this unit
        #[arg(
            long,
            value_name = "UNIT",
            requires = "path_to",
            conflicts_with_all = ["focus", "depth", "cycles_only", "closure", "direction"]
        )]
        path_from: Option<String>,

        /// Find the shortest exact local dependency path to this unit
        #[arg(
            long,
            value_name = "UNIT",
            requires = "path_from",
            conflicts_with_all = ["focus", "depth", "cycles_only", "closure", "direction"]
        )]
        path_to: Option<String>,

        /// Show the complete exact local dependency or dependent closure
        #[arg(
            long,
            value_name = "UNIT",
            conflicts_with_all = ["focus", "depth", "cycles_only", "path_from", "path_to"]
        )]
        closure: Option<String>,

        /// Keep only exact dependency relations; remove inferred and uncertain relations
        #[arg(long)]
        exact_only: bool,

        /// Show repository-local units and relations, including inferred relations
        #[arg(long)]
        local_only: bool,

        /// Show only cyclic local strongly connected components
        #[arg(long)]
        cycles_only: bool,

        /// Exclude type-checking-only imports before graph construction
        #[arg(long)]
        exclude_type_only: bool,

        /// Exclude imports guarded by ImportError handling before graph construction
        #[arg(long)]
        exclude_optional: bool,

        /// Exclude imports inside functions, methods, or lambdas before graph construction
        #[arg(long)]
        exclude_callable_local: bool,

        /// Exclude conditionally executed imports before graph construction
        #[arg(long)]
        exclude_conditional: bool,

        /// Limit terminal fan-in and fan-out rankings
        #[arg(long, value_name = "COUNT", value_parser = parse_positive_usize)]
        top: Option<usize>,

        /// Output format
        #[arg(long, value_enum, default_value_t = DependencyOutputFormat::Terminal)]
        format: DependencyOutputFormat,

        /// Write an HTML bundle directory (default: codegraide-dependencies); requires --format html
        #[arg(long, value_name = "DIRECTORY")]
        output: Option<PathBuf>,

        /// Open the interactive HTML graph in the default browser
        #[arg(long)]
        open: bool,
    },
    /// Explore Python or C++ symbols and conservative written-call targets
    #[command(after_help = "Use --help for examples and configuration details.", after_long_help = include_str!("help/calls.txt"))]
    Calls {
        /// Project directory to analyze
        #[arg(value_name = "PATH", default_value = ".")]
        path: PathBuf,

        /// Analyze one call language; required when multiple supported languages are present
        #[arg(long, value_enum)]
        language: Option<CallLanguageArgument>,

        /// C++ compilation database used only for include visibility metadata
        #[arg(long, value_name = "FILE")]
        compile_commands: Option<PathBuf>,

        /// C++ architectural-group definition file
        #[arg(long, value_name = "FILE")]
        architecture: Option<PathBuf>,

        /// Python interpreter used for import-boundary resolution
        #[arg(long, value_name = "EXECUTABLE", conflicts_with = "venv")]
        python: Option<PathBuf>,

        /// Virtual-environment directory used for import-boundary resolution
        #[arg(long, value_name = "DIRECTORY", conflicts_with = "python")]
        venv: Option<PathBuf>,

        /// Focus on one symbol selector such as shop.service::Client.send; may repeat
        #[arg(long, value_name = "SYMBOL", action = clap::ArgAction::Append)]
        focus: Vec<String>,

        /// Traverse callers, callees, or both from focused symbols
        #[arg(long, value_enum, requires = "focus")]
        direction: Option<CallDirectionArgument>,

        /// Traversal depth from focused symbols
        #[arg(long, value_name = "N", requires = "focus")]
        depth: Option<usize>,

        /// Keep only exact call relations; remove inferred and other uncertain relations
        #[arg(long)]
        exact_only: bool,

        /// Show project symbols and local calls, including inferred calls
        #[arg(long)]
        local_only: bool,

        /// Show only recursive local strongly connected components
        #[arg(long)]
        cycles_only: bool,

        /// Output format
        #[arg(long, value_enum, default_value_t = CallOutputFormat::Terminal)]
        format: CallOutputFormat,

        /// Write HTML to this file (default: codegraide-call-graph.html); requires --format html
        #[arg(long, value_name = "FILE")]
        output: Option<PathBuf>,

        /// Open HTML output in the default browser
        #[arg(long)]
        open: bool,

        /// Embed function bodies and call-site context in HTML output
        #[arg(long)]
        include_source: bool,

        /// Nested expansion depth, 1-10 (default: 3); requires --include-source and HTML
        #[arg(long, value_name = "N", value_parser = clap::value_parser!(u8).range(1..=10))]
        max_expansion_depth: Option<u8>,
    },
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, ValueEnum)]
pub(crate) enum CallLanguageArgument {
    Python,
    Cpp,
    Rust,
}

impl CallLanguageArgument {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Python => "python",
            Self::Cpp => "cpp",
            Self::Rust => "rust",
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, ValueEnum)]
pub(crate) enum InventoryOutputFormat {
    Terminal,
    Json,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, ValueEnum)]
pub(crate) enum AnalyzeOutputFormat {
    Terminal,
    Json,
    Gate,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, ValueEnum)]
pub(crate) enum CommentsOutputFormat {
    Terminal,
    Json,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, ValueEnum)]
pub(crate) enum DependencyOutputFormat {
    Terminal,
    Json,
    Mermaid,
    Dot,
    Html,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, ValueEnum)]
pub(crate) enum CallOutputFormat {
    Terminal,
    Json,
    Html,
    Mermaid,
    Dot,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, ValueEnum)]
pub(crate) enum DependencyDirectionArgument {
    Dependencies,
    Dependents,
    Both,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, ValueEnum)]
pub(crate) enum CallDirectionArgument {
    Callers,
    Callees,
    Both,
}

impl From<CallDirectionArgument> for CallDirection {
    fn from(value: CallDirectionArgument) -> Self {
        match value {
            CallDirectionArgument::Callers => Self::Callers,
            CallDirectionArgument::Callees => Self::Callees,
            CallDirectionArgument::Both => Self::Both,
        }
    }
}

impl From<DependencyDirectionArgument> for DependencyDirection {
    fn from(value: DependencyDirectionArgument) -> Self {
        match value {
            DependencyDirectionArgument::Dependencies => Self::Dependencies,
            DependencyDirectionArgument::Dependents => Self::Dependents,
            DependencyDirectionArgument::Both => Self::Both,
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, ValueEnum)]
pub(crate) enum ReportProfile {
    Full,
    Review,
}

#[derive(Debug, Clone, Copy, Eq, Ord, PartialEq, PartialOrd, ValueEnum)]
pub(crate) enum FileListSelection {
    Source,
    Documentation,
    Configuration,
    Data,
    Assets,
    Uncategorized,
    All,
}

impl FileListSelection {
    pub(crate) fn category(self) -> Option<FileCategory> {
        match self {
            Self::Source => Some(FileCategory::Source),
            Self::Documentation => Some(FileCategory::Documentation),
            Self::Configuration => Some(FileCategory::Configuration),
            Self::Data => Some(FileCategory::Data),
            Self::Assets => Some(FileCategory::Assets),
            Self::Uncategorized => Some(FileCategory::Uncategorized),
            Self::All => None,
        }
    }
}

fn parse_positive_usize(value: &str) -> Result<usize, String> {
    let parsed = value
        .parse::<usize>()
        .map_err(|_| "COUNT must be a positive integer".to_owned())?;
    if parsed == 0 {
        return Err("COUNT must be a positive integer".to_owned());
    }
    Ok(parsed)
}

fn parse_percentage(value: &str) -> Result<u8, String> {
    let parsed = value
        .parse::<u8>()
        .map_err(|_| "PERCENT must be an integer between 1 and 100".to_owned())?;
    if !(1..=100).contains(&parsed) {
        return Err("PERCENT must be an integer between 1 and 100".to_owned());
    }
    Ok(parsed)
}
