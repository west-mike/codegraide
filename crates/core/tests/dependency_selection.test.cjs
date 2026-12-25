const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");
const dependencyTools = require("../src/dependency_explorer.js");
const source = fs.readFileSync(
  require.resolve("../src/dependency_viewer.js"),
  "utf8",
);
// Execute the actual viewer handlers against a small DOM stand-in, without
// loading a browser or duplicating the selection implementation in the test.
const handlers =
  [
    ["inspectItem", "exploreItem"],
    ["updateSelectionStyles", "updateViewButtons"],
  ]
    .map(([start, end]) =>
      source.slice(
        source.indexOf(`function ${start}(`),
        source.indexOf(`function ${end}(`),
      ),
    )
    .join("\n") +
  source.slice(
    source.indexOf("function clearInspection()"),
    source.indexOf('svg.addEventListener("click", () =>'),
  );
function element(dataset) {
  const classes = new Set();
  return {
    dataset,
    classes,
    classList: {
      toggle(name, on) {
        if (on) classes.add(name);
        else classes.delete(name);
      },
    },
  };
}
for (const language of ["rust", "python", "cpp"])
  test(`${language}: clicking highlights, switching updates, and clearing restores every view`, () => {
    const items = ["a", "b", "c", "unrelated"].map((id) => ({
      id,
      name: id,
      members: [id],
      kind: language === "cpp" ? "local-file" : "local-module",
    }));
    const relations = [
      { source: "a", target: "b" },
      { source: "b", target: "c" },
    ];
    const nodes = items.map((item) => element({ nodeId: item.id }));
    const edges = relations.map((_, index) =>
      element({ edgeIndex: String(index) }),
    );
    const state = {
      items,
      relations,
      query: "",
      selected: "a",
      inspected: null,
      selectedEdge: null,
    };
    const context = {
      state,
      dependencyTools,
      nodeById: new Map(items.map((n) => [n.id])),
      nodeLayer: { querySelectorAll: () => nodes },
      edgeLayer: { querySelectorAll: () => edges },
      workspace: { classList: { remove() {} } },
      field: () => ({ setAttribute() {} }),
      showNodeDetails() {},
      showCycleDetails() {},
      showArchitectureDetails() {},
      showPlaceholder() {},
      explorerInteractions: { cancelInspection() {} },
    };
    vm.createContext(context);
    vm.runInContext(handlers, context);
    for (const mode of [
      "overview",
      "neighborhood",
      "path",
      "full",
      "architecture",
    ]) {
      state.mode = mode;
      context.clearInspection();
      assert.ok([...nodes, ...edges].every((e) => !e.classes.has("is-dimmed")));
      context.inspectItem(items[1]);
      assert.ok(nodes[1].classes.has("is-selected"));
      assert.ok(nodes[3].classes.has("is-dimmed"));
      assert.ok(
        [...nodes.slice(0, 3), ...edges].every(
          (e) => !e.classes.has("is-dimmed"),
        ),
      );
      context.inspectItem(items[3]);
      assert.ok(nodes.slice(0, 3).every((e) => e.classes.has("is-dimmed")));
      assert.ok(edges.every((e) => e.classes.has("is-dimmed")));
      context.inspectItem(items[3]); // Same-node click clears, preserving exploration focus.
      assert.equal(state.inspected, null);
      assert.equal(state.selected, "a");
      assert.ok([...nodes, ...edges].every((e) => !e.classes.has("is-dimmed")));
      context.inspectItem(items[1]);
      context.clearInspection();
      assert.ok([...nodes, ...edges].every((e) => !e.classes.has("is-dimmed")));
    }
  });
