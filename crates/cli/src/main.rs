use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::args::{
    AnalyzeOutputFormat, Args, CallLanguageArgument, CallOutputFormat, Command,
    CommentsOutputFormat, DependencyOutputFormat, FileListSelection, InventoryOutputFormat,
    ReportProfile,
};
use clap::Parser;
mod args;

use codegraide_core::{
    AnalysisJsonReport, AnalysisOptions, CallGraphAnalysis, CallGraphView, CallJsonReport,
    DependencyBundleJsonReport, DependencyGraphInputExclusions, DependencyGraphQuery,
    DependencyGraphQueryResult, DependencyGraphView, DependencyJsonReport,
    DependencyLanguageJsonReport, DependencyNode, DependencyNodeKind, DependencyRelationKind,
    DocumentationJsonReport, FileCategory, GateJsonReport, InventoryJsonReport, InventoryOptions,
    MeasurementConcept, RepositoryAnalysis, RepositoryInventory, ReviewJsonReport, ReviewOptions,
    ReviewStatus, UnavailableDependencyLanguage, analyze_repository, call_node_name,
    explain_dependency_cycles, inventory_repository_with_options, render_call_dot,
    render_call_html_with_adapters, render_call_mermaid, render_dependency_dot,
    render_dependency_mermaid, review_status_code,
};

use crate::bootstrap::{BuiltinAnalyzerFeatures, build_builtin_analyzer_registry};

mod bootstrap;
mod call_command;
mod dependency_command;
use dependency_command::{DependencyRequest, LanguageDependencyRun};
mod call_resolution;
use call_command::CallRequest;
mod output;
mod report_bundle;
mod review_context;
mod review_context_render;

fn execute(terminal: &mut output::Terminal<'_>) -> ExitCode {
    let args = Args::parse();

    match &args.command {
        Command::Inventory {
            path,
            include_ignored,
            config,
            audit_ignored,
            no_warnings,
            list_files,
            format,
        } => run_inventory(
            terminal,
            path,
            &InventoryOptions {
                line_counters: crate::bootstrap::builtin_line_counters(),
                include_ignored: include_ignored.clone(),
                config_path: config.clone(),
                audit_ignored: *audit_ignored,
                emit_warnings: !no_warnings,
            },
            list_files,
            *format,
        ),
        Command::Analyze {
            path,
            match_patterns,
            include_ignored,
            diagnostics,
            details,
            policy,
            complexity_review_at,
            complexity_block_at,
            no_complexity_block,
            no_documentation_coverage,
            include_tests,
            documentation_review_below,
            gate,
            profile,
            top,
            format,
        } => run_analyze(
            terminal,
            &AnalyzeRequest {
                path,
                match_patterns,
                include_ignored,
                diagnostics,
                details,
                policy: policy.as_deref(),
                complexity_review_at: *complexity_review_at,
                complexity_block_at: *complexity_block_at,
                no_complexity_block: *no_complexity_block,
                no_documentation_coverage: *no_documentation_coverage,
                include_tests: *include_tests,
                documentation_review_below: *documentation_review_below,
                gate: *gate,
                profile: *profile,
                top: *top,
                format: *format,
            },
        ),
        Command::Comments {
            path,
            match_patterns,
            include_ignored,
            policy,
            documentation_review_below,
            include_tests,
            top,
            gate,
            format,
        } => run_comments(
            terminal,
            &CommentsRequest {
                path,
                match_patterns,
                include_ignored,
                policy: policy.as_deref(),
                documentation_review_below: *documentation_review_below,
                include_tests: *include_tests,
                top: *top,
                gate: *gate,
                format: *format,
            },
        ),
        Command::Dependencies {
            path,
            language,
            compile_commands,
            python,
            venv,
            focus,
            direction,
            depth,
            path_from,
            path_to,
            closure,
            exact_only,
            local_only,
            cycles_only,
            exclude_type_only,
            exclude_optional,
            exclude_callable_local,
            exclude_conditional,
            top,
            format,
            output,
            open,
        } => run_dependencies(
            terminal,
            &DependencyRequest {
                path,
                languages: language,
                compile_commands: compile_commands.as_deref(),
                python: python.as_deref(),
                venv: venv.as_deref(),
                focus,
                direction: *direction,
                depth: *depth,
                path_from: path_from.as_deref(),
                path_to: path_to.as_deref(),
                closure: closure.as_deref(),
                exact_only: *exact_only,
                local_only: *local_only,
                cycles_only: *cycles_only,
                exclusions: DependencyGraphInputExclusions {
                    type_only: *exclude_type_only,
                    optional: *exclude_optional,
                    callable_local: *exclude_callable_local,
                    conditional: *exclude_conditional,
                },
                top: *top,
                format: *format,
                output: output.as_deref(),
                open: *open,
            },
        ),
        Command::ReviewContext(args) => review_context::run(terminal, args),
        Command::Calls {
            path,
            language,
            compile_commands,
            architecture,
            python,
            venv,
            focus,
            direction,
            depth,
            exact_only,
            local_only,
            cycles_only,
            format,
            output,
            open,
            include_source,
            max_expansion_depth,
        } => run_calls(
            terminal,
            &CallRequest {
                path,
                language: *language,
                compile_commands: compile_commands.as_deref(),
                architecture: architecture.as_deref(),
                python: python.as_deref(),
                venv: venv.as_deref(),
                focus,
                direction: *direction,
                depth: *depth,
                exact_only: *exact_only,
                local_only: *local_only,
                cycles_only: *cycles_only,
                format: *format,
                output: output.as_deref(),
                open: *open,
                include_source: *include_source,
                max_expansion_depth: *max_expansion_depth,
            },
        ),
    }
}

fn run_inventory(
    terminal: &mut output::Terminal<'_>,
    path: &Path,
    options: &InventoryOptions,
    list_files: &[FileListSelection],
    format: InventoryOutputFormat,
) -> ExitCode {
    if format == InventoryOutputFormat::Json && !list_files.is_empty() {
        eprintln!("error: --list-files cannot be combined with --format json");
        return ExitCode::FAILURE;
    }

    let metadata = match path.metadata() {
        Ok(metadata) => metadata,
        Err(error) => {
            eprintln!("error: cannot access {}: {error}", path.display());
            return ExitCode::FAILURE;
        }
    };

    if !metadata.is_dir() {
        eprintln!("error: {} is not a directory", path.display());
        return ExitCode::FAILURE;
    }

    let inventory = match inventory_repository_with_options(path, options) {
        Ok(inventory) => inventory,
        Err(error) => {
            eprintln!("error: failed to inventory {}: {error}", path.display());
            return ExitCode::FAILURE;
        }
    };

    if format == InventoryOutputFormat::Json {
        return print_json(terminal, &inventory);
    }

    for diagnostic in &inventory.diagnostics {
        eprintln!("warning[{}]: {}", diagnostic.code, diagnostic.message);
    }

    print_summary(terminal, path, &inventory);
    print_requested_files(terminal, &inventory, list_files);

    if options.audit_ignored {
        print_ignored_paths(terminal, &inventory);
    }

    ExitCode::SUCCESS
}

fn print_json(terminal: &mut output::Terminal<'_>, inventory: &RepositoryInventory) -> ExitCode {
    let report = InventoryJsonReport::from_inventory(inventory);
    match serde_json::to_string_pretty(&report) {
        Ok(json) => {
            terminal.line(format_args!("{json}"));
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: could not serialize inventory report: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run_dependencies(
    terminal: &mut output::Terminal<'_>,
    request: &DependencyRequest<'_>,
) -> ExitCode {
    let dependency_command::PreparedDependencies { runs, unavailable } =
        match dependency_command::prepare(request) {
            Ok(prepared) => prepared,
            Err(error) => {
                eprintln!("error: {error}");
                return ExitCode::FAILURE;
            }
        };
    for run in &runs {
        for diagnostic in &run.diagnostics {
            eprintln!("warning[{}]: {diagnostic}", run.language);
        }
        if matches!(
            request.format,
            DependencyOutputFormat::Mermaid | DependencyOutputFormat::Dot
        ) && run.view.nodes.len() > 200
        {
            eprintln!(
                "warning[{}]: graph contains {} nodes; use --language, --focus, --local-only, or --cycles-only for a more readable view",
                run.language,
                run.view.nodes.len()
            );
        }
    }
    match request.format {
        DependencyOutputFormat::Terminal => {
            print_dependency_bundle_summary(terminal, request.path, &runs, &unavailable, request);
            ExitCode::SUCCESS
        }
        DependencyOutputFormat::Mermaid => {
            terminal.write(format_args!("{}", render_dependency_mermaid_bundle(&runs)));
            ExitCode::SUCCESS
        }
        DependencyOutputFormat::Dot => {
            terminal.write(format_args!("{}", render_dependency_dot_bundle(&runs)));
            ExitCode::SUCCESS
        }
        DependencyOutputFormat::Json => {
            print_dependency_bundle_json(terminal, &runs, unavailable, request)
        }
        DependencyOutputFormat::Html => emit_dependency_html_bundle(
            request.path,
            &runs,
            &unavailable,
            request.output,
            request.open,
        ),
    }
}

fn print_dependency_query(
    terminal: &mut output::Terminal<'_>,
    result: &DependencyGraphQueryResult,
) {
    match &result.query {
        DependencyGraphQuery::ShortestPath { from, to } => {
            if result.found {
                terminal.line(format_args!("Shortest dependency path ({from} -> {to}):"));
                terminal.line(format_args!(
                    "  {}",
                    result
                        .nodes
                        .iter()
                        .map(dependency_node_name)
                        .collect::<Vec<_>>()
                        .join(" -> ")
                ));
            } else {
                terminal.line(format_args!(
                    "No exact local dependency path found from {from} to {to}."
                ));
            }
        }
        DependencyGraphQuery::Closure { module, direction } => {
            terminal.line(format_args!("{} closure for {module}:", direction.as_str()));
            for node in &result.nodes {
                terminal.line(format_args!("  {}", dependency_node_name(node)));
            }
        }
    }
}

fn print_dependency_bundle_json(
    terminal: &mut output::Terminal<'_>,
    runs: &[LanguageDependencyRun],
    unavailable: Vec<UnavailableDependencyLanguage>,
    request: &DependencyRequest<'_>,
) -> ExitCode {
    let languages = runs
        .iter()
        .map(|run| DependencyLanguageJsonReport {
            language: run.language.clone(),
            resolver: run.resolver.clone(),
            graph: DependencyJsonReport::from_analysis_with_query_and_exclusions(
                &run.graph,
                &run.view,
                run.environment.clone(),
                run.query.as_ref(),
                request.exclusions,
            )
            .with_local_unit_kind(run.local_unit_kind),
        })
        .collect();
    match serde_json::to_string_pretty(&DependencyBundleJsonReport::new(languages, unavailable)) {
        Ok(json) => {
            terminal.line(format_args!("{json}"));
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: could not serialize dependency report: {error}");
            ExitCode::FAILURE
        }
    }
}

fn render_dependency_mermaid_bundle(runs: &[LanguageDependencyRun]) -> String {
    let mut output = String::from("flowchart LR\n");
    for run in runs {
        let slug = language_slug(&run.language);
        output.push_str(&format!(
            "  subgraph language_{slug}[\"{}\"]\n",
            run.language
        ));
        let rendered = render_dependency_mermaid(&run.view)
            .strip_prefix("flowchart LR\n")
            .unwrap_or_default()
            .replace("cluster_cycle_", &format!("{slug}_cycle_"));
        for line in rendered.lines() {
            output.push_str("    ");
            output.push_str(line);
            output.push('\n');
        }
        output.push_str("  end\n");
    }
    output
}

fn render_dependency_dot_bundle(runs: &[LanguageDependencyRun]) -> String {
    let mut output = String::from(
        "digraph dependencies {\n  rankdir=LR;\n  graph [fontname=\"Helvetica\"];\n  node [fontname=\"Helvetica\", style=filled];\n  edge [fontname=\"Helvetica\"];\n",
    );
    for run in runs {
        let slug = language_slug(&run.language);
        output.push_str(&format!(
            "  subgraph cluster_language_{slug} {{\n    label=\"{}\";\n",
            run.language.replace('"', "\\\"")
        ));
        let rendered = render_dependency_dot(&run.view);
        let body = rendered
            .strip_prefix("digraph dependencies {\n")
            .and_then(|value| value.strip_suffix("}\n"))
            .unwrap_or_default()
            .replace("cluster_cycle_", &format!("{slug}_cycle_"));
        for line in body.lines().skip(4) {
            output.push_str("    ");
            output.push_str(line);
            output.push('\n');
        }
        output.push_str("  }\n");
    }
    output.push_str("}\n");
    output
}

fn emit_dependency_html_bundle(
    project: &Path,
    runs: &[LanguageDependencyRun],
    unavailable: &[UnavailableDependencyLanguage],
    output: Option<&Path>,
    open: bool,
) -> ExitCode {
    let output = output.unwrap_or_else(|| Path::new("codegraide-dependencies"));
    let mut pages = Vec::<(String, String)>::new();
    let mut used_names = BTreeSet::new();
    let language_pages = runs
        .iter()
        .map(|run| {
            let filename = format!("{}.html", language_slug(&run.language));
            if !used_names.insert(filename.clone()) {
                return Err(format!(
                    "dependency language filenames collide at {filename:?}"
                ));
            }
            Ok((run.language.clone(), filename))
        })
        .collect::<Result<Vec<_>, String>>();
    let language_pages = match language_pages {
        Ok(pages) => pages,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::FAILURE;
        }
    };
    for (run, (_, filename)) in runs.iter().zip(&language_pages) {
        let mut presentation = codegraide_core::DependencyExplorerPresentation::new(
            &run.language,
            run.resolver.unit_kind,
        );
        presentation.node_labels = run.node_labels.clone();
        presentation
            .provenance
            .insert("resolver".into(), run.resolver.id.clone());
        presentation
            .provenance
            .insert("resolver_version".into(), run.resolver.version.clone());
        presentation.provenance.insert(
            "resolver_definition".into(),
            run.resolver.definition_version.clone(),
        );
        presentation.provenance.extend(run.input_provenance.clone());
        let rendered = codegraide_core::render_dependency_html_with_presentation(
            &run.view,
            run.query.as_ref(),
            &presentation,
        );
        let html = match rendered {
            Ok(html) => inject_dependency_navigation(&html, &run.language, &language_pages),
            Err(error) => {
                eprintln!(
                    "error: could not render {} dependency graph: {error}",
                    run.language
                );
                return ExitCode::FAILURE;
            }
        };
        pages.push((filename.clone(), html));
    }
    pages.push((
        "index.html".to_owned(),
        dependency_index_html(project, runs, unavailable, &language_pages),
    ));
    let generated_files = pages
        .iter()
        .map(|(name, _)| name.clone())
        .chain(std::iter::once(
            "codegraide-dependency-report.json".to_owned(),
        ))
        .collect::<Vec<_>>();
    let manifest = serde_json::json!({
        "format": "codegraide-dependency-html-bundle-v1",
        "generated_files": generated_files,
        "languages": language_pages.iter().map(|(language, file)| {
            serde_json::json!({"language": language, "file": file})
        }).collect::<Vec<_>>()
    });
    pages.push((
        "codegraide-dependency-report.json".to_owned(),
        serde_json::to_string_pretty(&manifest).expect("manifest serialization"),
    ));
    if let Err(error) = report_bundle::publish(output, &pages) {
        eprintln!(
            "error: could not publish dependency report {}: {error}",
            output.display()
        );
        return ExitCode::FAILURE;
    }
    eprintln!("wrote dependency report bundle to {}", output.display());
    if open {
        let index = output.join("index.html");
        if let Err(error) = open_in_default_browser(&index) {
            eprintln!(
                "error: could not open dependency report {}: {error}",
                index.display()
            );
            return ExitCode::FAILURE;
        }
        eprintln!("opened dependency report overview");
    }
    ExitCode::SUCCESS
}

fn language_slug(language: &str) -> String {
    let slug = language
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>();
    if slug.is_empty() {
        "language".to_owned()
    } else {
        slug
    }
}

fn inject_dependency_navigation(html: &str, current: &str, pages: &[(String, String)]) -> String {
    if pages.len() == 1 {
        return html.to_owned();
    }
    let mut navigation = String::from(
        "<nav class=\"language-tabs\" aria-label=\"Dependency languages\"><a href=\"index.html\">Overview</a>",
    );
    for (language, filename) in pages {
        navigation.push_str(&format!(
            "<a href=\"{}\"{}>{}</a>",
            html_escape(filename),
            if language == current {
                " aria-current=\"page\""
            } else {
                ""
            },
            html_escape(language)
        ));
    }
    navigation.push_str("</nav>");
    let style = "<style>.language-tabs{display:flex;gap:.45rem;padding:.65rem 1rem;background:var(--surface);border-bottom:1px solid var(--border);position:sticky;top:0;z-index:20}.language-tabs a{color:var(--text);text-decoration:none;padding:.45rem .7rem;border:1px solid var(--border);border-radius:.45rem}.language-tabs a[aria-current=page]{background:var(--accent-soft);border-color:var(--accent);color:var(--accent)}</style>";
    html.replacen("</head>", &format!("{style}</head>"), 1)
        .replacen("<body>", &format!("<body>{navigation}"), 1)
}

fn dependency_index_html(
    project: &Path,
    runs: &[LanguageDependencyRun],
    unavailable: &[UnavailableDependencyLanguage],
    pages: &[(String, String)],
) -> String {
    let mut cards = String::new();
    for (run, (_, filename)) in runs.iter().zip(pages) {
        cards.push_str(&format!(
            "<a class=\"card\" href=\"{}\"><h2>{}</h2><p>{} nodes · {} relations · {} cycles</p><p>Resolution: {} exact, {} inferred, {} context-dependent, {} unresolved</p></a>",
            html_escape(filename),
            html_escape(&run.language),
            run.graph.nodes.len(),
            run.graph.relations.len(),
            run.graph.cycles.len(),
            run.graph.coverage.exact_references,
            run.graph.coverage.inferred_references,
            run.graph.coverage.context_dependent_references,
            run.graph.coverage.unresolved_references
        ));
    }
    for language in unavailable {
        cards.push_str(&format!(
            "<div class=\"card unavailable\"><h2>{}</h2><p>Dependency resolver not installed.</p></div>",
            html_escape(&language.language)
        ));
    }
    let repository_name = project
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("repository");
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Codegraide Dependency Report</title><style>:root{{color-scheme:light dark;font-family:system-ui,sans-serif}}body{{margin:0;background:#f6f7fb;color:#18202b}}main{{max-width:960px;margin:auto;padding:2rem}}.tabs{{display:flex;gap:.5rem;margin:1rem 0 2rem}}.tabs a{{padding:.5rem .75rem;border:1px solid #cfd6e2;border-radius:.5rem;text-decoration:none;color:inherit}}.grid{{display:grid;grid-template-columns:repeat(auto-fit,minmax(260px,1fr));gap:1rem}}.card{{display:block;padding:1rem 1.2rem;background:white;border:1px solid #d9dee7;border-radius:.8rem;color:inherit;text-decoration:none;box-shadow:0 8px 24px #18202b12}}.card h2{{text-transform:uppercase;font-size:1rem}}.unavailable{{opacity:.7}}@media(prefers-color-scheme:dark){{body{{background:#11151c;color:#edf1f7}}.card{{background:#181e27;border-color:#303947}}}}</style></head><body><main><h1>Codegraide Dependency Report</h1><p>Repository: <strong>{}</strong>. Each language graph is isolated and loads in its own page.</p><nav class=\"tabs\">{}</nav><section class=\"grid\">{cards}</section></main></body></html>",
        html_escape(repository_name),
        pages
            .iter()
            .map(|(language, file)| format!(
                "<a href=\"{}\">{}</a>",
                html_escape(file),
                html_escape(language)
            ))
            .collect::<String>()
    )
}

fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn open_in_default_browser(path: &Path) -> io::Result<()> {
    let path = path.canonicalize()?;
    let mut command = if cfg!(target_os = "macos") {
        let mut command = std::process::Command::new("open");
        command.arg(&path);
        command
    } else if cfg!(target_os = "windows") {
        let mut command = std::process::Command::new("cmd");
        command.args(["/C", "start", ""]).arg(&path);
        command
    } else {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(&path);
        command
    };
    let status = command.status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "browser opener exited with status {status}"
        )))
    }
}

fn print_dependency_bundle_summary(
    terminal: &mut output::Terminal<'_>,
    path: &Path,
    runs: &[LanguageDependencyRun],
    unavailable: &[UnavailableDependencyLanguage],
    request: &DependencyRequest<'_>,
) {
    terminal.line(format_args!("Dependency project: {}", path.display()));
    terminal.line(format_args!(
        "Dependency languages: {}",
        if runs.is_empty() {
            "none".to_owned()
        } else {
            runs.iter()
                .map(|run| run.language.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        }
    ));
    for language in unavailable {
        terminal.line(format_args!(
            "Unavailable language: {} ({})",
            language.language, language.status
        ));
    }
    for run in runs {
        terminal.line(format_args!(
            "\n{} dependencies [{} {}]:",
            run.language.to_uppercase(),
            run.resolver.id,
            run.resolver.version
        ));
        for line in &run.summary_lines {
            terminal.line(format_args!("  {line}"));
        }
        if let Some(result) = &run.query {
            print_dependency_query(terminal, result);
            continue;
        }
        print_dependency_language_summary(terminal, run, request.exclusions, request.top);
    }
}

fn print_dependency_language_summary(
    terminal: &mut output::Terminal<'_>,
    run: &LanguageDependencyRun,
    exclusions: DependencyGraphInputExclusions,
    top: Option<usize>,
) {
    let graph = &run.graph;
    let view = &run.view;
    terminal.line(format_args!(
        "  Resolution coverage: total={} exact={} inferred={} ambiguous={} context-dependent={} unresolved={}",
        graph.coverage.total_references,
        graph.coverage.exact_references,
        graph.coverage.inferred_references,
        graph.coverage.ambiguous_references,
        graph.coverage.context_dependent_references,
        graph.coverage.unresolved_references
    ));
    let contexts = graph
        .relations
        .iter()
        .flat_map(|relation| relation.evidence.iter())
        .filter_map(|evidence| {
            evidence
                .reference
                .as_import()
                .map(|reference| reference.context)
        })
        .collect::<Vec<_>>();
    if !contexts.is_empty() {
        terminal.line(format_args!(
            "  Import contexts: type-only={} optional={} callable-local={} conditional={}",
            contexts
                .iter()
                .filter(|context| context.usage.as_str() == "type-checking-only")
                .count(),
            contexts
                .iter()
                .filter(|context| context.requirement.as_str() == "optional")
                .count(),
            contexts
                .iter()
                .filter(|context| context.scope.as_str() == "callable")
                .count(),
            contexts
                .iter()
                .filter(|context| context.conditional)
                .count()
        ));
    }
    let mut excluded = Vec::new();
    if exclusions.type_only {
        excluded.push("type-only");
    }
    if exclusions.optional {
        excluded.push("optional");
    }
    if exclusions.callable_local {
        excluded.push("callable-local");
    }
    if exclusions.conditional {
        excluded.push("conditional");
    }
    terminal.line(format_args!(
        "  Graph input exclusions: {}",
        if excluded.is_empty() {
            "none".to_owned()
        } else {
            excluded.join(", ")
        }
    ));
    terminal.line(format_args!(
        "  Graph: nodes={} relations={} cycles={} | view: nodes={} relations={}",
        graph.nodes.len(),
        graph.relations.len(),
        graph.cycles.len(),
        view.nodes.len(),
        view.relations.len()
    ));
    let limit = top.unwrap_or(10);
    if graph.coverage.inferred_references > 0 {
        print_local_structural_ranking(
            terminal,
            "Highest local fan-in (exact + inferred)",
            view,
            limit,
            true,
        );
        print_local_structural_ranking(
            terminal,
            "Highest local fan-out (exact + inferred)",
            view,
            limit,
            false,
        );
    }
    print_dependency_ranking(terminal, "Highest exact fan-in", view, limit, true);
    print_dependency_ranking(terminal, "Highest exact fan-out", view, limit, false);
    terminal.line(format_args!("\nCycles:"));
    let visible = view
        .nodes
        .iter()
        .map(|node| &node.node)
        .collect::<BTreeSet<_>>();
    let explanations = explain_dependency_cycles(graph)
        .into_iter()
        .filter(|explanation| {
            explanation
                .members
                .iter()
                .all(|member| visible.contains(member))
        })
        .collect::<Vec<_>>();
    if explanations.is_empty() {
        terminal.line(format_args!("  (none)"));
    } else {
        for explanation in explanations {
            terminal.line(format_args!(
                "  {} witness: {}",
                explanation.component_number,
                explanation
                    .witness_nodes
                    .iter()
                    .map(dependency_node_name)
                    .collect::<Vec<_>>()
                    .join(" -> ")
            ));
            terminal.line(format_args!("    recommended cuts (approximate):"));
            for relation in explanation.recommended_cuts {
                terminal.line(format_args!(
                    "      {} -> {} ({} reference {})",
                    dependency_node_name(&relation.source),
                    dependency_node_name(&relation.target),
                    relation.evidence.len(),
                    if relation.evidence.len() == 1 {
                        "site"
                    } else {
                        "sites"
                    }
                ));
                for evidence in relation.evidence {
                    match &evidence.reference {
                        codegraide_core::DependencyReference::Import(reference) => {
                            terminal.line(format_args!(
                                "        {}:{}:{} [{}; {}; {}{}]",
                                evidence.source_path.display(),
                                reference.span.start.line,
                                reference.span.start.column,
                                reference.context.scope.as_str(),
                                reference.context.usage.as_str(),
                                reference.context.requirement.as_str(),
                                if reference.context.conditional {
                                    "; conditional"
                                } else {
                                    ""
                                }
                            ))
                        }
                        codegraide_core::DependencyReference::Include(reference) => {
                            terminal.line(format_args!(
                                "        {}:{}:{} [{}{}]",
                                evidence.source_path.display(),
                                reference.span.start.line,
                                reference.span.start.column,
                                reference.delimiter.as_str(),
                                if reference.conditional {
                                    "; conditional"
                                } else {
                                    ""
                                }
                            ))
                        }
                    }
                }
            }
        }
    }
    let unresolved = view
        .nodes
        .iter()
        .filter(|node| node.node.kind() == DependencyNodeKind::Unresolved)
        .count();
    let ambiguous = view
        .nodes
        .iter()
        .filter(|node| node.node.kind() == DependencyNodeKind::Ambiguous)
        .count();
    let context_dependent = view
        .nodes
        .iter()
        .filter(|node| node.node.kind() == DependencyNodeKind::ContextDependent)
        .count();
    terminal.line(format_args!(
        "\nInvestigation nodes: ambiguous={ambiguous} context-dependent={context_dependent} unresolved={unresolved}"
    ));
}

fn print_dependency_ranking(
    terminal: &mut output::Terminal<'_>,
    heading: &str,
    view: &DependencyGraphView,
    limit: usize,
    fan_in: bool,
) {
    let mut nodes = view
        .nodes
        .iter()
        .filter(|node| node.node.kind() == DependencyNodeKind::LocalModule)
        .filter(|node| if fan_in { node.fan_in } else { node.fan_out } > 0)
        .collect::<Vec<_>>();
    nodes.sort_by(|left, right| {
        let left_value = if fan_in { left.fan_in } else { left.fan_out };
        let right_value = if fan_in { right.fan_in } else { right.fan_out };
        right_value
            .cmp(&left_value)
            .then_with(|| dependency_node_name(&left.node).cmp(&dependency_node_name(&right.node)))
    });
    terminal.line(format_args!("\n{heading}:"));
    if nodes.is_empty() {
        terminal.line(format_args!("  (none)"));
    } else {
        for node in nodes.into_iter().take(limit) {
            let value = if fan_in { node.fan_in } else { node.fan_out };
            terminal.line(format_args!(
                "  {value:>4}  {}",
                dependency_node_name(&node.node)
            ));
        }
    }
}

fn print_local_structural_ranking(
    terminal: &mut output::Terminal<'_>,
    heading: &str,
    view: &DependencyGraphView,
    limit: usize,
    fan_in: bool,
) {
    let mut counts = BTreeMap::<DependencyNode, usize>::new();
    for relation in &view.relations {
        if !matches!(
            relation.kind,
            DependencyRelationKind::Exact | DependencyRelationKind::Inferred
        ) || relation.source.kind() != DependencyNodeKind::LocalModule
            || relation.target.kind() != DependencyNodeKind::LocalModule
        {
            continue;
        }
        let node = if fan_in {
            &relation.target
        } else {
            &relation.source
        };
        *counts.entry(node.clone()).or_default() += 1;
    }
    let mut counts = counts.into_iter().collect::<Vec<_>>();
    counts.sort_by(|(left_node, left_count), (right_node, right_count)| {
        right_count
            .cmp(left_count)
            .then_with(|| dependency_node_name(left_node).cmp(&dependency_node_name(right_node)))
    });
    terminal.line(format_args!("\n{heading}:"));
    if counts.is_empty() {
        terminal.line(format_args!("  (none)"));
    } else {
        for (node, count) in counts.into_iter().take(limit) {
            terminal.line(format_args!(
                "  {count:>4}  {}",
                dependency_node_name(&node)
            ));
        }
    }
}

fn dependency_node_name(node: &DependencyNode) -> String {
    match node {
        DependencyNode::LocalModule(module) => module.id.qualified_name().to_owned(),
        DependencyNode::StandardLibrary(module) => module.qualified_name().to_owned(),
        DependencyNode::InstalledDistribution {
            distribution_display_name,
            version,
            ..
        } => format!(
            "{}{}",
            distribution_display_name,
            version
                .as_ref()
                .map(|version| format!("=={version}"))
                .unwrap_or_default()
        ),
        DependencyNode::SystemHeader { name, .. } | DependencyNode::ExternalHeader { name, .. } => {
            name.clone()
        }
        DependencyNode::Ambiguous { requested, .. }
        | DependencyNode::Unresolved { requested, .. }
        | DependencyNode::ContextDependent { requested, .. } => requested.clone(),
    }
}

fn run_calls(terminal: &mut output::Terminal<'_>, request: &CallRequest<'_>) -> ExitCode {
    let call_command::PreparedCalls {
        language,
        graph,
        view,
        diagnostics,
    } = match call_command::prepare(request) {
        Ok(prepared) => prepared,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::FAILURE;
        }
    };
    for diagnostic in &diagnostics {
        eprintln!("warning: {diagnostic}");
    }
    if matches!(
        request.format,
        CallOutputFormat::Mermaid | CallOutputFormat::Dot
    ) && view.nodes.len() > 200
    {
        eprintln!(
            "warning: call graph contains {} nodes; use --focus, --local-only, or --cycles-only",
            view.nodes.len()
        );
    }
    match request.format {
        CallOutputFormat::Terminal => {
            print_call_summary(terminal, request.path, &graph, &view);
            ExitCode::SUCCESS
        }
        CallOutputFormat::Json => {
            match serde_json::to_string_pretty(
                &CallJsonReport::from_analysis_for_language(language.as_str(), &graph, &view)
                    .with_analyzer_definitions(match language {
                        CallLanguageArgument::Rust => codegraide_analyzer_rust::CALL_DEFINITIONS,
                        CallLanguageArgument::Cpp => codegraide_analyzer_cpp::CALL_DEFINITIONS,
                        CallLanguageArgument::Python => {
                            codegraide_analyzer_python::CALL_DEFINITIONS
                        }
                    }),
            ) {
                Ok(json) => {
                    terminal.line(format_args!("{json}"));
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("error: could not serialize call report: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        CallOutputFormat::Mermaid => {
            terminal.write(format_args!("{}", render_call_mermaid(&view)));
            ExitCode::SUCCESS
        }
        CallOutputFormat::Dot => {
            terminal.write(format_args!("{}", render_call_dot(&view)));
            ExitCode::SUCCESS
        }
        CallOutputFormat::Html => emit_call_html(
            terminal,
            &view,
            request.path,
            request.include_source,
            request.max_expansion_depth.unwrap_or(3),
            request.output,
            request.open,
        ),
    }
}

fn print_call_summary(
    terminal: &mut output::Terminal<'_>,
    path: &Path,
    graph: &CallGraphAnalysis,
    view: &CallGraphView,
) {
    terminal.line(format_args!("Call project: {}", path.display()));
    terminal.line(format_args!(
        "Resolution coverage: total={} exact={} inferred={} external={} ambiguous={} unresolved={} unavailable={}",
        graph.coverage.total_calls,
        graph.coverage.exact_calls,
        graph.coverage.inferred_calls,
        graph.coverage.external_calls,
        graph.coverage.ambiguous_calls,
        graph.coverage.unresolved_calls,
        graph.coverage.unavailable_calls
    ));
    terminal.line(format_args!(
        "Graph: nodes={} calls={} recursive-groups={} | view: nodes={} calls={}",
        graph.nodes.len(),
        graph.relations.len(),
        graph.cycles.len(),
        view.nodes.len(),
        view.relations.len()
    ));
    print_call_ranking(terminal, "Highest caller fan-in", view, true);
    print_call_ranking(terminal, "Highest callee fan-out", view, false);
    terminal.line(format_args!("\nRecursive groups:"));
    let cycles = view
        .strongly_connected_components
        .iter()
        .filter(|component| component.cyclic)
        .collect::<Vec<_>>();
    if cycles.is_empty() {
        terminal.line(format_args!("  (none)"));
    } else {
        for (index, cycle) in cycles.iter().enumerate() {
            terminal.line(format_args!(
                "  {}: {}",
                index + 1,
                cycle
                    .members
                    .iter()
                    .map(call_node_name)
                    .collect::<Vec<_>>()
                    .join(" -> ")
            ));
        }
    }
}

fn print_call_ranking(
    terminal: &mut output::Terminal<'_>,
    heading: &str,
    view: &CallGraphView,
    fan_in: bool,
) {
    let mut nodes = view
        .nodes
        .iter()
        .filter(|node| matches!(node.node, codegraide_core::CallNode::LocalSymbol(_)))
        .collect::<Vec<_>>();
    nodes.sort_by(|left, right| {
        let left_value = if fan_in { left.fan_in } else { left.fan_out };
        let right_value = if fan_in { right.fan_in } else { right.fan_out };
        right_value
            .cmp(&left_value)
            .then_with(|| call_node_name(&left.node).cmp(&call_node_name(&right.node)))
    });
    terminal.line(format_args!("\n{heading}:"));
    for node in nodes.into_iter().take(10) {
        let value = if fan_in { node.fan_in } else { node.fan_out };
        terminal.line(format_args!("  {value:>4}  {}", call_node_name(&node.node)));
    }
}

fn emit_call_html(
    terminal: &mut output::Terminal<'_>,
    view: &CallGraphView,
    project_root: &Path,
    include_source: bool,
    max_expansion_depth: u8,
    output: Option<&Path>,
    open: bool,
) -> ExitCode {
    let html = render_call_html_with_adapters(
        view,
        include_source.then_some(project_root),
        max_expansion_depth,
        include_str!("explorer_adapters.js"),
    );
    let html = match html {
        Ok(html) => html,
        Err(error) => {
            eprintln!("error: could not render interactive call graph: {error}");
            return ExitCode::FAILURE;
        }
    };
    if output.is_none() && !open {
        terminal.write(format_args!("{html}"));
        return ExitCode::SUCCESS;
    }
    let output = output.unwrap_or_else(|| Path::new("codegraide-call-graph.html"));
    if let Err(error) = fs::write(output, html) {
        eprintln!(
            "error: could not write call graph {}: {error}",
            output.display()
        );
        return ExitCode::FAILURE;
    }
    eprintln!("wrote interactive call graph to {}", output.display());
    if open {
        if let Err(error) = open_in_default_browser(output) {
            eprintln!(
                "error: could not open call graph {}: {error}",
                output.display()
            );
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

#[derive(Debug, Clone, Copy)]
struct CommentsRequest<'a> {
    path: &'a Path,
    match_patterns: &'a [String],
    include_ignored: &'a [String],
    policy: Option<&'a Path>,
    documentation_review_below: Option<u8>,
    include_tests: bool,
    top: Option<usize>,
    gate: bool,
    format: CommentsOutputFormat,
}

fn run_comments(terminal: &mut output::Terminal<'_>, request: &CommentsRequest<'_>) -> ExitCode {
    let mut registry = match build_builtin_analyzer_registry(BuiltinAnalyzerFeatures {
        documentation: true,
    }) {
        Ok(registry) => registry,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::FAILURE;
        }
    };
    let analysis = match analyze_repository(
        &AnalysisOptions {
            target: request.path.to_path_buf(),
            match_patterns: request.match_patterns.to_vec(),
            include_ignored: request.include_ignored.to_vec(),
            documentation_coverage: true,
            documentation_include_tests: request.include_tests,
            review: ReviewOptions {
                policy_path: request.policy.map(Path::to_path_buf),
                documentation_review_below: request.documentation_review_below,
                ..ReviewOptions::default()
            },
        },
        &mut registry,
    ) {
        Ok(analysis) => analysis,
        Err(error) => {
            eprintln!(
                "error: failed to analyze documentation coverage for {}: {error}",
                request.path.display()
            );
            return ExitCode::FAILURE;
        }
    };
    if request.gate && analysis.review.policy.documentation_review_below.is_none() {
        eprintln!(
            "error: comments --gate requires --documentation-review-below or a policy threshold"
        );
        return ExitCode::FAILURE;
    }

    let output_status = match request.format {
        CommentsOutputFormat::Terminal => {
            print_documentation_summary(
                terminal,
                request.path,
                &analysis,
                request.top.unwrap_or(20),
            );
            ExitCode::SUCCESS
        }
        CommentsOutputFormat::Json => {
            match serde_json::to_string_pretty(&DocumentationJsonReport::from_analysis(
                &analysis,
                request.top,
            )) {
                Ok(json) => {
                    terminal.line(format_args!("{json}"));
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    eprintln!("error: could not serialize documentation report: {error}");
                    ExitCode::FAILURE
                }
            }
        }
    };
    if output_status != ExitCode::SUCCESS {
        return output_status;
    }
    if request.gate {
        review_exit_code(documentation_review_status(&analysis))
    } else {
        ExitCode::SUCCESS
    }
}

fn documentation_review_status(analysis: &RepositoryAnalysis) -> ReviewStatus {
    if analysis.review.findings.iter().any(|finding| {
        finding.rule_id.contains("documentation-coverage-")
            && finding.required_action == codegraide_core::RequiredAction::HumanReview
    }) {
        ReviewStatus::HumanReviewRequired
    } else {
        ReviewStatus::Pass
    }
}

fn print_documentation_summary(
    terminal: &mut output::Terminal<'_>,
    path: &Path,
    analysis: &RepositoryAnalysis,
    top: usize,
) {
    let coverage = &analysis.documentation_coverage;
    terminal.line(format_args!("Documentation target: {}", path.display()));
    terminal.line(format_args!(
        "Status: {}.",
        human_documentation_status(coverage.status)
    ));
    terminal.line(format_args!(
        "Files: applicable: {}, skipped tests: {}, unsupported: {}.",
        coverage.applicable_files, coverage.skipped_test_files, coverage.unsupported_selected_files
    ));
    terminal.line(format_args!(
        "Coverage: documented: {}/{}, missing: {}, unavailable: {}, coverage: {}.",
        coverage.counts.documented,
        coverage.counts.measured(),
        coverage.counts.missing,
        coverage.counts.unavailable,
        format_documentation_percentage(coverage.counts.coverage_basis_points())
    ));
    terminal.line(format_args!("\nBy symbol kind:"));
    if coverage.by_kind.is_empty() {
        terminal.line(format_args!("  (none)"));
    } else {
        for (kind, counts) in &coverage.by_kind {
            terminal.line(format_args!(
                "  {}: documented: {}/{}, missing: {}, unavailable: {}, coverage: {}",
                kind.as_str(),
                counts.documented,
                counts.measured(),
                counts.missing,
                counts.unavailable,
                format_documentation_percentage(counts.coverage_basis_points())
            ));
        }
    }
    terminal.line(format_args!("\nFiles:"));
    if coverage.files.is_empty() {
        terminal.line(format_args!("  (none)"));
    } else {
        for file in &coverage.files {
            terminal.line(format_args!(
                "  {}: documented: {}/{}, missing: {}, unavailable: {}, coverage: {}",
                file.path.display(),
                file.counts.documented,
                file.counts.measured(),
                file.counts.missing,
                file.counts.unavailable,
                format_documentation_percentage(file.counts.coverage_basis_points())
            ));
        }
    }
    terminal.line(format_args!("\nMissing documentation:"));
    if coverage.missing_symbols.is_empty() {
        terminal.line(format_args!("  (none)"));
    } else {
        for symbol in coverage.missing_symbols.iter().take(top) {
            terminal.line(format_args!(
                "  {}:{} {} {}",
                symbol.path.display(),
                symbol.span.start.line,
                symbol.kind.as_str(),
                symbol.qualified_name
            ));
        }
        if coverage.missing_symbols.len() > top {
            terminal.line(format_args!(
                "  ... {} more (use --top to change the limit)",
                coverage.missing_symbols.len() - top
            ));
        }
    }
    if !coverage.unavailable_symbols.is_empty() {
        terminal.line(format_args!("\nUnavailable documentation evidence:"));
        for symbol in coverage.unavailable_symbols.iter().take(top) {
            terminal.line(format_args!(
                "  {}:{} {} {}: {}",
                symbol.path.display(),
                symbol.span.start.line,
                symbol.kind.as_str(),
                symbol.qualified_name,
                symbol.reason.as_deref().unwrap_or("unavailable")
            ));
        }
    }
    for finding in analysis
        .review
        .findings
        .iter()
        .filter(|finding| finding.rule_id.contains("documentation-coverage-"))
    {
        terminal.line(format_args!("\nReview: {}", finding.message));
    }
}

fn format_documentation_percentage(basis_points: Option<u16>) -> String {
    basis_points.map_or_else(
        || "not available".to_owned(),
        |value| format!("{}.{:02}%", value / 100, value % 100),
    )
}

#[derive(Debug, Clone, Copy)]
struct AnalyzeRequest<'a> {
    path: &'a Path,
    match_patterns: &'a [String],
    include_ignored: &'a [String],
    diagnostics: &'a [String],
    details: &'a [String],
    policy: Option<&'a Path>,
    complexity_review_at: Option<u64>,
    complexity_block_at: Option<u64>,
    no_complexity_block: bool,
    no_documentation_coverage: bool,
    include_tests: bool,
    documentation_review_below: Option<u8>,
    gate: bool,
    profile: ReportProfile,
    top: Option<usize>,
    format: AnalyzeOutputFormat,
}

fn run_analyze(terminal: &mut output::Terminal<'_>, request: &AnalyzeRequest<'_>) -> ExitCode {
    let AnalyzeRequest {
        path,
        match_patterns,
        include_ignored,
        diagnostics,
        details,
        policy,
        complexity_review_at,
        complexity_block_at,
        no_complexity_block,
        no_documentation_coverage,
        include_tests,
        documentation_review_below,
        gate,
        profile,
        top,
        format,
    } = *request;
    let diagnostic_request = match parse_diagnostic_request(diagnostics) {
        Ok(request) => request,
        Err(message) => {
            eprintln!("error: {message}");
            return ExitCode::FAILURE;
        }
    };
    let detail_request = match parse_detail_request(details) {
        Ok(request) => request,
        Err(message) => {
            eprintln!("error: {message}");
            return ExitCode::FAILURE;
        }
    };
    if format != AnalyzeOutputFormat::Terminal && diagnostic_request.is_some() {
        if detail_request.is_some() {
            eprintln!("error: --diagnostics and --details are only available with terminal output");
        } else {
            eprintln!("error: --diagnostics is only available with terminal output");
        }
        return ExitCode::FAILURE;
    }
    if format != AnalyzeOutputFormat::Terminal && detail_request.is_some() {
        eprintln!("error: --details is only available with terminal output");
        return ExitCode::FAILURE;
    }
    if format != AnalyzeOutputFormat::Json && profile != ReportProfile::Full {
        eprintln!("error: --profile review requires --format json");
        return ExitCode::FAILURE;
    }

    let documentation = !no_documentation_coverage;
    let mut registry =
        match build_builtin_analyzer_registry(BuiltinAnalyzerFeatures { documentation }) {
            Ok(registry) => registry,
            Err(error) => {
                eprintln!("error: {error}");
                return ExitCode::FAILURE;
            }
        };

    let analysis = match analyze_repository(
        &AnalysisOptions {
            target: path.to_path_buf(),
            match_patterns: match_patterns.to_vec(),
            include_ignored: include_ignored.to_vec(),
            documentation_coverage: documentation,
            documentation_include_tests: include_tests,
            review: ReviewOptions {
                policy_path: policy.map(Path::to_path_buf),
                complexity_review_at,
                complexity_block_at,
                no_complexity_block,
                documentation_review_below,
            },
        },
        &mut registry,
    ) {
        Ok(analysis) => analysis,
        Err(error) => {
            eprintln!("error: failed to analyze {}: {error}", path.display());
            return ExitCode::FAILURE;
        }
    };

    let output_status = match format {
        AnalyzeOutputFormat::Json => print_analysis_json(terminal, &analysis, profile, top),
        AnalyzeOutputFormat::Gate => print_gate_json(terminal, &analysis, top),
        AnalyzeOutputFormat::Terminal => {
            print_analysis_summary(terminal, path, &analysis, top);
            if let Some(request) = detail_request {
                if let Err(message) = print_details(terminal, &analysis, request) {
                    eprintln!("error: {message}");
                    return ExitCode::FAILURE;
                }
            }
            if let Some(request) = diagnostic_request {
                if let Err(message) = print_diagnostics(terminal, &analysis, request) {
                    eprintln!("error: {message}");
                    return ExitCode::FAILURE;
                }
            }
            ExitCode::SUCCESS
        }
    };
    if output_status != ExitCode::SUCCESS {
        return output_status;
    }
    if gate {
        review_exit_code(analysis.review.status)
    } else {
        ExitCode::SUCCESS
    }
}

#[derive(Debug, Clone)]
enum DiagnosticRequest {
    All,
    Files(Vec<PathBuf>),
}

fn parse_diagnostic_request(values: &[String]) -> Result<Option<DiagnosticRequest>, String> {
    if values.is_empty() {
        return Ok(None);
    }
    let all_count = values
        .iter()
        .filter(|value| value.as_str() == "__ALL_DIAGNOSTICS__")
        .count();
    if all_count > 0 {
        if values.len() != all_count {
            return Err("--diagnostics cannot mix a bare request with file paths".to_owned());
        }
        return Ok(Some(DiagnosticRequest::All));
    }
    Ok(Some(DiagnosticRequest::Files(
        values.iter().map(PathBuf::from).collect(),
    )))
}

fn parse_detail_request(values: &[String]) -> Result<Option<DiagnosticRequest>, String> {
    if values.is_empty() {
        return Ok(None);
    }
    let all_count = values
        .iter()
        .filter(|value| value.as_str() == "__ALL_DETAILS__")
        .count();
    if all_count > 0 {
        if values.len() != all_count {
            return Err("--details cannot mix a bare request with file paths".to_owned());
        }
        return Ok(Some(DiagnosticRequest::All));
    }
    Ok(Some(DiagnosticRequest::Files(
        values.iter().map(PathBuf::from).collect(),
    )))
}

fn print_analysis_json(
    terminal: &mut output::Terminal<'_>,
    analysis: &RepositoryAnalysis,
    profile: ReportProfile,
    top: Option<usize>,
) -> ExitCode {
    let json = match profile {
        ReportProfile::Full => {
            serde_json::to_string_pretty(&AnalysisJsonReport::from_analysis_with_top(analysis, top))
        }
        ReportProfile::Review => serde_json::to_string_pretty(&ReviewJsonReport::from_analysis(
            analysis,
            Some(top.unwrap_or(20)),
        )),
    };
    match json {
        Ok(json) => {
            terminal.line(format_args!("{json}"));
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: could not serialize analysis report: {error}");
            ExitCode::FAILURE
        }
    }
}

fn print_gate_json(
    terminal: &mut output::Terminal<'_>,
    analysis: &RepositoryAnalysis,
    top: Option<usize>,
) -> ExitCode {
    match serde_json::to_string_pretty(&GateJsonReport::from_analysis(analysis, top)) {
        Ok(json) => {
            terminal.line(format_args!("{json}"));
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: could not serialize gate report: {error}");
            ExitCode::FAILURE
        }
    }
}

fn print_analysis_summary(
    terminal: &mut output::Terminal<'_>,
    path: &Path,
    analysis: &RepositoryAnalysis,
    top: Option<usize>,
) {
    terminal.line(format_args!("Analysis target: {}", path.display()));
    terminal.line(format_args!(
        "Inventoried files: {}",
        analysis.inventoried_files
    ));
    terminal.line(format_args!(
        "Selected files: {}",
        analysis.selection.selected_files.len()
    ));
    terminal.line(format_args!(
        "Review status: {}",
        human_review_status(analysis.review.status)
    ));
    terminal.line(format_args!(
        "Review coverage: Measured callables: {}/{}, unavailable callables: {}, unsupported files: {}.",
        analysis.review.coverage.measured_callables,
        analysis.review.coverage.eligible_callables,
        analysis.review.coverage.unavailable_callables,
        analysis.review.coverage.unsupported_selected_files
    ));
    let documentation = &analysis.documentation_coverage;
    terminal.line(format_args!(
        "Documentation coverage: {}. Applicable files: {}, skipped test files: {}, documented: {}/{}, missing: {}, unavailable: {}, coverage: {}.",
        human_documentation_status(documentation.status),
        documentation.applicable_files,
        documentation.skipped_test_files,
        documentation.counts.documented,
        documentation.counts.measured(),
        documentation.counts.missing,
        documentation.counts.unavailable,
        format_documentation_percentage(documentation.counts.coverage_basis_points())
    ));
    terminal.line(format_args!("\nLanguages:"));
    if analysis.inventory_languages.is_empty() {
        terminal.line(format_args!("  (none)"));
    } else {
        for (language, count) in &analysis.inventory_languages {
            let marker = if analysis.inventory_only_languages.contains_key(language) {
                " (inventory only)"
            } else {
                ""
            };
            terminal.line(format_args!("  {}: {count}{marker}", language.as_str()));
        }
    }
    terminal.line(format_args!("\nAnalyzers:"));
    if analysis.analyzers.is_empty() {
        terminal.line(format_args!("  (none)"));
    }
    for run in &analysis.analyzers {
        terminal.line(format_args!(
            "  {} [{}]: analyzed: {}, successful: {}, partial: {}, failed: {}",
            run.descriptor.language.as_str(),
            run.descriptor.id,
            run.counts.analyzed,
            run.counts.successful,
            run.counts.partial,
            run.counts.failed
        ));
        print_diagnostic_summary(terminal, run);
        let symbol_counts = run
            .files
            .iter()
            .flat_map(|file| file.facts.symbols.iter())
            .fold(BTreeMap::<&str, usize>::new(), |mut counts, symbol| {
                *counts.entry(symbol.kind.as_str()).or_default() += 1;
                counts
            });
        let dependency_counts = run
            .files
            .iter()
            .flat_map(|file| file.facts.dependencies.iter())
            .fold(BTreeMap::<&str, usize>::new(), |mut counts, dependency| {
                *counts.entry(dependency.kind().as_str()).or_default() += 1;
                counts
            });
        let facts = symbol_counts
            .into_iter()
            .chain(dependency_counts)
            .map(|(kind, count)| format!("{}: {count}", fact_count_label(kind)))
            .collect::<Vec<_>>();
        terminal.line(format_args!(
            "    facts: {}",
            if facts.is_empty() {
                "(none)".to_owned()
            } else {
                facts.join(", ")
            }
        ));
        let explicit_export_counts =
            run.files
                .iter()
                .fold(([0usize; 4], 0usize), |(mut statuses, mut names), file| {
                    if let Some(exports) = &file.facts.explicit_exports {
                        match exports.status {
                            codegraide_core::ExplicitExportStatus::NotDeclared => statuses[0] += 1,
                            codegraide_core::ExplicitExportStatus::Complete => statuses[1] += 1,
                            codegraide_core::ExplicitExportStatus::Partial => statuses[2] += 1,
                            codegraide_core::ExplicitExportStatus::Unavailable => statuses[3] += 1,
                        }
                        names += exports.names.len();
                    }
                    (statuses, names)
                });
        if explicit_export_counts.0.iter().sum::<usize>() > 0 {
            terminal.line(format_args!(
                "    explicit exports: complete: {}, partial: {}, unavailable: {}, not declared: {}, names: {}",
                explicit_export_counts.0[1],
                explicit_export_counts.0[2],
                explicit_export_counts.0[3],
                explicit_export_counts.0[0],
                explicit_export_counts.1
            ));
        }
        print_top_measurements(
            terminal,
            run,
            MeasurementConcept::DeclarationPhysicalLines,
            "longest declarations",
        );
        print_top_measurements(
            terminal,
            run,
            MeasurementConcept::MaxControlFlowNesting,
            "deepest nesting",
        );
        print_top_measurements(
            terminal,
            run,
            MeasurementConcept::CyclomaticComplexity,
            "highest cyclomatic complexity",
        );
    }
    if !analysis.review.findings.is_empty() {
        terminal.line(format_args!("\nReview findings:"));
        for finding in analysis.review.findings.iter().take(top.unwrap_or(5)) {
            let location = finding
                .path
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "repository".to_owned());
            terminal.line(format_args!(
                "  {}",
                human_review_finding(finding, &location)
            ));
        }
    }
    for diagnostic in &analysis.diagnostics {
        terminal.line(format_args!(
            "\n{}[{}]: {}",
            diagnostic.severity.as_str(),
            diagnostic.code,
            diagnostic.message
        ));
    }
}

fn print_diagnostic_summary(
    terminal: &mut output::Terminal<'_>,
    run: &codegraide_core::AnalyzerRun,
) {
    let mut total = 0usize;
    let mut file_counts = BTreeMap::<PathBuf, usize>::new();
    let mut groups = BTreeMap::<(String, String, String), (usize, BTreeSet<PathBuf>)>::new();
    for file in &run.files {
        if file.diagnostics.is_empty() {
            continue;
        }
        total += file.diagnostics.len();
        file_counts.insert(file.path.clone(), file.diagnostics.len());
        for diagnostic in &file.diagnostics {
            let group = groups
                .entry((
                    diagnostic.severity.as_str().to_owned(),
                    diagnostic.code.clone(),
                    diagnostic.message.clone(),
                ))
                .or_default();
            group.0 += 1;
            group.1.insert(file.path.clone());
        }
    }
    if total == 0 {
        return;
    }

    terminal.line(format_args!(
        "    diagnostics: {total} total across {} {}",
        file_counts.len(),
        file_word(file_counts.len())
    ));
    let mut ranked_groups = groups.into_iter().collect::<Vec<_>>();
    ranked_groups
        .sort_by(|left, right| right.1.0.cmp(&left.1.0).then_with(|| left.0.cmp(&right.0)));
    for ((severity, code, message), (count, paths)) in ranked_groups.iter().take(5) {
        terminal.line(format_args!(
            "      {severity}[{code}]: {count} in {} {} — {message}",
            paths.len(),
            file_word(paths.len())
        ));
    }
    if ranked_groups.len() > 5 {
        terminal.line(format_args!(
            "      ... {} more diagnostic groups",
            ranked_groups.len() - 5
        ));
    }

    let mut ranked_files = file_counts.into_iter().collect::<Vec<_>>();
    ranked_files.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    terminal.line(format_args!("      files with the most diagnostics:"));
    for (path, count) in ranked_files.iter().take(5) {
        terminal.line(format_args!("        {}: {count}", path.display()));
    }
    if ranked_files.len() > 5 {
        terminal.line(format_args!(
            "        ... {} more files",
            ranked_files.len() - 5
        ));
    }
    terminal.line(format_args!(
        "      Full details: use --diagnostics [FILE]."
    ));
}

fn file_word(count: usize) -> &'static str {
    if count == 1 { "file" } else { "files" }
}

fn human_review_status(status: ReviewStatus) -> &'static str {
    match status {
        ReviewStatus::Pass => "Passed.",
        ReviewStatus::HumanReviewRequired => "Human review required.",
        ReviewStatus::Blocked => "Blocked.",
    }
}

fn human_documentation_status(
    status: codegraide_core::DocumentationCoverageStatus,
) -> &'static str {
    match status {
        codegraide_core::DocumentationCoverageStatus::Disabled => "Disabled",
        codegraide_core::DocumentationCoverageStatus::NotApplicable => "Not applicable",
        codegraide_core::DocumentationCoverageStatus::Complete => "Complete",
        codegraide_core::DocumentationCoverageStatus::Partial => "Partial",
    }
}

fn human_review_finding(finding: &codegraide_core::ReviewFinding, location: &str) -> String {
    let action = match finding.required_action {
        codegraide_core::RequiredAction::None => "No action required",
        codegraide_core::RequiredAction::HumanReview => "Human review required",
        codegraide_core::RequiredAction::Block => "Blocked",
    };
    let risk = match finding.risk {
        codegraide_core::RiskLevel::Low => "low risk",
        codegraide_core::RiskLevel::Moderate => "moderate risk",
        codegraide_core::RiskLevel::High => "high risk",
        codegraide_core::RiskLevel::Critical => "critical risk",
        codegraide_core::RiskLevel::Unknown => "unknown risk",
    };
    format!("{action} for {location} ({risk}): {}", finding.message)
}

fn fact_count_label(kind: &str) -> &str {
    match kind {
        "class" => "classes",
        "function" => "functions",
        "import" => "imports",
        "include" => "includes",
        "lambda" => "lambdas",
        "method" => "methods",
        "module" => "modules",
        "namespace" => "namespaces",
        "struct" => "structs",
        _ => kind,
    }
}

fn print_top_measurements(
    terminal: &mut output::Terminal<'_>,
    run: &codegraide_core::AnalyzerRun,
    concept: MeasurementConcept,
    label: &str,
) {
    let Some(metric) = run
        .descriptor
        .measurements
        .iter()
        .find(|metric| metric.concept == concept)
    else {
        return;
    };
    let mut values = run
        .files
        .iter()
        .flat_map(|file| {
            file.facts.symbols.iter().filter_map(|symbol| {
                if !matches!(
                    symbol.kind,
                    codegraide_core::SymbolKind::Function
                        | codegraide_core::SymbolKind::Method
                        | codegraide_core::SymbolKind::Lambda
                ) {
                    return None;
                }
                let value = symbol
                    .measurements
                    .iter()
                    .find(|measurement| measurement.id == metric.id)
                    .and_then(|measurement| measurement.value)?;
                Some((value, file.path.clone(), symbol.qualified_name.clone()))
            })
        })
        .collect::<Vec<_>>();
    values.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| left.1.cmp(&right.1))
            .then_with(|| left.2.cmp(&right.2))
    });
    if values.is_empty() {
        return;
    }
    terminal.line(format_args!("    {label}:"));
    for (value, path, qualified_name) in values.into_iter().take(3) {
        terminal.line(format_args!(
            "      {value:>4}  {}::{qualified_name}",
            path.display()
        ));
    }
}

fn print_diagnostics(
    terminal: &mut output::Terminal<'_>,
    analysis: &RepositoryAnalysis,
    request: DiagnosticRequest,
) -> Result<(), String> {
    let requested_paths = match request {
        DiagnosticRequest::All => None,
        DiagnosticRequest::Files(paths) => Some(
            paths
                .into_iter()
                .map(|path| normalize_diagnostic_path(analysis, &path))
                .collect::<Result<Vec<_>, _>>()?,
        ),
    };
    terminal.line(format_args!("\nDiagnostics:"));
    let mut printed_any = false;
    for run in &analysis.analyzers {
        for file in &run.files {
            if requested_paths
                .as_ref()
                .is_some_and(|paths| !paths.iter().any(|path| path == &file.path))
            {
                continue;
            }
            printed_any = true;
            terminal.line(format_args!("  {}:", file.path.display()));
            if file.diagnostics.is_empty() {
                terminal.line(format_args!("    (none)"));
                continue;
            }
            for diagnostic in &file.diagnostics {
                print_one_diagnostic(terminal, diagnostic);
            }
        }
    }
    if let Some(paths) = requested_paths {
        for path in paths {
            if !analysis
                .analyzers
                .iter()
                .flat_map(|run| run.files.iter())
                .any(|file| file.path == path)
            {
                return Err(format!(
                    "diagnostic path {} was not selected or is not supported",
                    path.display()
                ));
            }
        }
    }
    if !printed_any {
        terminal.line(format_args!("  (none)"));
    }
    Ok(())
}

fn print_details(
    terminal: &mut output::Terminal<'_>,
    analysis: &RepositoryAnalysis,
    request: DiagnosticRequest,
) -> Result<(), String> {
    let requested_paths = match request {
        DiagnosticRequest::All => None,
        DiagnosticRequest::Files(paths) => Some(
            paths
                .into_iter()
                .map(|path| normalize_diagnostic_path(analysis, &path))
                .collect::<Result<Vec<_>, _>>()?,
        ),
    };
    terminal.line(format_args!("\nDetails:"));
    let mut printed_any = false;
    for run in &analysis.analyzers {
        for file in &run.files {
            if requested_paths
                .as_ref()
                .is_some_and(|paths| !paths.iter().any(|path| path == &file.path))
            {
                continue;
            }
            printed_any = true;
            terminal.line(format_args!("  {}:", file.path.display()));
            for symbol in &file.facts.symbols {
                terminal.line(format_args!(
                    "    {} {} [{}]",
                    symbol.kind.as_str(),
                    symbol.qualified_name,
                    symbol.completeness.as_str()
                ));
                for measurement in &symbol.measurements {
                    terminal.line(format_args!(
                        "      metric {}: {}",
                        measurement.id,
                        measurement
                            .value
                            .map(|value| value.to_string())
                            .unwrap_or_else(|| "unavailable".to_owned())
                    ));
                }
                if let Some(documentation) = &symbol.documentation {
                    terminal.line(format_args!(
                        "      documentation: {}{}",
                        documentation.status.as_str(),
                        documentation
                            .span
                            .map(|span| format!(" at {}:{}", span.start.line, span.start.column))
                            .unwrap_or_default()
                    ));
                }
                for event in &symbol.decision_events {
                    terminal.line(format_args!(
                        "      decision {}: {}:{}-{}:{}",
                        event.kind.as_str(),
                        event.span.start.line,
                        event.span.start.column,
                        event.span.end.line,
                        event.span.end.column
                    ));
                }
            }
            for dependency in &file.facts.dependencies {
                match dependency {
                    codegraide_core::DependencyReference::Import(dependency) => {
                        terminal.line(format_args!(
                            "    import {}{}",
                            dependency.module.as_deref().unwrap_or("."),
                            dependency
                                .imported_name
                                .as_ref()
                                .map(|name| format!("::{name}"))
                                .unwrap_or_default()
                        ))
                    }
                    codegraide_core::DependencyReference::Include(dependency) => {
                        terminal.line(format_args!(
                            "    include {} [{}{}]",
                            dependency.target,
                            dependency.delimiter.as_str(),
                            if dependency.conditional {
                                "; conditional"
                            } else {
                                ""
                            }
                        ))
                    }
                }
            }
            if let Some(exports) = &file.facts.explicit_exports {
                terminal.line(format_args!(
                    "    explicit exports [{}]",
                    exports.status.as_str()
                ));
                if let Some(span) = exports.declaration_span {
                    terminal.line(format_args!(
                        "      declaration: {}:{}-{}:{}",
                        span.start.line, span.start.column, span.end.line, span.end.column
                    ));
                }
                for name in &exports.names {
                    terminal.line(format_args!(
                        "      {:?}: {}:{}-{}:{}",
                        name.name,
                        name.span.start.line,
                        name.span.start.column,
                        name.span.end.line,
                        name.span.end.column
                    ));
                }
                if let Some(reason) = &exports.reason {
                    terminal.line(format_args!("      reason: {reason}"));
                }
            }
        }
    }
    if let Some(paths) = &requested_paths {
        for path in paths {
            if !analysis
                .analyzers
                .iter()
                .flat_map(|run| run.files.iter())
                .any(|file| file.path == *path)
            {
                return Err(format!(
                    "details path {} was not selected or is not supported",
                    path.display()
                ));
            }
        }
    }
    if !printed_any {
        terminal.line(format_args!("  (none)"));
    }
    Ok(())
}

fn review_exit_code(status: ReviewStatus) -> ExitCode {
    ExitCode::from(review_status_code(status))
}

fn normalize_diagnostic_path(
    analysis: &RepositoryAnalysis,
    path: &Path,
) -> Result<PathBuf, String> {
    let candidate = if path.is_absolute() {
        path.to_path_buf()
    } else {
        analysis.selection.root.join(path)
    };
    candidate
        .strip_prefix(&analysis.selection.root)
        .map(Path::to_path_buf)
        .map_err(|_| {
            format!(
                "diagnostic path {} is outside the analysis root",
                path.display()
            )
        })
}

fn print_one_diagnostic(
    terminal: &mut output::Terminal<'_>,
    diagnostic: &codegraide_core::AnalysisDiagnostic,
) {
    let location = diagnostic.span.map(|span| {
        format!(
            "{}:{}-{}:{}",
            span.start.line, span.start.column, span.end.line, span.end.column
        )
    });
    match location {
        Some(location) => terminal.line(format_args!(
            "    {}[{}] {location}: {}",
            diagnostic.severity.as_str(),
            diagnostic.code,
            diagnostic.message
        )),
        None => terminal.line(format_args!(
            "    {}[{}]: {}",
            diagnostic.severity.as_str(),
            diagnostic.code,
            diagnostic.message
        )),
    }
}

fn print_summary(
    terminal: &mut output::Terminal<'_>,
    path: &Path,
    inventory: &RepositoryInventory,
) {
    terminal.line(format_args!("Repository: {}", path.display()));
    terminal.line(format_args!(
        "Inventoried files: {}",
        inventory.inventoried_files
    ));
    terminal.line(format_args!("Source files: {}", inventory.source_files()));
    terminal.line(format_args!(
        "Included ignored files: {}",
        inventory.num_included_ignored_files
    ));

    terminal.line(format_args!("\nCategories:"));
    for category in FileCategory::ALL {
        terminal.line(format_args!(
            "  {}: {}",
            category.as_str(),
            inventory.category_count(category)
        ));
    }

    terminal.line(format_args!("\nLanguages:"));
    if inventory.files_by_language.is_empty() {
        terminal.line(format_args!("  (none)"));
    } else {
        for (language, count) in &inventory.files_by_language {
            terminal.line(format_args!("  {}: {count}", language.as_str()));
        }
    }

    terminal.line(format_args!("\nPhysical line counts:"));
    terminal.line(format_args!(
        "  Files without a registered counter: {}",
        inventory.line_counts.uncounted_files.len()
    ));
    terminal.line(format_args!(
        "  Files analyzed: {}",
        inventory.line_counts.total.files
    ));
    terminal.line(format_args!(
        "  Total lines: {}",
        inventory.line_counts.total.total
    ));
    terminal.line(format_args!(
        "  Source lines: {}",
        inventory.line_counts.total.source
    ));
    terminal.line(format_args!(
        "  Comment lines: {}",
        inventory.line_counts.total.comment
    ));
    terminal.line(format_args!(
        "  Blank lines: {}",
        inventory.line_counts.total.blank
    ));
    if !inventory.line_counts.by_language.is_empty() {
        terminal.line(format_args!("  By language:"));
        for (language, counts) in &inventory.line_counts.by_language {
            terminal.line(format_args!(
                "    {}: files: {}, source: {}, comment: {}, blank: {}",
                language.as_str(),
                counts.files,
                counts.source,
                counts.comment,
                counts.blank
            ));
        }
    }

    terminal.line(format_args!("\nUncategorized extensions:"));
    if inventory.uncategorized_files_by_extension.is_empty() {
        terminal.line(format_args!("  (none)"));
    } else {
        for (extension, count) in &inventory.uncategorized_files_by_extension {
            terminal.line(format_args!("  {}: {count}", extension.as_str()));
        }
    }

    terminal.line(format_args!("\nIgnored entries:"));
    if inventory.ignored.exact {
        terminal.line(format_args!("  Files: {}", inventory.ignored.file_count()));
        terminal.line(format_args!(
            "  Directories: {}",
            inventory.ignored.directory_count()
        ));
    } else {
        terminal.line(format_args!(
            "  Files observed: {}",
            inventory.ignored.file_count()
        ));
        terminal.line(format_args!(
            "  Directories pruned: {}",
            inventory.ignored.directory_count()
        ));
    }
    terminal.line(format_args!(
        "  Built-in safety directories: {}",
        inventory.ignored.builtin_directory_count()
    ));
    if inventory.ignored.exact {
        terminal.line(format_args!(
            "  Audit: exact except for built-in safety directories"
        ));
    } else {
        terminal.line(format_args!(
            "  Note: contents of ignored directories were not enumerated; use --audit-ignored for exact Git-ignored counts and paths"
        ));
    }
}

fn print_requested_files(
    terminal: &mut output::Terminal<'_>,
    inventory: &RepositoryInventory,
    selections: &[FileListSelection],
) {
    if selections.is_empty() {
        return;
    }

    let list_all = selections.contains(&FileListSelection::All);
    let categories = if list_all {
        FileCategory::ALL.into_iter().collect::<BTreeSet<_>>()
    } else {
        selections
            .iter()
            .filter_map(|selection| selection.category())
            .collect::<BTreeSet<_>>()
    };

    terminal.line(format_args!("\nSelected files:"));
    for category in categories {
        terminal.line(format_args!("  {}:", category.as_str()));
        print_paths(terminal, inventory.category_files(category), 4);
    }
}

fn print_ignored_paths(terminal: &mut output::Terminal<'_>, inventory: &RepositoryInventory) {
    terminal.line(format_args!("\nIgnored audit paths:"));
    terminal.line(format_args!("  files:"));
    print_paths(terminal, &inventory.ignored.files, 4);
    terminal.line(format_args!("  directories:"));
    print_paths(terminal, &inventory.ignored.directories, 4);
    terminal.line(format_args!("  built-in safety directories:"));
    print_paths(terminal, &inventory.ignored.builtin_directories, 4);
}

fn print_paths(terminal: &mut output::Terminal<'_>, paths: &[PathBuf], indentation: usize) {
    if paths.is_empty() {
        terminal.line(format_args!("{:indentation$}(none)", ""));
        return;
    }

    for path in paths {
        let normalized = path.to_string_lossy().replace('\\', "/");
        terminal.line(format_args!("{:indentation$}{normalized}", ""));
    }
}

fn main() -> ExitCode {
    let stdout = io::stdout();
    let mut terminal = output::Output::new(stdout.lock());
    let status = execute(&mut terminal);
    terminal.finish(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_repeatable_inventory_options() {
        let args = Args::try_parse_from([
            "codegraide",
            "inventory",
            "example",
            "--include-ignored",
            "generated/**",
            "--include-ignored",
            "vendor/**",
            "--config",
            "full.json",
            "--audit-ignored",
            "--no-warnings",
            "--list-files",
            "source",
            "--list-files",
            "uncategorized",
        ])
        .expect("arguments should parse");

        let Command::Inventory {
            path,
            include_ignored,
            config,
            audit_ignored,
            no_warnings,
            list_files,
            format,
        } = args.command
        else {
            panic!("expected inventory command");
        };

        assert_eq!(path, PathBuf::from("example"));
        assert_eq!(include_ignored, ["generated/**", "vendor/**"]);
        assert_eq!(config, Some(PathBuf::from("full.json")));
        assert!(audit_ignored);
        assert!(no_warnings);
        assert_eq!(
            list_files,
            [FileListSelection::Source, FileListSelection::Uncategorized]
        );
        assert_eq!(format, InventoryOutputFormat::Terminal);
    }

    #[test]
    fn dependency_language_slugs_are_deterministic_and_filesystem_safe() {
        assert_eq!(language_slug("C++"), "c--");
        assert_eq!(language_slug("Objective C"), "objective-c");
        assert_eq!(language_slug(""), "language");
    }
}
