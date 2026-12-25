const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");
function registry() {
  const context = { module: { exports: {} } };
  vm.runInNewContext(
    fs.readFileSync(require.resolve("../src/explorer_languages.js"), "utf8"),
    context,
  );
  return context.module.exports;
}
test("core has no implicitly installed language policy", () => {
  const languages = registry();
  for (const language of ["rust", "python", "cpp", "unknown"]) {
    assert.equal(
      languages.highlighter(language)("<fn & 'x'>", {}),
      "&lt;fn &amp; &#39;x&#39;&gt;",
    );
    assert.equal(languages.owner("a::b", language), "Unspecified scope");
    assert.equal(
      languages.isDirectChild(
        { language, name: "a" },
        { language, name: "a::b" },
      ),
      false,
    );
  }
});
test("independent presentation capabilities support an explicitly supplied language", () => {
  const languages = registry();
  languages.register("example", {
    syntax: true,
    keywords: new Set(["perform"]),
    types: new Set(),
    comment: "!",
    owner: (name) => name.split("/")[0],
    directChild: (parent, child) => child.name === parent.name + "/member",
    scan: (line, i) =>
      line[i] === "@" ? { end: line.length, kind: "string" } : null,
  });
  assert.match(
    languages.highlighter("example")("perform ! <comment>", {}),
    /tok-keyword.*tok-comment.*&lt;comment&gt;/,
  );
  assert.match(
    languages.highlighter("example")("@<literal>", {}),
    /tok-string.*&lt;literal&gt;/,
  );
  assert.equal(languages.owner("unit/member", "example"), "unit");
  assert.equal(
    languages.isDirectChild(
      { language: "example", name: "unit" },
      { language: "example", name: "unit/member" },
    ),
    true,
  );
  assert.equal(
    languages.isDirectChild(
      { language: "example", name: "unit" },
      { language: "other", name: "unit/member" },
    ),
    false,
  );
  assert.equal(languages.owner("unit/member", "other"), "Unspecified scope");
});
