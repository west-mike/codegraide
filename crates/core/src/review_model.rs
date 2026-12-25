//! Review/policy data and pure value helpers, independent of loading and evaluation.
use crate::analyzer::SymbolKind;
use crate::source_model::SourceSpan;
use std::path::PathBuf;

pub const REVIEW_POLICY_VERSION: &str = "0.2.0";
pub const REVIEW_POLICY_DEFINITION_VERSION: &str = "review-policy-v3";

#[derive(Debug, Clone, Default)]
pub struct ReviewOptions {
    pub policy_path: Option<PathBuf>,
    pub complexity_review_at: Option<u64>,
    pub complexity_block_at: Option<u64>,
    pub no_complexity_block: bool,
    pub documentation_review_below: Option<u8>,
}

#[derive(Debug, Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum RiskLevel {
    Low,
    Moderate,
    High,
    Critical,
    Unknown,
}

impl RiskLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Moderate => "moderate",
            Self::High => "high",
            Self::Critical => "critical",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum RequiredAction {
    None,
    HumanReview,
    Block,
}

impl RequiredAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::HumanReview => "human-review",
            Self::Block => "block",
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum ReviewStatus {
    Pass,
    HumanReviewRequired,
    Blocked,
}

impl ReviewStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::HumanReviewRequired => "human-review-required",
            Self::Blocked => "blocked",
        }
    }
}

pub fn review_status_code(status: ReviewStatus) -> u8 {
    match status {
        ReviewStatus::Pass => 0,
        ReviewStatus::HumanReviewRequired => 2,
        ReviewStatus::Blocked => 3,
    }
}

#[derive(Debug, Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub struct RiskBands {
    pub moderate_at: u64,
    pub high_at: u64,
    pub critical_at: u64,
}

impl Default for RiskBands {
    fn default() -> Self {
        Self {
            moderate_at: 6,
            high_at: 11,
            critical_at: 21,
        }
    }
}

impl RiskBands {
    pub(crate) fn for_score(self, score: u64) -> RiskLevel {
        if score >= self.critical_at {
            RiskLevel::Critical
        } else if score >= self.high_at {
            RiskLevel::High
        } else if score >= self.moderate_at {
            RiskLevel::Moderate
        } else {
            RiskLevel::Low
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ReviewException {
    pub symbol_id: String,
    pub reason: String,
    pub approved_max: Option<u64>,
    pub unbounded: bool,
}

impl ReviewException {
    pub(crate) fn acknowledges(&self, score: u64) -> bool {
        self.unbounded || self.approved_max.is_some_and(|limit| score <= limit)
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ReviewPolicy {
    pub definition_version: &'static str,
    pub sources: Vec<String>,
    pub risk_bands: RiskBands,
    pub complexity_review_at: u64,
    pub complexity_block_at: Option<u64>,
    pub documentation_review_below: Option<u8>,
    pub exceptions: Vec<ReviewException>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ReviewCoverage {
    pub selected_language_files: usize,
    pub unsupported_selected_files: usize,
    pub analyzed_files: usize,
    pub successful_files: usize,
    pub partial_files: usize,
    pub failed_files: usize,
    pub eligible_callables: usize,
    pub measured_callables: usize,
    pub unavailable_callables: usize,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ReviewRankingEntry {
    pub rank: usize,
    pub path: PathBuf,
    pub symbol_id: String,
    pub qualified_name: String,
    pub kind: SymbolKind,
    pub language: String,
    pub metric_id: String,
    pub metric_definition_version: String,
    pub span: SourceSpan,
    pub score: u64,
    pub risk: RiskLevel,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ReviewFinding {
    pub rule_id: String,
    pub risk: RiskLevel,
    pub required_action: RequiredAction,
    pub path: Option<PathBuf>,
    pub symbol_id: Option<String>,
    pub qualified_name: Option<String>,
    pub language: Option<String>,
    pub metric_id: Option<String>,
    pub metric_definition_version: Option<String>,
    pub span: Option<SourceSpan>,
    pub observed_value: Option<u64>,
    pub threshold: Option<u64>,
    pub unit: Option<&'static str>,
    pub acknowledged: bool,
    pub message: String,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ReviewEvaluation {
    pub status: ReviewStatus,
    pub policy: ReviewPolicy,
    pub coverage: ReviewCoverage,
    pub rankings: Vec<ReviewRankingEntry>,
    pub findings: Vec<ReviewFinding>,
}
