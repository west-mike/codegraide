#!/usr/bin/env python3
"""Guard core's source-level dependency direction (not Rust semantic resolution).

Reads explicit crate paths and root-facade imports in production source. This is
an architectural smoke check, not a complete Rust parser or precision metric.
"""
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]


def dependency_edges(source_directory=None):
    files = {
        path.stem: path.read_text().split("#[cfg(test)]")[0]
        for path in (source_directory or ROOT / "crates/core/src").glob("*.rs")
        if path.stem != "lib"
    }
    owners = {}
    for module, source in files.items():
        for name in re.findall(
            r"^pub(?:\([^)]*\))? (?:struct|enum|trait|fn|type|const) (\w+)",
            source, re.M,
        ):
            owners.setdefault(name, set()).add(module)
    edges = {module: set() for module in files}
    for module, source in files.items():
        for name in re.findall(r"crate::(\w+)", source):
            edges[module] |= {name} if name in files else owners.get(name, set())
        for group in re.findall(r"use crate::\{(.*?)\};", source, re.S):
            for name in re.findall(r"\b\w+\b", group):
                edges[module] |= {name} if name in files else owners.get(name, set())
        edges[module].discard(module)
    return edges


def reachable(edges, start):
    seen, pending = set(), list(edges[start])
    while pending:
        node = pending.pop()
        if node not in seen:
            seen.add(node)
            pending.extend(edges[node] - seen)
    return seen


def main():
    edges = dependency_edges()
    cycles = sorted(module for module in edges if module in reachable(edges, module))
    if cycles:
        raise SystemExit("Core dependency cycle: " + ", ".join(cycles))
    allowed = {
        "source_model": set(), "paths": set(),
        "source_json": {"source_model"},
        "inventory_model": {"source_model"},
        "classification": {"source_model"},
        "line_counter": {"classification", "error", "inventory_model", "source_model"},
        "lines": {"error", "inventory_model", "line_counter", "source_model"},
        "analyzer": {"source_model", "call_flow"},
        "analysis_model": {"analyzer"}, "dependency_view": {"graph"},
        "documentation_model": {"analyzer", "source_model"},
        "review_model": {"analyzer", "source_model"},
        "repository_model": {"analysis_model", "analyzer", "documentation_model", "review_model", "source_model"},
        "dependency_resolver": {"repository_model", "dependencies", "source_model"},
    }
    for module, dependencies in allowed.items():
        unexpected = edges[module] - dependencies
        if unexpected:
            raise SystemExit(f"{module} crosses its boundary: {sorted(unexpected)}")
    for module in ["documentation_model", "review_model", "repository_model", "dependency_resolver"]:
        forbidden = reachable(edges, module) & {"analysis", "inventory", "report", "documentation", "review"}
        if forbidden:
            raise SystemExit(f"{module} depends on orchestration or reporting: {sorted(forbidden)}")
    if "report" in reachable(edges, "call_output"):
        raise SystemExit("Call JSON output depends on full analysis-report assembly")
    hierarchy = (ROOT / "crates/core/src/dependency_html.rs").read_text().split("fn html_hierarchy(", 1)[1].split("fn html_node(", 1)[0]
    if re.search(r'language\(|"(?:python|rust|__init__\.py)"', hierarchy):
        raise SystemExit("Dependency hierarchy rendering interprets language identities")
    for filename, start, end in [("dependency_output.rs", "fn json_node(", "#[cfg(test)]"), ("dependency_html.rs", "fn html_candidate(", "fn html_relation(")]:
        adapter = (ROOT / "crates/core/src" / filename).read_text().split(start, 1)[1].split(end, 1)[0]
        if '"cpp"' in adapter:
            raise SystemExit(f"{filename} infers local unit kind from a language name")
    renderer = (ROOT / "crates/core/src/dependency_html.rs").read_text().split("#[cfg(test)]", 1)[0]
    if "fn short_name(" in renderer or "Python standard library" in renderer:
        raise SystemExit("Dependency renderer retains language-specific label policy")
    for filename in ["lines.rs", "line_counter.rs"]:
        source = (ROOT / "crates/core/src" / filename).read_text().split("#[cfg(test)]", 1)[0]
        if re.search(r'"(?:rust|python|cpp|c)"|PythonState|CLike|raw_string|tree_sitter', source):
            raise SystemExit(f"{filename} retains language-specific scanner policy")
    presentation = (ROOT / "crates/core/src/explorer_languages.js").read_text()
    if re.search(r'\b(?:rust|cpp|python|rustCommentDepth|cppKeywords)\b', presentation):
        raise SystemExit("Core explorer registry retains bundled language policy")
    cpp = dependency_edges(ROOT / "crates/analyzers/cpp/src")
    for module in ["qualification", "symbol_index"]:
        if cpp[module]:
            raise SystemExit(f"C++ {module} depends on pack orchestration")
    rust = dependency_edges(ROOT / "crates/analyzers/rust/src")
    cycles = sorted(module for module in rust if module in reachable(rust, module))
    if cycles:
        raise SystemExit("Rust analyzer dependency cycle: " + ", ".join(cycles))
    for module, allowed in {"module_attributes": set(), "modules": {"paths", "module_attributes"}, "symbol_index": {"paths", "project", "modules"}, "associated": {"trait_defaults", "implementation_patterns", "imports", "method_candidates", "trait_visibility", "receivers", "scopes"}, "exports": {"paths", "project", "modules"}, "paths": set(), "names": {"namespaces", "imports", "local_imports", "paths", "prelude", "scopes"}, "imported_items": {"names"}, "namespaces": set(), "trait_visibility": {"namespaces", "imported_items", "names", "imports", "local_imports", "prelude", "scopes"}, "nodes": set(), "attributes": set(), "scopes": {"attributes", "implementation_index"}, "implementation_index": {"modules", "paths"}, "trait_defaults": {"implementation_index", "paths", "imports", "trait_visibility", "method_candidates", "receivers", "scopes", "implementation_patterns"}, "external_candidates": {"nominal", "standard_members", "receivers", "trait_visibility", "method_candidates", "implementation_patterns", "trait_defaults"}, "nominal": set(), "standard_members": {"nominal", "imports", "receivers"}, "receivers": set(), "implementation_patterns": {"paths", "type_applications"}, "type_applications": {"paths"}, "type_properties": {"names", "type_applications"}, "cargo": {"paths", "cargo_targets"}, "cargo_targets": {"paths"}, "bindings": {"nodes"}, "flow": {"nodes"}, "method_candidates": {"namespaces", "nominal", "names", "imports", "paths", "scopes", "implementation_patterns", "trait_visibility", "type_applications"}}.items():
        unexpected = rust[module] - allowed
        if unexpected:
            raise SystemExit(f"Rust {module} crosses its boundary: {sorted(unexpected)}")
    print(f"Rust architecture: {len(rust)} modules, no source-level cycles; manifest and grammar helper boundaries hold")
    print(f"Architecture: {len(edges)} core modules, no source-level cycles; foundational boundaries hold")


if __name__ == "__main__":
    main()
