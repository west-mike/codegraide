/* Optional presentation adapters. Unknown languages remain readable plain text.
 * These are display hints, never parsing or resolution capabilities. */
const ExplorerLanguages = (() => {
  const adapters = new Map();
  function register(language, adapter) {
    adapters.set(language, adapter);
  }
  const fallback = {
    syntax: false,
    keywords: new Set(),
    types: new Set(),
    scope: null,
  };
  const esc = (value) =>
    String(value ?? "").replace(
      /[&<>"']/g,
      (c) =>
        ({
          "&": "&amp;",
          "<": "&lt;",
          ">": "&gt;",
          '"': "&quot;",
          "'": "&#39;",
        })[c],
    );
  function get(language) {
    return adapters.get(language) || fallback;
  }
  function highlighter(language) {
    const spec = get(language),
      keywords = spec.keywords,
      types = spec.types;
    function token(kind, text) {
      return `<span class="tok-${kind}">${esc(text)}</span>`;
    }
    function highlightLine(line, state, marks = []) {
      if (!spec.syntax) return esc(line);
      if (spec.preprocessor && !state.block && line.trimStart().startsWith("#"))
        return token("preproc", line);
      let out = "",
        i = 0;
      while (i < line.length) {
        const custom = spec.scan?.(line, i, state);
        if (custom && custom.end > i && custom.end <= line.length) {
          const text = line.slice(i, custom.end);
          out += custom.kind ? token(custom.kind, text) : esc(text);
          i = custom.end;
          continue;
        }
        if (state.block) {
          const end = line.indexOf("*/", i);
          if (end < 0) return out + token("comment", line.slice(i));
          out += token("comment", line.slice(i, end + 2));
          i = end + 2;
          state.block = false;
          continue;
        }
        // Existing multiline strings take priority over comment-like text.
        if (state.quote) {
          const end = line.indexOf(state.quote, i);
          if (end < 0) return out + token("string", line.slice(i));
          out += token("string", line.slice(i, end + 3));
          i = end + 3;
          state.quote = null;
          continue;
        }
        if (spec.comment && line.startsWith(spec.comment, i)) {
          out += token("comment", line.slice(i));
          break;
        }
        if (spec.block && line.startsWith("/*", i)) {
          const end = line.indexOf("*/", i + 2);
          if (end < 0) {
            state.block = true;
            out += token("comment", line.slice(i));
            break;
          }
          out += token("comment", line.slice(i, end + 2));
          i = end + 2;
          continue;
        }
        if (
          spec.triple &&
          (line.startsWith('"""', i) || line.startsWith("'".repeat(3), i))
        ) {
          const quote = line.slice(i, i + 3),
            end = line.indexOf(quote, i + 3);
          if (end < 0) {
            state.quote = quote;
            return out + token("string", line.slice(i));
          }
          out += token("string", line.slice(i, end + 3));
          i = end + 3;
          continue;
        }
        const ch = line[i];
        if (ch === '"' || ch === "'") {
          let j = i + 1;
          while (j < line.length) {
            if (line[j] === "\\") {
              j += 2;
              continue;
            }
            if (line[j] === ch) {
              j++;
              break;
            }
            j++;
          }
          out += token("string", line.slice(i, j));
          i = j;
          continue;
        }
        if (/[A-Za-z_]/.test(ch)) {
          let j = i + 1;
          while (j < line.length && /[A-Za-z0-9_]/.test(line[j])) j++;
          const word = line.slice(i, j),
            mark = marks.find((m) => m.start === i && m.end === j);
          const html = keywords.has(word)
            ? token(spec.literals?.has(word) ? "literal" : "keyword", word)
            : types.has(word)
              ? token("type", word)
              : esc(word);
          out += mark
            ? `<mark class="callee-call status-${esc(mark.status)}" title="${esc(mark.label)}" aria-label="${esc(mark.label)}">${html}</mark>`
            : html;
          i = j;
          continue;
        }
        if (/[0-9]/.test(ch)) {
          let j = i + 1;
          while (j < line.length && /[A-Za-z0-9_.'’]/.test(line[j])) j++;
          out += token("number", line.slice(i, j));
          i = j;
          continue;
        }
        out += esc(ch);
        i++;
      }
      return out;
    }

    return highlightLine;
  }
  function owner(name, language) {
    return get(language).owner?.(name) ?? "Unspecified scope";
  }
  function isSupport(node) {
    return (
      /(^|\/)(tests?|perf|benchmarks?|third_party|third-party|3rdparty|vendor|external)\//.test(
        node.path || "",
      ) ||
      (get(node.language).support?.(node) ?? false)
    );
  }
  function readable(value, language) {
    const text = value || "";
    if (text.includes("<anonymous-")) return false;
    return get(language).readable?.(text) ?? true;
  }

  function isContainer(node) {
    return [
      "class",
      "struct",
      "namespace",
      "module",
      "trait",
      "enum",
      "union",
    ].includes(node.kind);
  }
  function isDirectChild(parent, child) {
    if (parent.language !== child.language) return false;
    return get(parent.language).directChild?.(parent, child) ?? false;
  }
  return {
    register,
    get,
    highlighter,
    owner,
    isSupport,
    readable,
    isContainer,
    isDirectChild,
  };
})();
if (typeof module !== "undefined") module.exports = ExplorerLanguages;
