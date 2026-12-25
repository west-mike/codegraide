//! Query-neutral graph selection. Renderers and queries consume this view.
use crate::graph::{
    DependencyGraphAnalysis, DependencyNode, DependencyNodeKind, DependencyRelation,
    DependencyRelationKind, DependencyScc,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum DependencyDirection {
    Dependencies,
    Dependents,
    Both,
}

impl DependencyDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dependencies => "dependencies",
            Self::Dependents => "dependents",
            Self::Both => "both",
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct DependencyGraphFilter {
    pub focus_modules: Vec<String>,
    pub direction: DependencyDirection,
    pub depth: usize,
    pub exact_only: bool,
    pub local_only: bool,
    pub cycles_only: bool,
}

impl Default for DependencyGraphFilter {
    fn default() -> Self {
        Self {
            focus_modules: Vec::new(),
            direction: DependencyDirection::Both,
            depth: 1,
            exact_only: false,
            local_only: false,
            cycles_only: false,
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct DependencyGraphViewNode {
    pub id: String,
    pub node: DependencyNode,
    pub fan_in: usize,
    pub fan_out: usize,
    pub cyclic_component: Option<usize>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct DependencyGraphView {
    pub filter: DependencyGraphFilter,
    pub nodes: Vec<DependencyGraphViewNode>,
    pub relations: Vec<DependencyRelation>,
    pub strongly_connected_components: Vec<DependencyScc>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct DependencyGraphFilterError {
    pub module: String,
    pub suggestions: Vec<String>,
}

impl fmt::Display for DependencyGraphFilterError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "focus unit {:?} is not a local dependency unit",
            self.module
        )?;
        if !self.suggestions.is_empty() {
            write!(formatter, "; did you mean {}?", self.suggestions.join(", "))?;
        }
        Ok(())
    }
}

impl std::error::Error for DependencyGraphFilterError {}

pub fn filter_dependency_graph(
    analysis: &DependencyGraphAnalysis,
    filter: &DependencyGraphFilter,
) -> Result<DependencyGraphView, DependencyGraphFilterError> {
    let full_ids = analysis
        .nodes
        .iter()
        .enumerate()
        .map(|(index, node)| (node.clone(), format!("n{index:04}")))
        .collect::<BTreeMap<_, _>>();
    let local_names = analysis
        .nodes
        .iter()
        .filter_map(|node| match node {
            DependencyNode::LocalModule(module) => {
                Some((module.id.qualified_name().to_owned(), node.clone()))
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    let allowed_relations = analysis
        .relations
        .iter()
        .filter(|relation| !filter.exact_only || relation.kind == DependencyRelationKind::Exact)
        .cloned()
        .collect::<Vec<_>>();

    let mut selected = if filter.cycles_only {
        analysis
            .cycles
            .iter()
            .flat_map(|component| component.members.iter().cloned())
            .collect::<BTreeSet<_>>()
    } else if filter.focus_modules.is_empty() {
        analysis.nodes.iter().cloned().collect()
    } else {
        let mut seeds = BTreeSet::new();
        for requested in &filter.focus_modules {
            let matches = local_names
                .iter()
                .filter(|(name, _)| name == requested)
                .map(|(_, node)| node.clone())
                .collect::<Vec<_>>();
            if matches.is_empty() {
                return Err(DependencyGraphFilterError {
                    module: requested.clone(),
                    suggestions: suggestions(requested, &local_names),
                });
            }
            seeds.extend(matches);
        }
        traverse(&seeds, &allowed_relations, filter.direction, filter.depth)
    };

    complete_selected_cycles(&mut selected, &analysis.cycles);
    if filter.exact_only {
        selected.retain(|node| {
            !matches!(
                node.kind(),
                DependencyNodeKind::Ambiguous
                    | DependencyNodeKind::Unresolved
                    | DependencyNodeKind::ContextDependent
            )
        });
    }
    if filter.local_only || filter.cycles_only {
        selected.retain(|node| node.kind() == DependencyNodeKind::LocalModule);
    }
    let relations = allowed_relations
        .into_iter()
        .filter(|relation| {
            selected.contains(&relation.source)
                && selected.contains(&relation.target)
                && (!filter.cycles_only || relation.kind == DependencyRelationKind::Exact)
        })
        .collect::<Vec<_>>();
    let metrics = analysis
        .metrics
        .iter()
        .map(|metric| (metric.node.clone(), metric))
        .collect::<BTreeMap<_, _>>();
    let cycle_numbers = analysis
        .cycles
        .iter()
        .enumerate()
        .flat_map(|(index, component)| {
            component
                .members
                .iter()
                .cloned()
                .map(move |node| (node, index + 1))
        })
        .collect::<BTreeMap<_, _>>();
    let nodes = analysis
        .nodes
        .iter()
        .filter(|node| selected.contains(*node))
        .map(|node| {
            let metric = metrics[node];
            DependencyGraphViewNode {
                id: full_ids[node].clone(),
                node: node.clone(),
                fan_in: metric.fan_in,
                fan_out: metric.fan_out,
                cyclic_component: cycle_numbers.get(node).copied(),
            }
        })
        .collect::<Vec<_>>();
    let strongly_connected_components = analysis
        .strongly_connected_components
        .iter()
        .filter(|component| component.members.iter().all(|node| selected.contains(node)))
        .cloned()
        .collect();
    Ok(DependencyGraphView {
        filter: filter.clone(),
        nodes,
        relations,
        strongly_connected_components,
    })
}

fn traverse(
    seeds: &BTreeSet<DependencyNode>,
    relations: &[DependencyRelation],
    direction: DependencyDirection,
    depth: usize,
) -> BTreeSet<DependencyNode> {
    let mut selected = seeds.clone();
    let mut queue = seeds
        .iter()
        .cloned()
        .map(|node| (node, 0_usize))
        .collect::<VecDeque<_>>();
    while let Some((node, distance)) = queue.pop_front() {
        if distance >= depth {
            continue;
        }
        for relation in relations {
            let neighbor = if matches!(
                direction,
                DependencyDirection::Dependencies | DependencyDirection::Both
            ) && relation.source == node
            {
                Some(&relation.target)
            } else if matches!(
                direction,
                DependencyDirection::Dependents | DependencyDirection::Both
            ) && relation.target == node
            {
                Some(&relation.source)
            } else {
                None
            };
            if let Some(neighbor) = neighbor {
                if selected.insert(neighbor.clone()) {
                    queue.push_back((neighbor.clone(), distance + 1));
                }
            }
        }
    }
    selected
}

fn complete_selected_cycles(selected: &mut BTreeSet<DependencyNode>, cycles: &[DependencyScc]) {
    for component in cycles {
        if component.members.iter().any(|node| selected.contains(node)) {
            selected.extend(component.members.iter().cloned());
        }
    }
}

fn suggestions(requested: &str, modules: &[(String, DependencyNode)]) -> Vec<String> {
    let mut ranked = modules
        .iter()
        .map(|(name, _)| (edit_distance(requested, name), name))
        .collect::<Vec<_>>();
    ranked.sort();
    ranked
        .into_iter()
        .take(3)
        .map(|(_, name)| name.clone())
        .collect()
}

fn edit_distance(left: &str, right: &str) -> usize {
    let mut previous = (0..=right.chars().count()).collect::<Vec<_>>();
    for (left_index, left_char) in left.chars().enumerate() {
        let mut current = vec![left_index + 1];
        for (right_index, right_char) in right.chars().enumerate() {
            current.push(
                (previous[right_index + 1] + 1)
                    .min(current[right_index] + 1)
                    .min(previous[right_index] + usize::from(left_char != right_char)),
            );
        }
        previous = current;
    }
    previous[right.chars().count()]
}
