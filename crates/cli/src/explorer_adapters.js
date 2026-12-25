/* Bundled language presentation policy, composed by the CLI. */
(function install(languages) {
  const cppKeywords = new Set(
    "alignas alignof asm auto break case catch class concept const consteval constexpr constinit const_cast continue co_await co_return co_yield decltype default delete do dynamic_cast else enum explicit export extern false for friend goto if inline mutable namespace new noexcept nullptr operator private protected public register reinterpret_cast requires return sizeof static static_assert static_cast struct switch template this thread_local throw true try typedef typeid typename union unsigned using virtual void volatile while".split(
      " ",
    ),
  );
  const cppTypes = new Set(
    "bool char char8_t char16_t char32_t double float int long short signed size_t string string_view uint8_t uint16_t uint32_t uint64_t wchar_t".split(
      " ",
    ),
  );

  const adapters = new Map([
    [
      "cpp",
      {
        syntax: true,
        keywords: cppKeywords,
        types: cppTypes,
        comment: "//",
        block: true,
        preprocessor: true,
        scope: "::",
      },
    ],
    [
      "rust",
      {
        syntax: true,
        keywords: new Set(
          "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while yield".split(
            " ",
          ),
        ),
        types: new Set(
          "bool char str usize isize u8 u16 u32 u64 u128 i8 i16 i32 i64 i128 f32 f64".split(
            " ",
          ),
        ),
        comment: "//",
        block: true,
        scope: "::",
      },
    ],
    [
      "python",
      {
        syntax: true,
        keywords: new Set(
          "and as assert async await break case class continue def del elif else except False finally for from global if import in is lambda match None nonlocal not or pass raise return True try while with yield".split(
            " ",
          ),
        ),
        types: new Set(),
        comment: "#",
        triple: true,
        scope: ".",
      },
    ],
  ]);
  function scanRust(line, i, state) {
    if (state.rawEnd) {
      const end = line.indexOf(state.rawEnd, i);
      if (end < 0) return { end: line.length, kind: "string" };
      const next = end + state.rawEnd.length;
      state.rawEnd = null;
      return { end: next, kind: "string" };
    }
    if (state.rustCommentDepth || line.startsWith("/*", i)) {
      if (!state.rustCommentDepth) {
        state.rustCommentDepth = 1;
        i += 2;
      }
      while (i < line.length && state.rustCommentDepth) {
        if (line.startsWith("/*", i)) {
          state.rustCommentDepth++;
          i += 2;
        } else if (line.startsWith("*/", i)) {
          state.rustCommentDepth--;
          i += 2;
        } else i++;
      }
      return { end: i, kind: "comment" };
    }
    const raw = /^(?:br|cr|r)(#*)"/.exec(line.slice(i));
    if (raw) {
      const delimiter = '"' + raw[1],
        end = line.indexOf(delimiter, i + raw[0].length);
      if (end < 0) {
        state.rawEnd = delimiter;
        return { end: line.length, kind: "string" };
      }
      return { end: end + delimiter.length, kind: "string" };
    }
    const lifetime = /^'[A-Za-z_][A-Za-z0-9_]*/.exec(line.slice(i));
    if (lifetime && line[i + lifetime[0].length] !== "'")
      return { end: i + lifetime[0].length, kind: null };
    return null;
  }
  function owner(name, language) {
    const spec = adapters.get(language);
    if (!spec.scope) return "Unspecified scope";
    // Python display identities carry a module prefix separated by ::.
    const parts = name.split(spec.scope === "." ? "::" : spec.scope);
    if (spec.scope === "." && parts.length > 1) {
      const symbol = parts.pop().split(".");
      symbol.pop();
      return [...parts, ...symbol].join(".") || "Global scope";
    }
    parts.pop();
    return parts.join(spec.scope) || "Global scope";
  }
  function isDirectChild(parent, child) {
    const separator = adapters.get(parent.language).scope;
    if (!separator || parent.language !== child.language) return false;
    const prefix = parent.name + separator;
    if (
      child.name.startsWith(prefix) &&
      !child.name.slice(prefix.length).includes(separator)
    )
      return true;
    if (
      parent.language === "rust" &&
      ["struct", "enum", "union"].includes(parent.kind)
    ) {
      const end = child.name.lastIndexOf(">::"),
        start = child.name.indexOf("<");
      if (
        start >= 0 &&
        end > start &&
        !child.name.slice(end + 3).includes("::")
      ) {
        const implementation = child.name.slice(start + 1, end),
          split = implementation.indexOf(" as ");
        if (split >= 0)
          return (
            child.name.slice(0, start) + implementation.slice(0, split) ===
            parent.name
          );
      }
    }
    return false;
  }

  adapters.get("rust").scan = scanRust;
  for (const [language, spec] of adapters) {
    spec.owner = (name) => owner(name, language);
    spec.directChild = isDirectChild;
    spec.literals = new Set(["true", "false", "nullptr"]);
    languages.register(language, spec);
  }
  adapters.get("cpp").support = (node) =>
    /(^|\/)doctest[^/]*\.(h|hpp|cc|cpp)$/.test(node.path || "");
  adapters.get("cpp").readable = (text) =>
    (text.match(/</g) || []).length === (text.match(/>/g) || []).length &&
    !/(^|::)DOCTEST_/.test(text);
})(
  typeof module !== "undefined"
    ? (module.exports = require("../../core/src/explorer_languages.js"))
    : ExplorerLanguages,
);
