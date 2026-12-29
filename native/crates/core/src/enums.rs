//! Every fixed list of values the database and the model replies use.
//! The text of each value is the one stored in PostgreSQL.

use crate::values::text_enum;

text_enum!(AttemptReason {
    Original = "original",
    IntentionalRerun = "intentional_rerun",
    Retry = "retry",
    Recovery = "recovery",
});
text_enum!(ClaimFamily {
    OfficialEvent = "official_event",
    MacroPolicy = "macro_policy",
    LegalCase = "legal_case",
    NarrativeManual = "narrative_manual",
    GenericManual = "generic_manual",
});
text_enum!(ClaimType {
    Fact = "fact",
    Forecast = "forecast",
    Opinion = "opinion",
    RuleNote = "rule_note",
    SocialSignal = "social_signal",
});
text_enum!(ConfidenceLabel {
    High = "high",
    Medium = "medium",
    Low = "low",
});
text_enum!(ConsensusLabel {
    Bullish = "bullish",
    Bearish = "bearish",
    Mixed = "mixed",
    Unclear = "unclear",
});
text_enum!(ConsensusStrength {
    Weak = "weak",
    Medium = "medium",
    Strong = "strong",
});
text_enum!(Directness {
    Direct = "direct",
    Indirect = "indirect",
    Background = "background",
});
text_enum!(EvidenceRole {
    Outcome = "outcome",
    DirectSupport = "direct_support",
    DirectContradiction = "direct_contradiction",
    Procedural = "procedural",
    Background = "background",
    Commentary = "commentary",
    Timing = "timing",
    Sentiment = "sentiment",
});
text_enum!(ExecutionResultMode {
    Model = "model",
    DeterministicFallback = "deterministic_fallback",
    Skipped = "skipped",
    Failed = "failed",
});
text_enum!(InputType {
    MarketUrl = "market_url",
    MarketId = "market_id",
    CustomClaim = "custom_claim",
});
text_enum!(JournalEventType {
    Before = "before",
    After = "after",
});
text_enum!(Mode {
    Auto = "auto",
    Manual = "manual",
});
text_enum!(NarrativePhase {
    Fresh = "fresh",
    Emerging = "emerging",
    Crowded = "crowded",
    PricedIn = "priced_in",
});
text_enum!(PricedInRiskLabel {
    Low = "low",
    Medium = "medium",
    High = "high",
});
text_enum!(QualitativeLabel {
    LeansYes = "leans_yes",
    LeansNo = "leans_no",
    Mixed = "mixed",
    InsufficientBasis = "insufficient_basis",
});
text_enum!(RecommendationLabel {
    LeanYes = "lean_yes",
    LeanNo = "lean_no",
    NoEdge = "no_edge",
    NeedsMoreResearch = "needs_more_research",
    AnalysisOnly = "analysis_only",
});
text_enum!(RequestStatus {
    Queued = "queued",
    Running = "running",
    Complete = "complete",
    Failed = "failed",
});
text_enum!(ReviewDecision {
    Approve = "approve",
    Reject = "reject",
    Watch = "watch",
    Rerun = "rerun",
});
text_enum!(RunQuality {
    Unknown = "unknown",
    Clean = "clean",
    Warning = "warning",
    Invalid = "invalid",
});
text_enum!(SnapshotType {
    T0 = "t0",
    Hour1 = "1h",
    Hour24 = "24h",
    Hour72 = "72h",
    Resolved = "resolved",
});
text_enum!(SourceKind {
    Official = "official",
    News = "news",
    PremiumNews = "premium_news",
    LiveSocial = "live_social",
    ManualSocial = "manual_social",
    ManualInput = "manual_input",
});
text_enum!(SourceTier {
    OfficialPrimary = "official_primary",
    OfficialStatement = "official_statement",
    ExpertAnalysis = "expert_analysis",
    PremiumNews = "premium_news",
    ReputableNews = "reputable_news",
    OfficialSocial = "official_social",
    HighTrustSocial = "high_trust_social",
    ReporterSocial = "reporter_social",
    GenericSocial = "generic_social",
});
text_enum!(Stance {
    Yes = "yes",
    No = "no",
    Neutral = "neutral",
});
text_enum!(Strength {
    Strong = "strong",
    Medium = "medium",
    Weak = "weak",
});
text_enum!(TemplateKey {
    OfficialEvent = "official_event",
    MacroPolicy = "macro_policy",
    LegalCase = "legal_case",
    NarrativeManual = "narrative_manual",
    GenericManual = "generic_manual",
});
text_enum!(VerifierStatus {
    Supported = "supported",
    Ambiguous = "ambiguous",
    Rejected = "rejected",
});
