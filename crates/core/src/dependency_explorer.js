// Pure operations shared by the offline explorer and its regression tests.
const dependencyTools = (() => {
  const local = (n) => n.kind === "local-file" || n.kind === "local-module";
  const identity = (n) =>
    JSON.stringify([
      n.kind,
      n.name,
      n.path || null,
      n.identity_context || null,
    ]);
  function trace(nodes, relations, seeds, direction, depth) {
    const ids = new Set(seeds),
      adjacent = new Map(nodes.map((n) => [n.id, []]));
    for (const r of relations) {
      if (direction !== "dependents") adjacent.get(r.source)?.push(r.target);
      if (direction !== "dependencies") adjacent.get(r.target)?.push(r.source);
    }
    let frontier = [...ids];
    for (let step = 0; frontier.length && step < depth; step++) {
      const next = [];
      for (const id of frontier)
        for (const target of adjacent.get(id) || [])
          if (!ids.has(target)) {
            ids.add(target);
            next.push(target);
          }
      frontier = next;
    }
    return ids;
  }
  // Traverse each direction independently: reversing direction at a shared
  // dependency would incorrectly highlight siblings outside the selected chain.
  function selectionChain(nodes, relations, selected) {
    if (!nodes.some((node) => node.id === selected)) {
      return {
        nodes: new Set(nodes.map((node) => node.id)),
        edges: new Set(relations.map((_, index) => index)),
      };
    }
    const upstream = trace(
      nodes,
      relations,
      [selected],
      "dependents",
      Infinity,
    );
    const downstream = trace(
      nodes,
      relations,
      [selected],
      "dependencies",
      Infinity,
    );
    const edges = new Set();
    relations.forEach((relation, index) => {
      if (
        (upstream.has(relation.source) && upstream.has(relation.target)) ||
        (downstream.has(relation.source) && downstream.has(relation.target))
      )
        edges.add(index);
    });
    return { nodes: new Set([...upstream, ...downstream]), edges };
  }
  function path(nodes, relations, from, to) {
    const ids = new Set(nodes.filter(local).map((n) => n.id));
    if (!ids.has(from) || !ids.has(to)) return null;
    const adjacent = new Map([...ids].map((id) => [id, []]));
    for (const r of relations)
      if (r.kind === "exact" && ids.has(r.source) && ids.has(r.target))
        adjacent.get(r.source).push(r.target);
    const previous = new Map([[from, null]]),
      queue = [from];
    for (let i = 0; i < queue.length; i++) {
      const id = queue[i];
      if (id === to) {
        const result = [];
        for (let p = to; p !== null; p = previous.get(p)) result.push(p);
        return result.reverse();
      }
      for (const target of adjacent.get(id).sort())
        if (!previous.has(target)) {
          previous.set(target, id);
          queue.push(target);
        }
    }
    return null;
  }
  function validateArchitecture(value) {
    if (
      !value ||
      value.format !== "dependency-architecture-v1" ||
      !Array.isArray(value.groups) ||
      !Array.isArray(value.rules)
    )
      throw Error("Choose a dependency architecture configuration.");
    if (value.groups.length > 200 || value.rules.length > 2000)
      throw Error("Configuration is too large.");
    const names = new Set(),
      prefixes = new Set();
    const groups = value.groups.map((g) => {
      if (
        typeof g.name !== "string" ||
        !g.name.trim() ||
        names.has(g.name) ||
        !Array.isArray(g.prefixes) ||
        !g.prefixes.length
      )
        throw Error(
          "Each group needs a unique name and at least one path prefix.",
        );
      names.add(g.name);
      const paths = g.prefixes.map((prefix) => {
        if (typeof prefix !== "string")
          throw Error("Path prefixes must be text.");
        const p = prefix.trim().replaceAll("\\", "/").replace(/\/$/, "");
        if (
          !p ||
          p.startsWith("/") ||
          p.split("/").includes("..") ||
          prefixes.has(p)
        )
          throw Error("Use unique repository-relative path prefixes.");
        prefixes.add(p);
        return p;
      });
      return { name: g.name, prefixes: paths };
    });
    const rules = value.rules.map((r) => {
      if (!names.has(r.from) || !names.has(r.to) || r.from === r.to)
        throw Error("Rules need two different existing groups.");
      return { from: r.from, to: r.to };
    });
    return { format: "dependency-architecture-v1", groups, rules };
  }
  function membership(nodes, config) {
    const result = new Map();
    for (const n of nodes.filter(local)) {
      const name = n.path || n.name;
      let best = null;
      for (const group of config.groups)
        for (const prefix of group.prefixes)
          if (
            (name === prefix || name.startsWith(prefix + "/")) &&
            (!best || prefix.length > best.length)
          )
            best = { name: group.name, length: prefix.length };
      if (best) result.set(n.id, best.name);
    }
    return result;
  }
  function violations(nodes, relations, config) {
    const groups = membership(nodes, config),
      forbidden = new Set(
        config.rules.map((r) => JSON.stringify([r.from, r.to])),
      );
    return relations
      .filter((r) =>
        forbidden.has(
          JSON.stringify([groups.get(r.source), groups.get(r.target)]),
        ),
      )
      .map((r) => ({
        ...r,
        fromGroup: groups.get(r.source),
        toGroup: groups.get(r.target),
        confirmed: r.kind === "exact",
      }));
  }
  function snapshot(data, label) {
    return {
      format: "dependency-snapshot-v2",
      provenance: data.provenance || null,
      label: label.trim() || "Unlabelled report",
      nodes: data.nodes.map((n) => ({
        id: n.id,
        name: n.name,
        kind: n.kind,
        path: n.path,
        identity_context: n.identity_context,
      })),
      relations: data.relations.map((r) => ({
        source: r.source,
        target: r.target,
        kind: r.kind,
      })),
    };
  }
  function validateSnapshot(value) {
    if (
      !value ||
      !["dependency-snapshot-v1", "dependency-snapshot-v2"].includes(
        value.format,
      ) ||
      typeof value.label !== "string" ||
      !Array.isArray(value.nodes) ||
      !Array.isArray(value.relations)
    )
      throw Error("Choose a saved dependency snapshot.");
    if (value.nodes.length > 100000 || value.relations.length > 500000)
      throw Error("Snapshot is too large.");
    const ids = new Set(),
      keys = new Set();
    for (const n of value.nodes) {
      if (
        typeof n.id !== "string" ||
        typeof n.name !== "string" ||
        typeof n.kind !== "string" ||
        ids.has(n.id) ||
        keys.has(identity(n))
      )
        throw Error("Snapshot contains invalid or duplicate nodes.");
      ids.add(n.id);
      keys.add(identity(n));
    }
    for (const r of value.relations)
      if (
        !ids.has(r.source) ||
        !ids.has(r.target) ||
        typeof r.kind !== "string"
      )
        throw Error("Snapshot contains invalid connections.");
    return value;
  }
  function compare(current, baseline) {
    const rows = (data) => {
      const nodes = new Map(data.nodes.map((n) => [n.id, n]));
      return new Map(
        data.relations.map((r) => {
          const source = nodes.get(r.source),
            target = nodes.get(r.target);
          return [
            JSON.stringify([identity(source), identity(target), r.kind]),
            { source, target, kind: r.kind },
          ];
        }),
      );
    };
    const now = rows(current),
      before = rows(baseline);
    return {
      added: [...now].filter(([key]) => !before.has(key)).map(([, r]) => r),
      removed: [...before].filter(([key]) => !now.has(key)).map(([, r]) => r),
    };
  }
  function compareNodes(current, baseline) {
    const now = new Map(current.nodes.map((n) => [identity(n), n]));
    const before = new Map(baseline.nodes.map((n) => [identity(n), n]));
    return {
      added: [...now]
        .filter(([key]) => !before.has(key))
        .map(([, node]) => node),
      removed: [...before]
        .filter(([key]) => !now.has(key))
        .map(([, node]) => node),
    };
  }
  function compareProvenance(current, baseline) {
    const a = current.provenance,
      b = baseline.provenance;
    const warnings = [];
    if (!a || !b)
      warnings.push(
        "Analysis provenance is missing; this comparison is exploratory.",
      );
    else if (JSON.stringify(a) !== JSON.stringify(b))
      warnings.push(
        "Analysis definitions, selection or resolver context differ; changes may reflect report options.",
      );
    if (!a?.commit || !b?.commit)
      warnings.push(
        "Source revisions are unverified; labels are not commit identities.",
      );
    return warnings;
  }
  function graphWindow(graph, selected, limit) {
    if (graph.items.length <= limit) return { ...graph, omitted: 0 };
    const byId = new Map(graph.items.map((n) => [n.id, n])),
      adj = new Map(graph.items.map((n) => [n.id, []]));
    for (const r of graph.relations) {
      adj.get(r.source)?.push(r.target);
      adj.get(r.target)?.push(r.source);
    }
    const ids = new Set(),
      queue = byId.has(selected) ? [selected] : [],
      seeds = graph.items.map((n) => n.id);
    let cursor = 0;
    while (ids.size < limit && (queue.length || cursor < seeds.length)) {
      const id = queue.length ? queue.shift() : seeds[cursor++];
      if (ids.has(id) || !byId.has(id)) continue;
      ids.add(id);
      for (const next of adj.get(id) || [])
        if (!ids.has(next)) queue.push(next);
    }
    return {
      items: graph.items.filter((n) => ids.has(n.id)),
      relations: graph.relations.filter(
        (r) => ids.has(r.source) && ids.has(r.target),
      ),
      omitted: graph.items.length - ids.size,
    };
  }
  // Condense cycles in the *displayed* graph, including collapsed architecture
  // groups. Global metric SCCs cannot describe cycles created by grouping.
  function layout(items, relations, vertical = false, offsets = new Map()) {
    const ordered = [...items].sort(
      (a, b) => a.name.localeCompare(b.name) || a.id.localeCompare(b.id),
    );
    const ids = ordered.map((n) => n.id),
      adj = new Map(ids.map((id) => [id, []])),
      reverse = new Map(ids.map((id) => [id, []]));
    for (const r of relations)
      if (adj.has(r.source) && adj.has(r.target)) {
        adj.get(r.source).push(r.target);
        reverse.get(r.target).push(r.source);
      }
    const visited = new Set(),
      finish = [];
    for (const seed of ids) {
      if (visited.has(seed)) continue;
      visited.add(seed);
      const stack = [[seed, 0]];
      while (stack.length) {
        const frame = stack[stack.length - 1],
          neighbors = adj.get(frame[0]);
        if (frame[1] < neighbors.length) {
          const next = neighbors[frame[1]++];
          if (!visited.has(next)) {
            visited.add(next);
            stack.push([next, 0]);
          }
        } else {
          finish.push(frame[0]);
          stack.pop();
        }
      }
    }
    const component = new Map();
    let count = 0;
    for (const seed of finish.reverse()) {
      if (component.has(seed)) continue;
      const stack = [seed];
      component.set(seed, count);
      while (stack.length) {
        const id = stack.pop();
        for (const next of reverse.get(id))
          if (!component.has(next)) {
            component.set(next, count);
            stack.push(next);
          }
      }
      count++;
    }
    const edges = Array.from({ length: count }, () => new Set()),
      indegree = Array(count).fill(0),
      rank = Array(count).fill(0);
    for (const [source, neighbors] of adj)
      for (const target of neighbors) {
        const a = component.get(source),
          b = component.get(target);
        if (a !== b && !edges[a].has(b)) {
          edges[a].add(b);
          indegree[b]++;
        }
      }
    const queue = indegree.flatMap((n, i) => (n === 0 ? [i] : []));
    for (let i = 0; i < queue.length; i++) {
      const source = queue[i];
      for (const target of edges[source]) {
        rank[target] = Math.max(rank[target], rank[source] + 1);
        if (--indegree[target] === 0) queue.push(target);
      }
    }
    const layers = new Map();
    for (const item of ordered) {
      const level = rank[component.get(item.id)];
      if (!layers.has(level)) layers.set(level, []);
      layers.get(level).push(item);
    }
    const positions = new Map(),
      maxRows = Math.max(0, ...[...layers.values()].map((row) => row.length));
    for (const [level, row] of layers)
      row.forEach((item, index) => {
        const slot = (maxRows - row.length) / 2 + index;
        const expanded = ["cycle", "package", "architecture"].includes(
          item.kind,
        );
        const base = vertical
          ? { x: 70 + slot * 250 + (expanded ? 0 : 15), y: 60 + level * 160 }
          : { x: 70 + level * 285, y: 60 + slot * 96 + (expanded ? 0 : 6) };
        const moved = offsets.get(item.id) || { x: 0, y: 0 };
        positions.set(item.id, { x: base.x + moved.x, y: base.y + moved.y });
      });
    return positions;
  }
  // Keep labels readable. When a graph exceeds the viewport, center its focus
  // and leave the remaining nodes accessible by pan/zoom rather than shrinking text.
  function frame(bounds, width, height, focus, minimumScale = 0.7) {
    const graphWidth = Math.max(1, bounds.maxX - bounds.minX),
      graphHeight = Math.max(1, bounds.maxY - bounds.minY);
    const fitted = Math.min(
      (width - 90) / graphWidth,
      (height - 110) / graphHeight,
    );
    const scale = Math.min(1.35, Math.max(minimumScale, fitted));
    const center =
      focus && fitted < minimumScale
        ? focus
        : {
            x: (bounds.minX + bounds.maxX) / 2,
            y: (bounds.minY + bounds.maxY) / 2,
          };
    return {
      scale,
      x: width / 2 - center.x * scale,
      y: height / 2 - center.y * scale,
    };
  }
  return {
    selectionChain,
    frame,
    layout,
    graphWindow,
    local,
    trace,
    path,
    validateArchitecture,
    membership,
    violations,
    snapshot,
    validateSnapshot,
    compare,
    compareNodes,
    compareProvenance,
  };
})();
if (typeof module !== "undefined") module.exports = dependencyTools;
