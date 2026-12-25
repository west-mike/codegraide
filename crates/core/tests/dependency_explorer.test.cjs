const { test } = require("node:test");
const assert = require("node:assert/strict");
const t = require("../src/dependency_explorer.js");
const nodes = [
  { id: "a", name: "domain/a.hpp", path: "domain/a.hpp", kind: "local-file" },
  { id: "b", name: "storage/b.hpp", path: "storage/b.hpp", kind: "local-file" },
  {
    id: "c",
    name: "storage/detail/c.hpp",
    path: "storage/detail/c.hpp",
    kind: "local-file",
  },
  { id: "x", name: "vector", kind: "system-header" },
];
const relations = [
  { source: "a", target: "b", kind: "exact" },
  { source: "b", target: "c", kind: "exact" },
  { source: "c", target: "a", kind: "exact" },
  { source: "a", target: "x", kind: "inferred" },
];
test("trace respects depth, direction, cycles and full reachability", () => {
  assert.deepEqual(
    [...t.trace(nodes, relations, ["a"], "dependencies", 0)],
    ["a"],
  );
  assert.deepEqual(
    [...t.trace(nodes, relations, ["a"], "dependencies", 1)].sort(),
    ["a", "b", "x"],
  );
  assert.deepEqual(
    [...t.trace(nodes, relations, ["a"], "dependents", 1)].sort(),
    ["a", "c"],
  );
  assert.deepEqual(
    [...t.trace(nodes, relations, ["a"], "both", Infinity)].sort(),
    ["a", "b", "c", "x"],
  );
});
test("path uses exact local dependencies, handles same node and disconnected nodes", () => {
  assert.deepEqual(t.path(nodes, relations, "a", "c"), ["a", "b", "c"]);
  assert.deepEqual(t.path(nodes, relations, "a", "a"), ["a"]);
  assert.equal(t.path(nodes, relations, "a", "x"), null);
  assert.equal(
    t.path(
      nodes,
      relations.filter((r) => r.target !== "c"),
      "a",
      "c",
    ),
    null,
  );
  assert.equal(t.path(nodes, relations, "missing", "c"), null);
});
const config = {
  format: "dependency-architecture-v1",
  groups: [
    { name: "Domain", prefixes: ["domain"] },
    { name: "Storage", prefixes: ["storage"] },
    { name: "Detail", prefixes: ["storage/detail"] },
  ],
  rules: [{ from: "Domain", to: "Storage" }],
};
test("architecture uses path boundaries and most specific prefix", () => {
  const groups = t.membership(
    [...nodes, { id: "d", name: "storage2/a.hpp", kind: "local-file" }],
    config,
  );
  assert.equal(groups.get("a"), "Domain");
  assert.equal(groups.get("b"), "Storage");
  assert.equal(groups.get("c"), "Detail");
  assert.equal(groups.has("d"), false);
  assert.equal(groups.has("x"), false);
});
test("rule findings distinguish exact violations from uncertain matches", () => {
  const findings = t.violations(
    nodes,
    [...relations, { source: "a", target: "b", kind: "inferred" }],
    config,
  );
  assert.equal(findings.length, 2);
  assert.equal(findings[0].confirmed, true);
  assert.equal(findings[1].confirmed, false);
});
test("architecture validation rejects ambiguous configuration and unsafe paths", () => {
  assert.equal(t.validateArchitecture(config).groups.length, 3);
  for (const invalid of [
    { ...config, groups: [...config.groups, config.groups[0]] },
    { ...config, rules: [{ from: "Domain", to: "missing" }] },
    { ...config, groups: [{ name: "A", prefixes: ["../x"] }] },
    { ...config, groups: [{ name: "A", prefixes: ["/x"] }] },
    {
      ...config,
      groups: [
        { name: "A", prefixes: ["a"] },
        { name: "B", prefixes: ["a"] },
      ],
    },
  ])
    assert.throws(() => t.validateArchitecture(invalid));
});
test("comparison ignores regenerated IDs and reports status changes", () => {
  const snapshot = t.snapshot({ nodes, relations }, "abc123");
  t.validateSnapshot(snapshot);
  const current = {
    nodes: nodes.map((n) => ({ ...n, id: n.id + "2" })),
    relations: relations.map((r) => ({
      ...r,
      source: r.source + "2",
      target: r.target + "2",
    })),
  };
  assert.deepEqual(t.compare(current, snapshot), { added: [], removed: [] });
  current.relations[0].kind = "inferred";
  const diff = t.compare(current, snapshot);
  assert.equal(diff.added.length, 1);
  assert.equal(diff.removed.length, 1);
  assert.equal(diff.added[0].kind, "inferred");
});
test("comparison retains removed files and dependencies", () => {
  const baseline = t.snapshot({ nodes, relations }, "older");
  const diff = t.compare(
    { nodes: nodes.slice(0, 2), relations: relations.slice(0, 1) },
    baseline,
  );
  assert.equal(diff.removed.length, 3);
  assert.ok(diff.removed.some((r) => r.target.name === "storage/detail/c.hpp"));
});
test("snapshot validation rejects missing endpoints and duplicate identities", () => {
  const snapshot = t.snapshot({ nodes, relations }, "head");
  assert.throws(() => t.validateSnapshot({ ...snapshot, nodes: [] }));
  assert.throws(() =>
    t.validateSnapshot({
      ...snapshot,
      nodes: [...nodes, { ...nodes[0], id: "other" }],
    }),
  );
  assert.throws(() => t.validateSnapshot({ nodes, relations }));
});

test("large graph window keeps focus and neighbours and never emits dangling edges", () => {
  const graph = {
    items: Array.from({ length: 300 }, (_, i) => ({ id: String(i) })),
    relations: Array.from({ length: 299 }, (_, i) => ({
      source: String(i),
      target: String(i + 1),
    })),
  };
  const result = t.graphWindow(graph, "200", 5),
    ids = new Set(result.items.map((n) => n.id));
  assert.equal(result.omitted, 295);
  assert(ids.has("200"));
  assert(ids.has("199"));
  assert(ids.has("201"));
  assert(result.relations.every((r) => ids.has(r.source) && ids.has(r.target)));
  assert.equal(t.graphWindow(graph, "200", 400).omitted, 0);
});

test("layout keeps dependency direction through displayed cycles in both orientations", () => {
  const items = ["entry", "a", "b", "leaf", "external"].map((id) => ({
    id,
    name: id,
  }));
  const edges = [
    ["entry", "a"],
    ["a", "b"],
    ["b", "a"],
    ["b", "leaf"],
    ["leaf", "external"],
  ].map(([source, target]) => ({ source, target }));
  for (const vertical of [false, true]) {
    const axis = vertical ? "y" : "x",
      positions = t.layout(items, edges, vertical);
    for (const [source, target] of [
      ["entry", "a"],
      ["b", "leaf"],
      ["leaf", "external"],
    ])
      assert(
        positions.get(source)[axis] < positions.get(target)[axis],
        `${source} must precede ${target}`,
      );
    assert.equal(positions.get("a")[axis], positions.get("b")[axis]);
    assert.deepEqual(
      t.layout([...items].reverse(), [...edges].reverse(), vertical),
      positions,
    );
  }
});
test("layout preserves independent orientation offsets and supports disconnected graphs", () => {
  const items = [
      { id: "a", name: "a" },
      { id: "b", name: "b" },
    ],
    edges = [{ source: "a", target: "b" }];
  const base = t.layout(items, edges, true),
    moved = t.layout(items, edges, true, new Map([["a", { x: 10, y: 20 }]]));
  assert.equal(moved.get("a").y, base.get("a").y + 20);
  assert.deepEqual(moved.get("b"), base.get("b"));
  assert.equal(t.layout(items, [], true).size, 2);
  assert.equal(t.layout([], []).size, 0);
});

test("large graph framing preserves readable labels and centers the selected node", () => {
  const focus = { x: 2000, y: 4000 };
  const view = t.frame(
    { minX: 0, minY: 0, maxX: 5000, maxY: 9000 },
    700,
    850,
    focus,
  );
  assert.equal(view.scale, 0.7);
  assert.equal(view.x + focus.x * view.scale, 350);
  assert.equal(view.y + focus.y * view.scale, 425);
});
test("small graph framing fits every node with space around it", () => {
  const bounds = { minX: 70, minY: 60, maxX: 545, maxY: 214 };
  const view = t.frame(bounds, 700, 850);
  assert.ok(view.x + bounds.minX * view.scale >= 40);
  assert.ok(view.x + bounds.maxX * view.scale <= 660);
});
test("shorter dependency layers are centered on the widest layer", () => {
  const items = ["a", "b", "c"].map((id) => ({ id, name: id }));
  const relations = [
    { source: "a", target: "c" },
    { source: "b", target: "c" },
  ];
  const horizontal = t.layout(items, relations),
    vertical = t.layout(items, relations, true);
  assert.equal(
    (horizontal.get("a").y + horizontal.get("b").y) / 2,
    horizontal.get("c").y,
  );
  assert.equal(
    (vertical.get("a").x + vertical.get("b").x) / 2,
    vertical.get("c").x,
  );
});

test("selection follows upstream and downstream chains without unrelated branches", () => {
  const nodes = [
    "ancestor",
    "parent",
    "focus",
    "child",
    "leaf",
    "sibling",
    "other",
    "isolated",
  ].map((id) => ({ id }));
  const relations = [
    ["ancestor", "parent"],
    ["parent", "focus"],
    ["focus", "child"],
    ["child", "leaf"],
    ["sibling", "child"],
    ["parent", "other"],
  ].map(([source, target]) => ({ source, target }));
  const chain = t.selectionChain(nodes, relations, "focus");
  assert.deepEqual([...chain.nodes].sort(), [
    "ancestor",
    "child",
    "focus",
    "leaf",
    "parent",
  ]);
  assert.deepEqual([...chain.edges], [0, 1, 2, 3]);
  for (const selected of [null, "missing"]) {
    const all = t.selectionChain(nodes, relations, selected);
    assert.equal(all.nodes.size, nodes.length);
    assert.equal(all.edges.size, relations.length);
  }
  const isolated = t.selectionChain(nodes, relations, "isolated");
  assert.deepEqual([...isolated.nodes], ["isolated"]);
  assert.equal(isolated.edges.size, 0);
});
test("selection terminates at cycles and includes visible uncertain evidence", () => {
  const nodes = ["a", "b", "c", "boundary", "other"].map((id) => ({ id }));
  const relations = [
    { source: "a", target: "b" },
    { source: "b", target: "c" },
    { source: "c", target: "a" },
    { source: "c", target: "boundary", kind: "unresolved" },
  ];
  const chain = t.selectionChain(nodes, relations, "a");
  assert.deepEqual([...chain.nodes].sort(), ["a", "b", "boundary", "c"]);
  assert.equal(chain.edges.size, 4);
});

test("two / three / one node layers share a center in both orientations", () => {
  const items = [
    "left1",
    "left2",
    "middle1",
    "middle2",
    "middle3",
    "right",
  ].map((id) => ({ id, name: id, kind: "package" }));
  const relations = [
    ["left1", "middle1"],
    ["left1", "middle2"],
    ["left1", "middle3"],
    ["middle1", "right"],
    ["middle2", "right"],
    ["middle3", "right"],
  ].map(([source, target]) => ({ source, target }));
  for (const vertical of [false, true]) {
    const positions = t.layout(items, relations, vertical),
      axis = vertical ? "x" : "y";
    const leftCenter =
      (positions.get("left1")[axis] + positions.get("left2")[axis]) / 2;
    assert.equal(leftCenter, positions.get("middle2")[axis]);
    assert.equal(leftCenter, positions.get("right")[axis]);
  }
});

test("snapshot roundtrip keeps equal boundary labels separate by source context", () => {
  const boundaries = [
    {
      id: "x",
      name: "missing",
      kind: "unresolved",
      identity_context: "rust:a",
    },
    {
      id: "y",
      name: "missing",
      kind: "unresolved",
      identity_context: "rust:b",
    },
  ];
  const graph = {
    nodes: [...nodes.slice(0, 2), ...boundaries],
    relations: [
      { source: "a", target: "x", kind: "unresolved" },
      { source: "b", target: "y", kind: "unresolved" },
    ],
  };
  const snapshot = t.validateSnapshot(
    JSON.parse(JSON.stringify(t.snapshot(graph, "head"))),
  );
  assert.equal(snapshot.nodes.length, 4);
  assert.deepEqual(t.compare(graph, snapshot), { added: [], removed: [] });
  const changed = {
    ...graph,
    relations: [
      { source: "a", target: "y", kind: "unresolved" },
      graph.relations[1],
    ],
  };
  const diff = t.compare(changed, snapshot);
  assert.equal(diff.added.length, 1);
  assert.equal(diff.removed.length, 1);
});

test("comparison includes isolated nodes and warns about changed analysis provenance", () => {
  const baseline = t.snapshot(
    { nodes, relations, provenance: { language: "rust", commit: null } },
    "base",
  );
  const current = {
    nodes: [
      ...nodes,
      { id: "isolated", kind: "local-module", name: "new", path: "new.rs" },
    ],
    relations,
    provenance: { language: "python", commit: null },
  };
  assert.equal(t.compareNodes(current, baseline).added[0].name, "new");
  assert.equal(t.compare(current, baseline).added.length, 0);
  assert.equal(t.compareProvenance(current, baseline).length, 2);
});

test("fit-visible mode frames a large graph without minimum readable zoom clipping", () => {
  const bounds = { minX: 0, minY: 0, maxX: 4000, maxY: 2000 };
  const fit = t.frame(bounds, 800, 600, null, 0.01);
  assert(fit.x >= 0 && fit.y >= 0);
  assert(fit.x + bounds.maxX * fit.scale <= 800);
  assert(fit.y + bounds.maxY * fit.scale <= 600);
});
