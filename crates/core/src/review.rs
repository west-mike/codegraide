use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::PathBuf;

use serde::Deserialize;

use crate::analysis_model::AnalyzerRun;
use crate::analyzer::{FileAnalysisStatus, MeasurementConcept, SymbolKind};
use crate::classification::detect_language;
use crate::documentation_model::DocumentationCoverage;

pub use crate::review_model::{
    REVIEW_POLICY_DEFINITION_VERSION, REVIEW_POLICY_VERSION, RequiredAction, ReviewCoverage,
    ReviewEvaluation, ReviewException, ReviewFinding, ReviewOptions, ReviewPolicy,
    ReviewRankingEntry, ReviewStatus, RiskBands, RiskLevel, review_status_code,
};

impl ReviewPolicy {
    pub fn resolve(options: &ReviewOptions) -> Result<Self, ReviewPolicyError> {
        let mut policy = Self {
            definition_version: REVIEW_POLICY_DEFINITION_VERSION,
            sources: vec!["built-in".to_owned()],
            risk_bands: RiskBands::default(),
            complexity_review_at: 11,
            complexity_block_at: None,
            documentation_review_below: None,
            exceptions: Vec::new(),
        };

        if let Some(path) = &options.policy_path {
            let contents = fs::read_to_string(path).map_err(|source| ReviewPolicyError::Io {
                path: path.clone(),
                source,
            })?;
            let raw = serde_json::from_str::<RawPolicy>(&contents).map_err(|source| {
                ReviewPolicyError::Invalid {
                    path: Some(path.clone()),
                    message: source.to_string(),
                }
            })?;
            if !matches!(raw.policy_version.as_str(), "0.1.0" | REVIEW_POLICY_VERSION) {
                return Err(ReviewPolicyError::Invalid {
                    path: Some(path.clone()),
                    message: format!(
                        "unsupported policy_version {}; expected 0.1.0 or {}",
                        raw.policy_version, REVIEW_POLICY_VERSION
                    ),
                });
            }
            if raw.policy_version == "0.1.0"
                && raw.documentation_coverage.human_review_below.is_some()
            {
                return Err(ReviewPolicyError::Invalid {
                    path: Some(path.clone()),
                    message: "documentation_coverage requires policy_version 0.2.0".to_owned(),
                });
            }
            if let Some(value) = raw.cyclomatic_complexity.human_review_at {
                policy.complexity_review_at = value;
            }
            if raw.cyclomatic_complexity.block_at.is_some() {
                policy.complexity_block_at = raw.cyclomatic_complexity.block_at;
            }
            if let Some(bands) = raw.cyclomatic_complexity.risk_bands {
                policy.risk_bands = RiskBands {
                    moderate_at: bands.moderate_at.unwrap_or(policy.risk_bands.moderate_at),
                    high_at: bands.high_at.unwrap_or(policy.risk_bands.high_at),
                    critical_at: bands.critical_at.unwrap_or(policy.risk_bands.critical_at),
                };
            }
            policy.exceptions = raw
                .cyclomatic_complexity
                .exceptions
                .into_iter()
                .map(ReviewException::try_from)
                .collect::<Result<Vec<_>, _>>()?;
            policy.documentation_review_below = raw.documentation_coverage.human_review_below;
            policy.sources.push("policy-file".to_owned());
        }

        if let Some(value) = options.complexity_review_at {
            policy.complexity_review_at = value;
            policy.sources.push("cli".to_owned());
        }
        if options.complexity_block_at.is_some() {
            policy.complexity_block_at = options.complexity_block_at;
            if !policy.sources.iter().any(|source| source == "cli") {
                policy.sources.push("cli".to_owned());
            }
        }
        if options.no_complexity_block {
            if options.complexity_block_at.is_some() {
                return Err(ReviewPolicyError::Invalid {
                    path: None,
                    message: "--no-complexity-block cannot be combined with --complexity-block-at"
                        .to_owned(),
                });
            }
            policy.complexity_block_at = None;
            if !policy.sources.iter().any(|source| source == "cli") {
                policy.sources.push("cli".to_owned());
            }
        }
        if options.documentation_review_below.is_some() {
            policy.documentation_review_below = options.documentation_review_below;
            if !policy.sources.iter().any(|source| source == "cli") {
                policy.sources.push("cli".to_owned());
            }
        }
        let mut unique_sources = Vec::with_capacity(policy.sources.len());
        for source in policy.sources {
            if !unique_sources.iter().any(|known| known == &source) {
                unique_sources.push(source);
            }
        }
        policy.sources = unique_sources;
        policy.validate().map(|()| policy)
    }

    fn validate(&self) -> Result<(), ReviewPolicyError> {
        if self.complexity_review_at == 0 {
            return Err(ReviewPolicyError::Invalid {
                path: None,
                message: "complexity review threshold must be at least 1".to_owned(),
            });
        }
        if self
            .complexity_block_at
            .is_some_and(|threshold| threshold < self.complexity_review_at)
        {
            return Err(ReviewPolicyError::Invalid {
                path: None,
                message: "complexity block threshold cannot be below the review threshold"
                    .to_owned(),
            });
        }
        if self.risk_bands.moderate_at < 2
            || self.risk_bands.moderate_at >= self.risk_bands.high_at
            || self.risk_bands.high_at >= self.risk_bands.critical_at
        {
            return Err(ReviewPolicyError::Invalid {
                path: None,
                message: "risk bands must be strictly increasing and start at 2 or above"
                    .to_owned(),
            });
        }
        if self
            .documentation_review_below
            .is_some_and(|threshold| !(1..=100).contains(&threshold))
        {
            return Err(ReviewPolicyError::Invalid {
                path: None,
                message: "documentation review threshold must be between 1 and 100".to_owned(),
            });
        }
        Ok(())
    }

    fn complexity_decision(&self, policy_id: &str, score: u64) -> Option<ComplexityDecision> {
        if score < self.complexity_review_at {
            return None;
        }
        let exception = self.exception_for(policy_id);
        let acknowledged = exception.is_some_and(|exception| exception.acknowledges(score));
        let required_action = if acknowledged {
            RequiredAction::None
        } else if self
            .complexity_block_at
            .is_some_and(|threshold| score >= threshold)
        {
            RequiredAction::Block
        } else {
            RequiredAction::HumanReview
        };
        let message = match exception {
            Some(exception) if acknowledged => format!(
                "cyclomatic complexity {score} is acknowledged by policy: {}",
                exception.reason
            ),
            Some(exception) => format!(
                "cyclomatic complexity {score} exceeds the approved exception for {}",
                exception.reason
            ),
            None => format!(
                "cyclomatic complexity {score} meets or exceeds the review threshold {}",
                self.complexity_review_at
            ),
        };
        Some(ComplexityDecision {
            required_action,
            acknowledged,
            message,
            threshold: match required_action {
                RequiredAction::Block => self
                    .complexity_block_at
                    .unwrap_or(self.complexity_review_at),
                _ => self.complexity_review_at,
            },
        })
    }

    fn exception_for(&self, symbol_id: &str) -> Option<&ReviewException> {
        self.exceptions
            .iter()
            .find(|exception| exception.symbol_id == symbol_id)
    }
}

#[derive(Debug)]
pub enum ReviewPolicyError {
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    Invalid {
        path: Option<PathBuf>,
        message: String,
    },
}

impl fmt::Display for ReviewPolicyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => {
                write!(formatter, "cannot read policy {}: {source}", path.display())
            }
            Self::Invalid {
                path: Some(path),
                message,
            } => write!(formatter, "invalid policy {}: {message}", path.display()),
            Self::Invalid {
                path: None,
                message,
            } => write!(formatter, "invalid review policy: {message}"),
        }
    }
}

impl std::error::Error for ReviewPolicyError {}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPolicy {
    policy_version: String,
    #[serde(default)]
    cyclomatic_complexity: RawComplexityPolicy,
    #[serde(default)]
    documentation_coverage: RawDocumentationPolicy,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawDocumentationPolicy {
    human_review_below: Option<u8>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawComplexityPolicy {
    human_review_at: Option<u64>,
    block_at: Option<u64>,
    risk_bands: Option<RawRiskBands>,
    exceptions: Vec<RawException>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawRiskBands {
    moderate_at: Option<u64>,
    high_at: Option<u64>,
    critical_at: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawException {
    symbol_id: String,
    reason: String,
    approved_max: Option<u64>,
    unbounded: Option<bool>,
}

impl TryFrom<RawException> for ReviewException {
    type Error = ReviewPolicyError;

    fn try_from(value: RawException) -> Result<Self, Self::Error> {
        let unbounded = value.unbounded.unwrap_or(false);
        if value.symbol_id.is_empty() || value.reason.trim().is_empty() {
            return Err(ReviewPolicyError::Invalid {
                path: None,
                message: "review exceptions require a symbol_id and nonblank reason".to_owned(),
            });
        }
        if value.approved_max.is_some() == unbounded {
            return Err(ReviewPolicyError::Invalid {
                path: None,
                message: format!(
                    "exception for {} must specify exactly one of approved_max or unbounded=true",
                    value.symbol_id
                ),
            });
        }
        if value.approved_max == Some(0) {
            return Err(ReviewPolicyError::Invalid {
                path: None,
                message: "approved_max must be at least 1".to_owned(),
            });
        }
        Ok(Self {
            symbol_id: value.symbol_id,
            reason: value.reason,
            approved_max: value.approved_max,
            unbounded,
        })
    }
}

fn evaluate_documentation_policy(
    documentation: &DocumentationCoverage,
    policy: &ReviewPolicy,
    findings: &mut Vec<ReviewFinding>,
) {
    let documentation_metric = documentation
        .definition
        .map_or("documentation-coverage", |definition| definition.metric_id);
    let documentation_name = documentation
        .definition
        .map_or("Documentation coverage", |definition| {
            definition.display_name
        });
    if let Some(threshold) = policy.documentation_review_below {
        match documentation.threshold_is_met(threshold) {
            Some(true) => {}
            Some(false) => {
                let basis_points = documentation
                    .counts
                    .coverage_basis_points()
                    .expect("measured documentation coverage has a percentage");
                findings.push(ReviewFinding {
                    rule_id: format!("{documentation_metric}-below-threshold"),
                    risk: RiskLevel::Unknown,
                    required_action: RequiredAction::HumanReview,
                    path: None,
                    symbol_id: None,
                    qualified_name: None,
                    language: documentation.language.as_ref().map(|language| language.as_str().to_owned()),
                    metric_id: Some(documentation_metric.to_owned()),
                    metric_definition_version: Some(
                        documentation.definition_version.to_owned(),
                    ),
                    span: None,
                    observed_value: Some(u64::from(basis_points)),
                    threshold: Some(u64::from(threshold) * 100),
                    unit: Some("basis-points"),
                    acknowledged: false,
                    message: format!(
                        "{documentation_name} is {}.{:02}% ({}/{}) and is below the {}% review threshold",
                        basis_points / 100,
                        basis_points % 100,
                        documentation.counts.documented,
                        documentation.counts.measured(),
                        threshold
                    ),
                });
            }
            None => findings.push(ReviewFinding {
                rule_id: format!("{documentation_metric}-unavailable"),
                risk: RiskLevel::Unknown,
                required_action: RequiredAction::HumanReview,
                path: None,
                symbol_id: None,
                qualified_name: None,
                language: documentation.language.as_ref().map(|language| language.as_str().to_owned()),
                metric_id: Some(documentation_metric.to_owned()),
                metric_definition_version: Some(
                    documentation.definition_version.to_owned(),
                ),
                span: None,
                observed_value: documentation
                    .counts
                    .coverage_basis_points()
                    .map(u64::from),
                threshold: Some(u64::from(threshold) * 100),
                unit: Some("basis-points"),
                acknowledged: false,
                message: format!(
                    "{documentation_name} cannot be evaluated against the {threshold}% review threshold because analysis is {}",
                    documentation.status.as_str()
                ),
            }),
        }
    }
}

/// A policy decision contains no file, symbol, parser, or language evidence.
struct ComplexityDecision {
    required_action: RequiredAction,
    acknowledged: bool,
    message: String,
    threshold: u64,
}

pub fn evaluate_review(
    selected_files: &[PathBuf],
    analyzers: &[AnalyzerRun],
    documentation: &DocumentationCoverage,
    policy: ReviewPolicy,
) -> ReviewEvaluation {
    let analyzed_paths = analyzers
        .iter()
        .flat_map(|run| &run.files)
        .map(|file| &file.path)
        .collect::<BTreeSet<_>>();
    let selected_language_files = selected_files
        .iter()
        .filter(|path| analyzed_paths.contains(path) || detect_language(path).is_some())
        .count();
    let unsupported_selected_files = selected_files
        .iter()
        .filter(|path| !analyzed_paths.contains(path) && detect_language(path).is_some())
        .count();

    let mut coverage = ReviewCoverage {
        selected_language_files,
        unsupported_selected_files,
        analyzed_files: 0,
        successful_files: 0,
        partial_files: 0,
        failed_files: 0,
        eligible_callables: 0,
        measured_callables: 0,
        unavailable_callables: 0,
    };
    let mut policy_ids = BTreeSet::new();
    let mut rankings = Vec::new();
    let mut findings = Vec::new();

    for run in analyzers {
        let complexity_definition =
            run.descriptor.measurements.iter().find(|measurement| {
                measurement.concept == MeasurementConcept::CyclomaticComplexity
            });
        for file in &run.files {
            coverage.analyzed_files += 1;
            match file.status {
                FileAnalysisStatus::Successful => coverage.successful_files += 1,
                FileAnalysisStatus::Partial => coverage.partial_files += 1,
                FileAnalysisStatus::Failed => coverage.failed_files += 1,
            }
            if file.status != FileAnalysisStatus::Successful || complexity_definition.is_none() {
                findings.push(ReviewFinding {
                    rule_id: "analysis-incomplete".to_owned(),
                    risk: RiskLevel::Unknown,
                    required_action: RequiredAction::HumanReview,
                    path: Some(file.path.clone()),
                    symbol_id: None,
                    qualified_name: None,
                    language: Some(run.descriptor.language.as_str().to_owned()),
                    metric_id: complexity_definition.map(|metric| metric.id.clone()),
                    metric_definition_version: complexity_definition
                        .map(|metric| metric.definition_version.clone()),
                    span: None,
                    observed_value: None,
                    threshold: None,
                    unit: None,
                    acknowledged: false,
                    message: format!(
                        "analysis is {} for {}; complexity evidence is incomplete",
                        file.status.as_str(),
                        file.path.display()
                    ),
                });
            }
            let Some(complexity_definition) = complexity_definition else {
                let count = file
                    .facts
                    .symbols
                    .iter()
                    .filter(|symbol| symbol.kind.is_callable())
                    .count();
                coverage.eligible_callables += count;
                coverage.unavailable_callables += count;
                continue;
            };
            let mut occurrences = BTreeMap::new();
            for symbol in &file.facts.symbols {
                if !matches!(
                    symbol.kind,
                    SymbolKind::Function | SymbolKind::Method | SymbolKind::Lambda
                ) {
                    continue;
                }
                let occurrence = occurrences
                    .entry((symbol.kind, &symbol.qualified_name))
                    .or_insert(0usize);
                *occurrence += 1;
                // Length-prefixed components avoid delimiter collisions. Locations are
                // evidence, not identity: edits above a named function retain approval.
                let parts = [
                    run.descriptor.language.as_str().to_owned(),
                    crate::paths::json_path(&file.path),
                    symbol.kind.as_str().to_owned(),
                    symbol.qualified_name.clone(),
                    occurrence.to_string(),
                ];
                let policy_id = format!(
                    "policy-v1:{}",
                    parts
                        .iter()
                        .map(|part| format!("{}:{part}", part.len()))
                        .collect::<String>()
                );
                policy_ids.insert(policy_id.clone());
                coverage.eligible_callables += 1;
                let score = symbol
                    .measurements
                    .iter()
                    .find(|measurement| {
                        measurement.id == complexity_definition.id
                            && measurement.definition_version
                                == complexity_definition.definition_version
                    })
                    .and_then(|measurement| measurement.value);
                let Some(score) = score else {
                    coverage.unavailable_callables += 1;
                    findings.push(ReviewFinding {
                        rule_id: "complexity-unavailable".to_owned(),
                        risk: RiskLevel::Unknown,
                        required_action: RequiredAction::HumanReview,
                        path: Some(file.path.clone()),
                        symbol_id: Some(policy_id.clone()),
                        qualified_name: Some(symbol.qualified_name.clone()),
                        language: Some(run.descriptor.language.as_str().to_owned()),
                        metric_id: Some(complexity_definition.id.clone()),
                        metric_definition_version: Some(
                            complexity_definition.definition_version.clone(),
                        ),
                        span: Some(symbol.span),
                        observed_value: None,
                        threshold: None,
                        unit: Some("score"),
                        acknowledged: false,
                        message: "cyclomatic complexity is unavailable for this callable"
                            .to_owned(),
                    });
                    continue;
                };
                coverage.measured_callables += 1;
                rankings.push(ReviewRankingEntry {
                    rank: 0,
                    path: file.path.clone(),
                    symbol_id: policy_id.clone(),
                    qualified_name: symbol.qualified_name.clone(),
                    kind: symbol.kind,
                    language: run.descriptor.language.as_str().to_owned(),
                    metric_id: complexity_definition.id.clone(),
                    metric_definition_version: complexity_definition.definition_version.clone(),
                    span: symbol.span,
                    score,
                    risk: policy.risk_bands.for_score(score),
                });
                let Some(decision) = policy.complexity_decision(&policy_id, score) else {
                    continue;
                };
                findings.push(ReviewFinding {
                    rule_id: "cyclomatic-complexity-threshold".to_owned(),
                    risk: policy.risk_bands.for_score(score),
                    required_action: decision.required_action,
                    path: Some(file.path.clone()),
                    symbol_id: Some(policy_id.clone()),
                    qualified_name: Some(symbol.qualified_name.clone()),
                    language: Some(run.descriptor.language.as_str().to_owned()),
                    metric_id: Some(complexity_definition.id.clone()),
                    metric_definition_version: Some(
                        complexity_definition.definition_version.clone(),
                    ),
                    span: Some(symbol.span),
                    observed_value: Some(score),
                    threshold: Some(decision.threshold),
                    unit: Some("score"),
                    acknowledged: decision.acknowledged,
                    message: decision.message,
                });
            }
        }
    }

    for exception in &policy.exceptions {
        if !policy_ids.contains(&exception.symbol_id) {
            findings.push(ReviewFinding {
                rule_id: "unmatched-review-exception".into(), risk: RiskLevel::Unknown,
                required_action: RequiredAction::HumanReview, path: None,
                symbol_id: Some(exception.symbol_id.clone()), qualified_name: None,
                language: None, metric_id: None, metric_definition_version: None,
                span: None, observed_value: None, threshold: None, unit: None,
                acknowledged: false,
                message: "Exception does not match a selected repository-qualified policy identity; migrate legacy IDs using review rankings".into(),
            });
        }
    }

    if selected_language_files == 0 {
        findings.push(ReviewFinding {
            rule_id: "analysis-incomplete".to_owned(),
            risk: RiskLevel::Unknown,
            required_action: RequiredAction::HumanReview,
            path: None,
            symbol_id: None,
            qualified_name: None,
            language: None,
            metric_id: None,
            metric_definition_version: None,
            span: None,
            observed_value: None,
            threshold: None,
            unit: None,
            acknowledged: false,
            message: "no recognized source files were selected for review".to_owned(),
        });
    } else if unsupported_selected_files > 0 {
        findings.push(ReviewFinding {
            rule_id: "analysis-incomplete".to_owned(),
            risk: RiskLevel::Unknown,
            required_action: RequiredAction::HumanReview,
            path: None,
            symbol_id: None,
            qualified_name: None,
            language: None,
            metric_id: None,
            metric_definition_version: None,
            span: None,
            observed_value: None,
            threshold: None,
            unit: None,
            acknowledged: false,
            message: format!(
                "{} selected source file(s) have no registered analyzer",
                unsupported_selected_files
            ),
        });
    }

    evaluate_documentation_policy(documentation, &policy, &mut findings);

    rankings.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.path.cmp(&right.path))
            .then_with(|| left.span.start_byte.cmp(&right.span.start_byte))
            .then_with(|| left.symbol_id.cmp(&right.symbol_id))
    });
    for (index, ranking) in rankings.iter_mut().enumerate() {
        ranking.rank = index + 1;
    }
    findings.sort_by(|left, right| {
        right
            .required_action
            .cmp(&left.required_action)
            .then_with(|| right.risk.cmp(&left.risk))
            .then_with(|| left.path.cmp(&right.path))
            .then_with(|| left.symbol_id.cmp(&right.symbol_id))
            .then_with(|| left.rule_id.cmp(&right.rule_id))
    });
    let status = if findings
        .iter()
        .any(|finding| finding.required_action == RequiredAction::Block)
    {
        ReviewStatus::Blocked
    } else if findings
        .iter()
        .any(|finding| finding.required_action == RequiredAction::HumanReview)
    {
        ReviewStatus::HumanReviewRequired
    } else {
        ReviewStatus::Pass
    };

    ReviewEvaluation {
        status,
        policy,
        coverage,
        rankings,
        findings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complexity_decisions_preserve_threshold_and_exception_boundaries() {
        let mut policy = ReviewPolicy::resolve(&ReviewOptions {
            complexity_review_at: Some(11),
            complexity_block_at: Some(21),
            ..ReviewOptions::default()
        })
        .unwrap();
        policy.exceptions = vec![
            ReviewException {
                symbol_id: "bounded".into(),
                reason: "approved".into(),
                approved_max: Some(21),
                unbounded: false,
            },
            ReviewException {
                symbol_id: "unbounded".into(),
                reason: "approved".into(),
                approved_max: None,
                unbounded: true,
            },
        ];
        for (id, score, expected) in [
            ("ordinary", 10, None),
            (
                "ordinary",
                11,
                Some((RequiredAction::HumanReview, false, 11)),
            ),
            (
                "ordinary",
                20,
                Some((RequiredAction::HumanReview, false, 11)),
            ),
            ("ordinary", 21, Some((RequiredAction::Block, false, 21))),
            ("bounded", 10, None),
            ("bounded", 21, Some((RequiredAction::None, true, 11))),
            ("bounded", 22, Some((RequiredAction::Block, false, 21))),
            (
                "unbounded",
                u64::MAX,
                Some((RequiredAction::None, true, 11)),
            ),
        ] {
            let actual = policy.complexity_decision(id, score);
            assert_eq!(
                actual.map(|decision| (
                    decision.required_action,
                    decision.acknowledged,
                    decision.threshold
                )),
                expected,
                "{id} at {score}"
            );
        }
        policy.complexity_block_at = None;
        let decision = policy.complexity_decision("bounded", 22).unwrap();
        assert_eq!(decision.required_action, RequiredAction::HumanReview);
        assert_eq!(decision.threshold, 11);
        assert!(!decision.acknowledged);
        assert_eq!(
            decision.message,
            "cyclomatic complexity 22 exceeds the approved exception for approved"
        );
    }
}
