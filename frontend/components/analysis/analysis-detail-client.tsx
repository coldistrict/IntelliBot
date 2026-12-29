"use client";

import Link from "next/link";
import { useEffect, useMemo, useState } from "react";

import {
  SocialIntelSummary,
  Passage,
  PresentationArtifactStatus,
  PresentationEvidenceItem,
  ResearchEdgeSignal,
  Source,
  JournalEvent,
  fetchJournal,
  saveAfterJournal,
  saveBeforeJournal,
} from "@/lib/api";
import { marketPath } from "@/lib/routes";
import { AnalysisAuditDrawer } from "@/components/analysis/analysis-audit-drawer";
import { useAnalysisDetail } from "@/components/analysis/use-analysis-detail";
import { Badge } from "@/components/ui/badge";
import { DataState } from "@/components/ui/data-state";
import { Panel } from "@/components/ui/panel";
import { ResearchEdgeSignalCard } from "@/components/markets/research-edge-signal";
import { cn } from "@/lib/utils";
import { compactCurrency } from "@/components/markets/market-format";

type AnalysisDetailClientProps = {
  analysisId: string;
};

type AuditFocus = {
  section?: "scoring" | "uncertainty" | "recommendation" | "grounding" | "factors";
  factorId?: number | null;
  passageId?: number | null;
};

const detailNavItems = [
  { id: "analysis-summary", label: "Summary" },
  { id: "analysis-memo", label: "Memo" },
  { id: "analysis-social", label: "Social" },
  { id: "analysis-sources", label: "Sources" },
  { id: "analysis-status", label: "Status" },
  { id: "analysis-market", label: "Market" },
  { id: "analysis-rules", label: "Rules" },
];

function badgeVariant(label: string | null | undefined) {
  if (!label) {
    return "muted" as const;
  }
  if (
    label.includes("yes") ||
    label === "high" ||
    label === "complete" ||
    label === "supported" ||
    label === "bullish" ||
    label === "ready"
  ) {
    return "yes" as const;
  }
  if (label.includes("no") || label === "failed" || label === "rejected" || label === "bearish") {
    return "no" as const;
  }
  return "warning" as const;
}

function formatPercent(value: number | null | undefined) {
  if (value === null || value === undefined) {
    return "Pending";
  }
  const percentage = value * 100;
  const rounded = Math.round(percentage);
  if (Math.abs(percentage - rounded) >= 0.05) {
    return `${percentage.toFixed(1)}%`;
  }
  return `${rounded}%`;
}

function complementProbability(value: number | null | undefined) {
  if (value === null || value === undefined) {
    return null;
  }
  return Math.min(Math.max(1 - value, 0), 1);
}

function formatDate(value: string | null | undefined) {
  if (!value) {
    return "Unknown";
  }
  return new Date(value).toLocaleString();
}

function humanizeLabel(value: string | null | undefined) {
  if (!value) {
    return "Unavailable";
  }
  return value.replaceAll("_", " ");
}

function articleForPhrase(value: string) {
  return /^[aeiou]/i.test(value.trim()) ? "an" : "a";
}

function sentenceCaseLabel(value: string | null | undefined) {
  const humanized = humanizeLabel(value);
  if (!humanized) {
    return "Unavailable";
  }
  return humanized.charAt(0).toUpperCase() + humanized.slice(1);
}

function decisionHeadlineFromRead(
  pHat: number | null | undefined,
  qualitativeLabel: string | null | undefined,
) {
  if (pHat !== null && pHat !== undefined) {
    if (pHat > 0.5) {
      return "Most likely: YES";
    }
    if (pHat < 0.5) {
      return "Most likely: NO";
    }
    return "Near coin flip";
  }
  if (qualitativeLabel === "leans_yes") {
    return "Most likely: YES";
  }
  if (qualitativeLabel === "leans_no") {
    return "Most likely: NO";
  }
  if (qualitativeLabel === "mixed") {
    return "Near coin flip";
  }
  return "No directional read yet";
}

function formatCount(value: number, singular: string, plural = `${singular}s`) {
  return `${value} ${value === 1 ? singular : plural}`;
}

function formatEdgePoints(value: number) {
  const points = value * 100;
  const sign = points > 0 ? "+" : "";
  return `${sign}${points.toFixed(1)} pts`;
}

function edgeTone(value: number) {
  if (Math.abs(value) < 0.005) {
    return "text-ink/60";
  }
  return value > 0 ? "text-pine" : "text-ember";
}

function edgeNote(value: number) {
  if (Math.abs(value) < 0.005) {
    return "The desk read matches the market price — no edge either way.";
  }
  if (value > 0) {
    return "The desk sees YES as more likely than the market is pricing.";
  }
  return "The desk sees YES as less likely than the market is pricing.";
}

function formatElapsed(startedAt: string | null | undefined, completedAt?: string | null | undefined) {
  if (!startedAt) {
    return "Not started";
  }
  const start = new Date(startedAt).getTime();
  const end = completedAt ? new Date(completedAt).getTime() : Date.now();
  const totalSeconds = Math.max(0, Math.floor((end - start) / 1000));
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds % 60;
  return minutes ? `${minutes}m ${seconds}s` : `${seconds}s`;
}

function sourceMeta(source: Source, key: string): unknown {
  return source.metadata_json?.[key];
}

function sourceMetaString(source: Source, key: string): string | null {
  const value = sourceMeta(source, key);
  return typeof value === "string" && value.trim() ? value : null;
}

function sourceMetaNumber(source: Source, key: string): number | null {
  const value = sourceMeta(source, key);
  return typeof value === "number" ? value : null;
}

function normalizeSocialHandle(value: string | null): string | null {
  const normalized = value?.replace(/^@+/, "").trim();
  return normalized || null;
}

function scrollToDetailSection(id: string) {
  document.getElementById(id)?.scrollIntoView({ block: "start", behavior: "smooth" });
}

function SectionPlaceholder({ title, note }: { title: string; note: string }) {
  return (
    <article className="rounded-lg border border-dashed border-black/10 bg-white/60 p-4">
      <p className="text-sm font-semibold text-ink">{title}</p>
      <p className="mt-2 text-sm leading-6 text-ink/60">{note}</p>
      <div className="mt-4 space-y-2 animate-pulse">
        <div className="h-2.5 w-3/4 rounded-full bg-black/5" />
        <div className="h-2.5 w-5/6 rounded-full bg-black/5" />
        <div className="h-2.5 w-2/3 rounded-full bg-black/5" />
      </div>
    </article>
  );
}

function MemoEvidenceItem({
  item,
  onInspect,
}: {
  item: PresentationEvidenceItem;
  onInspect: () => void;
}) {
  return (
    <article className="border-b border-black/10 py-3 first:pt-0 last:border-b-0 last:pb-0">
      <div className="flex items-start justify-between gap-4">
        <div className="min-w-0">
          <p className="text-base font-semibold text-ink">{item.title}</p>
          {item.note ? <p className="mt-1 text-sm leading-6 text-ink/60">{item.note}</p> : null}
        </div>
        {item.factor_id ? (
          <button
            type="button"
            onClick={onInspect}
            className="quiet-action shrink-0"
          >
            Inspect
          </button>
        ) : null}
      </div>
    </article>
  );
}

function SocialTimelineCard({ source }: { source: Source }) {
  const displayName = sourceMetaString(source, "display_name") ?? source.title ?? "Trusted account";
  const trustReason = sourceMetaString(source, "trust_reason");
  const relevanceReason = sourceMetaString(source, "relevance_reason");
  const handle = normalizeSocialHandle(sourceMetaString(source, "handle"));
  const trustConfidence = sourceMetaNumber(source, "trust_confidence");

  return (
    <article className="border-b border-black/10 py-4 first:pt-0 last:border-b-0 last:pb-0">
      <div className="flex flex-wrap items-center gap-2">
        <Badge variant={badgeVariant(source.source_tier)}>{source.source_tier}</Badge>
        <span className="text-[10px] uppercase tracking-[0.16em] text-ink/40">
          {formatDate(source.published_at)}
        </span>
      </div>
      <p className="mt-2 text-base font-semibold text-ink">{displayName}</p>
      <p className="mt-1 text-sm leading-6 text-ink/70">{source.excerpt}</p>
      {trustReason ? (
        <p className="mt-2 text-sm leading-6 text-ink/60">
          <span className="font-semibold text-ink">Why trusted:</span> {trustReason}
        </p>
      ) : null}
      {relevanceReason ? (
        <p className="mt-2 text-sm leading-6 text-ink/60">
          <span className="font-semibold text-ink">Why relevant:</span> {relevanceReason}
        </p>
      ) : null}
      <div className="mt-2 flex flex-wrap items-center gap-3 text-sm text-ink/60">
        {handle ? <span>@{handle}</span> : null}
        {trustConfidence !== null ? <span>{Math.round(trustConfidence * 100)}% trust confidence</span> : null}
        {source.url ? (
          <Link
            href={source.url}
            target="_blank"
            rel="noopener noreferrer"
            className="font-medium text-pine"
          >
            Open post
          </Link>
        ) : null}
      </div>
    </article>
  );
}

function SocialConsensusSnapshot({ summary }: { summary: SocialIntelSummary }) {
  const consensusLabel = humanizeLabel(summary.consensus_label);
  const consensusStrength = humanizeLabel(summary.consensus_strength);
  const narrativePhase = humanizeLabel(summary.narrative_phase);
  const themes = summary.key_themes ?? [];
  const crowdTreatment =
    summary.broad_posts_sampled <= 0
      ? "No crowd signal"
      : summary.consensus_label === "bullish"
        ? "Capped YES nudge"
        : summary.consensus_label === "bearish"
          ? "Capped NO nudge"
          : "Uncertainty only";

  return (
    <article className="rounded-lg border border-black/10 bg-white/70 p-4">
      <p className="section-label">Broader X consensus</p>
      <p className="mt-3 text-xl font-semibold text-ink">
        {sentenceCaseLabel(consensusLabel)} with {consensusStrength} conviction
      </p>
      <p className="mt-2 max-w-4xl text-sm leading-6 text-ink/60">
        Broader X discussion currently reads as {consensusLabel} with {consensusStrength} conviction in{" "}
        {articleForPhrase(narrativePhase)}{" "}
        {narrativePhase} phase.
      </p>
      <p className="mt-3 max-w-4xl text-sm leading-6 text-ink/70">{summary.summary}</p>

      <div className="mt-5 grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
        <div className="border-l border-black/10 pl-3">
          <p className="section-label">Consensus</p>
          <p className="mt-2 text-sm font-semibold capitalize text-ink">{consensusLabel}</p>
        </div>
        <div className="border-l border-black/10 pl-3">
          <p className="section-label">Posts sampled</p>
          <p className="mt-2 text-sm font-semibold text-ink">
            {formatCount(summary.broad_posts_sampled, "post")}
          </p>
        </div>
        <div className="border-l border-black/10 pl-3">
          <p className="section-label">Trusted accounts retained</p>
          <p className="mt-2 text-sm font-semibold text-ink">
            {formatCount(summary.trusted_accounts_count, "account")}
          </p>
        </div>
        <div className="border-l border-black/10 pl-3">
          <p className="section-label">Crowd lane</p>
          <p className="mt-2 text-sm font-semibold text-ink">{crowdTreatment}</p>
        </div>
      </div>

      {themes.length ? (
        <div className="mt-5 space-y-3">
          <p className="section-label">Key themes</p>
          <div className="flex flex-wrap gap-2">
            {themes.map((theme) => (
              <Badge key={theme} variant="muted">
                {theme}
              </Badge>
            ))}
          </div>
        </div>
      ) : null}
    </article>
  );
}

function ArtifactRow({ artifact }: { artifact: PresentationArtifactStatus }) {
  return (
    <article className="border-b border-black/10 py-3 first:pt-0 last:border-b-0 last:pb-0">
      <div className="flex items-center justify-between gap-3">
        <p className="text-sm font-semibold text-ink">{artifact.label}</p>
        <Badge variant={badgeVariant(artifact.status)}>{artifact.status}</Badge>
      </div>
      <p className="mt-1 text-sm leading-6 text-ink/60">{artifact.note ?? "No stage note stored."}</p>
    </article>
  );
}

export function AnalysisDetailClient({ analysisId }: AnalysisDetailClientProps) {
  const { detail, error, isRerunning, handleRerun, refreshDetail } = useAnalysisDetail(analysisId);
  const [isAuditOpen, setIsAuditOpen] = useState(false);
  const [auditFocus, setAuditFocus] = useState<AuditFocus | null>(null);
  const [journalEvents, setJournalEvents] = useState<JournalEvent[]>([]);
  const [journalBusy, setJournalBusy] = useState(false);
  const [journalError, setJournalError] = useState<string | null>(null);
  const [beforeProbability, setBeforeProbability] = useState("50");
  const [beforeAction, setBeforeAction] = useState<"yes" | "no" | "no_bet">("no_bet");
  const [afterDecision, setAfterDecision] = useState<"yes" | "no" | "no_bet">("no_bet");
  const [conviction, setConviction] = useState("3");
  const [rationale, setRationale] = useState("");
  const [whatChanged, setWhatChanged] = useState("");

  const runId = detail?.latest_run?.id;
  useEffect(() => {
    let cancelled = false;
    setJournalError(null);
    setJournalEvents([]);
    setBeforeProbability("50");
    setBeforeAction("no_bet");
    setAfterDecision("no_bet");
    setConviction("3");
    setRationale("");
    setWhatChanged("");
    setJournalBusy(Boolean(runId));
    if (!runId) return;
    void fetchJournal(analysisId)
      .then((payload) => { if (!cancelled) setJournalEvents(payload.events); })
      .catch(() => { if (!cancelled) setJournalError("Could not load journal entries."); })
      .finally(() => { if (!cancelled) setJournalBusy(false); });
    return () => { cancelled = true; };
  }, [analysisId, runId]);

  const artifactStatusMap = useMemo(() => {
    const map = new Map<string, PresentationArtifactStatus>();
    for (const item of detail?.presentation.artifact_statuses ?? []) {
      map.set(item.key, item);
    }
    return map;
  }, [detail]);

  const trustedSocialSources = useMemo(
    () =>
      [...(detail?.trusted_social_sources ?? [])].sort((left, right) =>
        (right.published_at ?? "").localeCompare(left.published_at ?? ""),
      ),
    [detail],
  );
  const nonSocialSources = useMemo(
    () =>
      (detail?.sources ?? []).filter((source) => !["manual_social", "live_social"].includes(source.source_kind)),
    [detail],
  );
  const documentsBySource = useMemo(() => {
    const grouped = new Map<number, { extractor: string | null; wordCount: number }>();
    for (const document of detail?.documents ?? []) {
      grouped.set(document.source_id, {
        extractor: document.extractor,
        wordCount: document.word_count,
      });
    }
    return grouped;
  }, [detail]);
  const passagesBySource = useMemo(() => {
    const grouped = new Map<number, Passage[]>();
    for (const passage of detail?.passages ?? []) {
      const existing = grouped.get(passage.source_id) ?? [];
      existing.push(passage);
      grouped.set(passage.source_id, existing);
    }
    for (const [sourceId, passages] of grouped.entries()) {
      grouped.set(
        sourceId,
        [...passages].sort(
          (left, right) => right.relevance_score - left.relevance_score || left.passage_index - right.passage_index,
        ),
      );
    }
    return grouped;
  }, [detail]);

  if (!detail && error) {
    return (
      <DataState variant="error" title="Analysis unavailable" note={error} onRetry={refreshDetail} />
    );
  }

  if (!detail) {
    return (
      <Panel className="p-8">
        <p className="eyebrow">Analysis detail</p>
        <div className="mt-5 animate-pulse space-y-4">
          <div className="h-3 w-32 rounded-full bg-black/10" />
          <div className="h-12 w-5/6 rounded-lg bg-black/10" />
          <div className="h-4 w-4/5 rounded-full bg-black/10" />
        </div>
      </Panel>
    );
  }

  const isRunning = ["queued", "running"].includes(detail.request.status);
  const isFailed = detail.request.status === "failed";
  const invalid = detail.request.quality_state === "invalid";
  const hasProbabilityRange =
    detail.latest_run?.p_low !== null &&
    detail.latest_run?.p_low !== undefined &&
    detail.latest_run?.p_high !== null &&
    detail.latest_run?.p_high !== undefined;
  const hasPointEstimate =
    detail.latest_run?.p_hat !== null && detail.latest_run?.p_hat !== undefined;
  const qualitativeLabel = detail.latest_run?.qualitative_label ?? detail.request.qualitative_label ?? null;
  const lastUpdated = detail.last_updated_at ?? detail.progress.last_updated_at;
  const displayedStartedAt = detail.request.started_at ?? detail.latest_run?.created_at ?? null;
  const whyYes = detail.presentation.brief_sections.why_yes ?? [];
  const whyNo = detail.presentation.brief_sections.why_no ?? [];
  const contextItems = detail.presentation.brief_sections.context ?? [];
  const artifactStatuses = detail.presentation.artifact_statuses ?? [];
  const noPointEstimate = complementProbability(detail.latest_run?.p_hat);
  const recommendationLabel =
    detail.recommendation?.recommendation_label ??
    detail.latest_run?.recommendation_label ??
    detail.request.latest_recommendation_label ??
    null;
  const isAnalysisOnlyRecommendation = recommendationLabel === "analysis_only";
  const decisionHeadline = decisionHeadlineFromRead(detail.latest_run?.p_hat, qualitativeLabel);
  const recommendationHeadline = isAnalysisOnlyRecommendation
    ? decisionHeadline
    : sentenceCaseLabel(recommendationLabel ?? "pending");
  const recommendationNote = isAnalysisOnlyRecommendation
    ? hasPointEstimate
      ? detail.market
        ? "This shows the model’s estimate before comparing it with the current price."
        : "This assessment has no linked market price."
      : detail.market
        ? "The model could not form a directional read from the available evidence yet."
        : "No linked Polymarket market was available, and the available evidence did not form a directional read yet."
    : null;
  const signalSide =
    recommendationLabel === "lean_yes"
      ? "yes"
      : recommendationLabel === "lean_no"
        ? "no"
        : null;
  const signalConservativeProbability =
    signalSide === "yes"
      ? detail.latest_run?.p_low ?? null
      : signalSide === "no" && detail.latest_run?.p_high !== null && detail.latest_run?.p_high !== undefined
        ? 1 - detail.latest_run.p_high
        : null;
  const signalWinProbability =
    signalSide === "yes"
      ? detail.latest_run?.p_hat ?? null
      : signalSide === "no" && detail.latest_run?.p_hat !== null && detail.latest_run?.p_hat !== undefined
        ? 1 - detail.latest_run.p_hat
        : null;
  const signalPrice =
    signalSide === "yes"
      ? detail.latest_run?.yes_exec_price ?? null
      : signalSide === "no"
        ? detail.latest_run?.no_exec_price ?? null
        : null;
  const signalEdge =
    signalSide === "yes"
      ? detail.recommendation?.edge_yes ?? null
      : signalSide === "no"
        ? detail.recommendation?.edge_no ?? null
        : null;
  const hasVerifiedResearchEdge =
    detail.request.status === "complete" &&
    !invalid &&
    signalPrice !== null && signalPrice > 0 && signalPrice < 1 &&
    signalSide !== null &&
    signalConservativeProbability !== null &&
    signalConservativeProbability > 0.5 &&
    signalEdge !== null &&
    signalEdge > 0 &&
    ["high", "medium"].includes(detail.latest_run?.confidence_label ?? "") &&
    detail.latest_run?.priced_in_risk_label !== "high";
  const analysisSignal: ResearchEdgeSignal = {
    status: isRunning
      ? "analysis_needed"
      : hasVerifiedResearchEdge
        ? "favorable"
        : "no_favorable_setup",
    side: signalSide,
    win_probability: signalWinProbability,
    conservative_probability: signalConservativeProbability,
    live_price: signalPrice,
    edge_after_buffer: signalEdge,
    confidence: detail.latest_run?.confidence_label ?? null,
    analysis_id: detail.request.id,
    analyzed_at: detail.latest_run?.created_at ?? null,
    reason: isRunning
      ? "The research desk is still checking probability, price, confidence, and priced-in risk."
      : hasVerifiedResearchEdge && signalSide
        ? `${signalSide.toUpperCase()} has verified conservative edge after the 2% execution buffer.`
        : "No side has verified research edge in this analysis. Wait, skip it, or refresh the research when conditions change.",
  };
  const marketPrior = detail.latest_run?.market_mid_prob;
  const hasMarketPrior = marketPrior !== null && marketPrior !== undefined;
  const probabilityTitle = hasPointEstimate ? "Model YES read" : hasProbabilityRange ? "Probability range" : "Probability";
  const probabilityValue = hasPointEstimate
    ? formatPercent(detail.latest_run?.p_hat)
    : hasProbabilityRange
      ? `${formatPercent(detail.latest_run?.p_low)} - ${formatPercent(detail.latest_run?.p_high)}`
      : "No estimate";
  const probabilityNote =
    !hasPointEstimate && !hasProbabilityRange && qualitativeLabel
      ? `Qualitative read: ${humanizeLabel(qualitativeLabel)}.`
      : null;
  const openAudit = (focus?: AuditFocus) => {
    setAuditFocus(focus ?? null);
    setIsAuditOpen(true);
  };
  const saveBefore = async () => {
    setJournalError(null);
    setJournalBusy(true);
    try {
      const event = await saveBeforeJournal(analysisId, {
        prior_probability: Number(beforeProbability) / 100,
        intended_action: beforeAction,
        entry_threshold: null,
      });
      setJournalEvents((current) => [...current, event]);
    } catch (saveError) {
      setJournalError(saveError instanceof Error ? saveError.message : "Unable to save journal entry.");
    } finally {
      setJournalBusy(false);
    }
  };
  const saveAfter = async () => {
    setJournalError(null);
    setJournalBusy(true);
    try {
      const event = await saveAfterJournal(analysisId, {
        decision: afterDecision,
        conviction: Number(conviction),
        rationale,
        what_changed: whatChanged,
      });
      setJournalEvents((current) => [...current, event]);
      setRationale("");
      setWhatChanged("");
    } catch (saveError) {
      setJournalError(saveError instanceof Error ? saveError.message : "Unable to save journal entry.");
    } finally {
      setJournalBusy(false);
    }
  };
  if (isFailed && !detail.latest_run) {
    return (
      <div className="mx-auto max-w-3xl space-y-5">
        <Link className="text-link" href="/history">← Back to history</Link>
        <h1 className="page-title">{detail.presentation.headline}</h1>
        <DataState variant="error" title={detail.presentation.thesis}
          note={detail.request.error_message ?? "The run stopped before completion."}
          onRetry={isRerunning ? undefined : () => void handleRerun()} retryLabel="Rerun analysis" />
        {error && <p role="alert" className="text-sm text-ember">{error}</p>}
        <Link className="text-link" href="/manual">Start a different analysis</Link>
      </div>
    );
  }
  const matchMetadata = (detail.latest_run?.market_match_json ?? {}) as Record<string, unknown>;
  const originalClaim = typeof matchMetadata.original_claim === "string" ? matchMetadata.original_claim : detail.request.input_text;

  return (
    <div className="grid gap-6 xl:grid-cols-[minmax(0,1fr)_21rem]">
      <AnalysisAuditDrawer
        audit={detail.audit ?? null}
        documents={detail.documents ?? []}
        open={isAuditOpen}
        onClose={() => setIsAuditOpen(false)}
        passages={detail.passages ?? []}
        sources={detail.sources ?? []}
        focus={auditFocus}
      />

      <div className="min-w-0 space-y-6 break-words">
        {error && <DataState variant="error" title="Unable to refresh the analysis" note={error} onRetry={refreshDetail} />}
        <section id="analysis-summary" className="scroll-mt-24 border-b border-black/10 pb-5">
          <div className="flex flex-wrap items-center gap-2">
            <Badge variant={badgeVariant(detail.request.status)}>{detail.request.status}</Badge>
            {detail.request.template_selected ? (
              <Badge variant="muted">{humanizeLabel(detail.request.template_selected)}</Badge>
            ) : null}
            {!invalid && detail.latest_run?.confidence_label ? (
              <Badge variant={badgeVariant(detail.latest_run.confidence_label)}>
                {humanizeLabel(detail.latest_run.confidence_label)}
              </Badge>
            ) : null}
            {!invalid && detail.latest_run?.priced_in_risk_label ? (
              <Badge variant={badgeVariant(detail.latest_run.priced_in_risk_label)}>
                priced-in {humanizeLabel(detail.latest_run.priced_in_risk_label)}
              </Badge>
            ) : null}
            <Badge variant={detail.request.quality_state === "clean" ? "yes" : detail.request.quality_state === "invalid" ? "no" : "warning"}>
              quality {detail.request.quality_state ?? "unknown"}
            </Badge>
            {detail.request.market_match_confidence ? (
              <Badge variant="muted">match {humanizeLabel(detail.request.market_match_confidence)}</Badge>
            ) : null}
          </div>
          <h1 className="page-title mt-4 max-w-5xl">
            {detail.presentation.headline}
          </h1>
          <p className="mt-3 max-w-4xl text-base leading-7 text-ink/70">
            {invalid ? "Insufficient evidence for a forecast. This run is excluded from the scoreboard." : detail.presentation.thesis}
          </p>
          {isRunning && <p className="mt-2 text-sm leading-6 text-slateText">{detail.presentation.status_note}</p>}
          {detail.request.input_type === "custom_claim" && detail.market && originalClaim !== detail.market.title ? (
            <div className="mt-4 max-w-4xl rounded-lg border border-black/10 bg-white/70 p-4 text-sm leading-6 text-ink/65">
              <p><span className="font-semibold text-ink">Original claim:</span> {originalClaim}</p>
            </div>
          ) : null}
          {!invalid && (detail.request.quality_reasons ?? []).length ? (
            <p className="mt-3 max-w-4xl text-sm leading-6 text-ember">
              {(detail.request.quality_reasons ?? []).map((reason) => String(reason.code ?? "quality warning").replaceAll("_", " ")).join(" · ")}
            </p>
          ) : null}
          <div className="mt-4 flex flex-wrap gap-4 text-sm text-ink/60">
            <span>Last updated {formatDate(lastUpdated)}</span>
            <span>Elapsed {formatElapsed(displayedStartedAt, detail.request.completed_at)}</span>
            {!isRunning && !isFailed && <span title="Estimated from recorded model calls. Separate search charges may apply.">Estimated model cost ${(detail.request.estimated_cost_usd ?? 0).toFixed(4)}</span>}
            {detail.market && <Link href={marketPath(detail.market.polymarket_id)} className="text-link">Open market →</Link>}
          </div>
          {isRunning || isFailed ? (
            <div className="mt-4 max-w-4xl">
              <div className="mb-2 flex items-center justify-between gap-3 text-[10px] font-semibold uppercase tracking-[0.16em] text-ink/50">
                <span>{isFailed ? "Stopped" : detail.progress.current_label ?? "Running"}</span>
                <span>{detail.progress.percent_complete}%</span>
              </div>
              <div className="h-2 rounded-full bg-black/5">
                <div
                  className={`h-2 rounded-full transition-all ${isFailed ? "bg-ember" : "bg-pine"}`}
                  style={{ width: `${Math.max(8, detail.progress.percent_complete)}%` }}
                />
              </div>
            </div>
          ) : null}
          {isFailed ? (
            <DataState
              variant="error"
              title="This run failed before completing"
              note={detail.request.error_message ?? "The run stopped before completion."}
              onRetry={isRerunning ? undefined : () => void handleRerun()}
              retryLabel={isRerunning ? "Rerunning..." : "Rerun analysis"}
              className="mt-4 max-w-4xl"
            />
          ) : null}
        </section>

        {signalSide && !invalid && !isRunning && !isFailed && <ResearchEdgeSignalCard signal={analysisSignal} priceLabel="Price at analysis" showLink={false} />}

        <Panel className="p-4 xl:hidden">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div>
              <p className="section-label">Run status</p>
              <p className="mt-1 text-sm font-semibold text-ink">
                {detail.progress.percent_complete}%
                {" · "}
                {isFailed ? "Stopped" : detail.progress.current_label ?? detail.request.status}
              </p>
            </div>
            <div className="flex flex-wrap gap-2">
              <button
                type="button"
                onClick={() => openAudit({ section: "scoring" })}
                disabled={!detail.audit}
                className="primary-action"
              >
                How this was calculated
              </button>
              <button
                type="button"
                onClick={handleRerun}
                disabled={isRerunning || isRunning || journalBusy}
                className="secondary-action"
              >
                {isRerunning ? "Rerunning..." : "Rerun"}
              </button>
            </div>
          </div>
          <div className="mt-3 flex gap-2 overflow-x-auto pb-1">
            {detailNavItems.map((item) => (
              <button
                key={item.id}
                type="button"
                onClick={() => scrollToDetailSection(item.id)}
                className="quiet-action shrink-0 whitespace-nowrap"
              >
                {item.label}
              </button>
            ))}
          </div>
        </Panel>

        {!invalid && <Panel className="p-5">
          <div className="grid gap-5 sm:grid-cols-3">
            <div>
              <p className="section-label">{probabilityTitle}</p>
              <p className="stat-number mt-2">{probabilityValue}</p>
              <p className="mt-2 text-sm leading-6 text-ink/60">
                {hasPointEstimate
                  ? `NO ${formatPercent(noPointEstimate)}`
                  : hasProbabilityRange
                    ? "This run produced a probability band without a single-point estimate."
                    : [probabilityNote, detail.latest_run?.numeric_estimate_reason]
                        .filter(Boolean)
                        .join(" ") || "This run stayed qualitative-only."}
              </p>
            </div>
            {hasPointEstimate && hasMarketPrior && marketPrior !== null && marketPrior !== undefined ? (
              <>
                <div>
                  <p className="section-label">Edge vs market</p>
                  <p
                    className={cn(
                      "mt-2 font-serif text-4xl font-medium leading-none tracking-[-0.01em] lining-nums tabular-nums",
                      edgeTone(detail.latest_run?.evidence_update ?? ((detail.latest_run?.p_hat ?? 0) - marketPrior)),
                    )}
                  >
                    {formatEdgePoints(detail.latest_run?.evidence_update ?? ((detail.latest_run?.p_hat ?? 0) - marketPrior))}
                  </p>
                  <p className="mt-2 text-sm leading-6 text-ink/60">
                    {edgeNote(detail.latest_run?.evidence_update ?? ((detail.latest_run?.p_hat ?? 0) - marketPrior))}
                  </p>
                </div>
                <div>
                  <p className="section-label">Polymarket prior</p>
                  <p className="stat-number mt-2">{formatPercent(marketPrior)}</p>
                  <p className="mt-2 text-sm leading-6 text-ink/60">
                    YES midpoint before evidence adjustments.
                  </p>
                  {detail.latest_run?.blind_p_hat !== null && detail.latest_run?.blind_p_hat !== undefined ? (
                    <p className="mt-2 text-sm leading-6 text-ink/60">
                      Blind model read:{" "}
                      <span className="font-semibold text-ink">{formatPercent(detail.latest_run.blind_p_hat)}</span>{" "}
                      — estimated without seeing the market price.
                    </p>
                  ) : null}
                </div>
              </>
            ) : (
              <div className="sm:col-span-2 sm:border-l sm:border-black/10 sm:pl-5">
                <p className="section-label">Edge vs market</p>
                <p className="mt-2 text-sm leading-7 text-ink/60">
                  {hasMarketPrior
                    ? "The market prior is linked, but this run has no point estimate to compare against it yet."
                    : "No linked Polymarket market — this is an analysis-only read. There is no executable edge, and nothing here implies a trade."}
                </p>
                {hasMarketPrior ? (
                  <p className="mt-2 text-sm leading-6 text-ink/60">
                    Market prior: <span className="font-semibold text-ink">{formatPercent(marketPrior)}</span>
                  </p>
                ) : null}
              </div>
            )}
          </div>
        </Panel>}

        {!invalid && <section className="grid gap-3 sm:grid-cols-2">
          <Panel className="p-4">
            <p className="section-label">Recommendation</p>
            <p className="mt-3 text-lg font-semibold text-ink">
              {recommendationHeadline}
            </p>
            {recommendationNote ? <p className="mt-2 text-sm leading-6 text-ink/60">{recommendationNote}</p> : null}
          </Panel>
          <Panel className="p-4">
            <p className="section-label">Confidence</p>
            <p className="mt-3 text-lg font-semibold capitalize text-ink">
              {humanizeLabel(detail.latest_run?.confidence_label ?? "pending")}
            </p>
          </Panel>
        </section>}

        <Panel id="analysis-memo" className="scroll-mt-24 space-y-5 p-5">
          <div className="border-b border-black/10 pb-3">
              <h2 className="mt-1.5 text-xl">What this means</h2>
          </div>
          {invalid ? (
            <div className="space-y-2 rounded-xl bg-amber-50 p-4 text-sm leading-6 text-amber-deep">
              <p>The run found no usable external sources. The journal and calculation details are still available.</p>
              <Link href="/settings" className="text-link">Check provider connections →</Link>
            </div>
          ) : artifactStatusMap.get("brief_generation")?.available || !isRunning ? (
            <p className="max-w-4xl text-base leading-7 text-ink/70">
              {detail.presentation.brief_sections.what_it_means}
            </p>
          ) : (
            <SectionPlaceholder
              title="Brief being written"
              note={artifactStatusMap.get("brief_generation")?.note ?? "The final memo language will replace this placeholder once the brief stage finishes."}
            />
          )}

          <div className="grid gap-6 lg:grid-cols-2">
            <div className="space-y-4">
              <div className="flex items-center justify-between gap-3">
                <h3 className="text-lg">Why yes</h3>
                {whyYes.length ? <Badge variant="yes">scored evidence</Badge> : null}
              </div>
              {whyYes.length ? (
                whyYes.map((item) => (
                  <MemoEvidenceItem
                    key={`yes-${item.factor_id ?? item.title}`}
                    item={item}
                    onInspect={() => openAudit({ section: "factors", factorId: item.factor_id })}
                  />
                ))
              ) : (
                <SectionPlaceholder
                  title={isFailed ? "Factor scoring did not finish" : "Factors being scored"}
                  note={
                    isRunning
                      ? artifactStatusMap.get("factor_mapping")?.note ?? "Directional YES evidence will appear here after factor mapping finishes."
                      : isFailed
                        ? "The run stopped before YES-side evidence could be scored. Rerun the analysis to complete it."
                        : "This run did not surface scored YES-side evidence."
                  }
                />
              )}
            </div>

            <div className="space-y-4">
              <div className="flex items-center justify-between gap-3">
                <h3 className="text-lg">Why no</h3>
                {whyNo.length ? <Badge variant="no">scored evidence</Badge> : null}
              </div>
              {whyNo.length ? (
                whyNo.map((item) => (
                  <MemoEvidenceItem
                    key={`no-${item.factor_id ?? item.title}`}
                    item={item}
                    onInspect={() => openAudit({ section: "factors", factorId: item.factor_id })}
                  />
                ))
              ) : (
                <SectionPlaceholder
                  title={isFailed ? "Factor scoring did not finish" : "Factors being scored"}
                  note={
                    isRunning
                      ? artifactStatusMap.get("factor_mapping")?.note ?? "Directional NO evidence will appear here after factor mapping finishes."
                      : isFailed
                        ? "The run stopped before NO-side evidence could be scored. Rerun the analysis to complete it."
                        : "This run did not surface scored NO-side evidence."
                  }
                />
              )}
            </div>
          </div>

          <div className="memo-rule space-y-4 pt-5">
            <h3 className="text-lg">Context / not scored</h3>
            {contextItems.length ? (
              <div>
                {contextItems.map((item) => (
                  <MemoEvidenceItem
                    key={`context-${item.factor_id ?? item.title}`}
                    item={item}
                    onInspect={() => openAudit({ section: "factors", factorId: item.factor_id })}
                  />
                ))}
              </div>
            ) : (
              <SectionPlaceholder
                title={isFailed ? "Context assembly did not finish" : "Context still assembling"}
                note={
                  isRunning
                    ? artifactStatusMap.get("factor_mapping")?.note ?? "Contextual and non-scored evidence will appear here once factor mapping finishes."
                    : isFailed
                      ? "The run stopped before contextual evidence was assembled."
                      : "No contextual-only evidence was stored for this run."
                }
              />
            )}
          </div>

          <div className="memo-rule space-y-3 pt-5">
            <h3 className="text-lg">Why this could be wrong</h3>
            <p className="max-w-4xl text-sm leading-7 text-ink/70">
              {detail.presentation.brief_sections.caveats}
            </p>
          </div>
        </Panel>

        <Panel id="analysis-social" className="scroll-mt-24 space-y-5 p-5">
          <div className="border-b border-black/10 pb-3">
            <p className="section-label">Social intelligence</p>
            <h2 className="mt-1.5 text-xl">Trusted accounts and narrative context</h2>
          </div>
          {detail.social_intel_summary ? (
            <div className="space-y-5">
              <div className="flex flex-wrap gap-2">
                <Badge variant={badgeVariant(detail.social_intel_summary.consensus_label)}>
                  {humanizeLabel(detail.social_intel_summary.consensus_label)}
                </Badge>
                <Badge variant={badgeVariant(detail.social_intel_summary.consensus_strength)}>
                  {humanizeLabel(detail.social_intel_summary.consensus_strength)}
                </Badge>
                <Badge variant={badgeVariant(detail.social_intel_summary.narrative_phase)}>
                  {humanizeLabel(detail.social_intel_summary.narrative_phase)}
                </Badge>
              </div>
              <SocialConsensusSnapshot summary={detail.social_intel_summary} />
              {trustedSocialSources.length ? (
                <div>
                  {trustedSocialSources.map((source) => (
                    <SocialTimelineCard key={source.id} source={source} />
                  ))}
                </div>
              ) : (
                <SectionPlaceholder
                  title="Trusted-account timeline unavailable"
                  note="Broader X consensus was captured above, but no trusted live-account posts met the persistence threshold for timeline display in this run."
                />
              )}
            </div>
          ) : (
            <SectionPlaceholder
              title={artifactStatusMap.get("social_intelligence")?.label ?? "Social intelligence"}
              note={
                artifactStatusMap.get("social_intelligence")?.note ??
                "Live X intelligence was skipped or not available for this run."
              }
            />
          )}
        </Panel>

        <Panel id="analysis-sources" className="scroll-mt-24 space-y-5 p-5">
          <div className="border-b border-black/10 pb-3">
            <p className="section-label">Sources</p>
            <h2 className="mt-1.5 text-xl">Source material and grounded passages</h2>
          </div>

          {nonSocialSources.length ? (
            <div>
              {nonSocialSources.map((source) => {
                const grounding = documentsBySource.get(source.id);
                const passages = passagesBySource.get(source.id) ?? [];
                return (
                  <article key={source.id} className="border-b border-black/10 py-5 first:pt-0 last:border-b-0 last:pb-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <Badge variant="muted">{source.source_kind}</Badge>
                      <Badge variant="muted">{source.source_tier}</Badge>
                      {grounding?.extractor ? <Badge variant="muted">{grounding.extractor}</Badge> : null}
                    </div>
                    <p className="mt-3 text-lg font-semibold text-ink">{source.title ?? source.domain ?? "Untitled source"}</p>
                    <p className="mt-1 text-sm leading-6 text-ink/70">{source.excerpt}</p>

                    {passages.length ? (
                      <div className="mt-4 space-y-3">
                        <div className="flex items-center justify-between gap-4">
                          <p className="section-label">
                            Ranked grounding passages
                          </p>
                          <button
                            type="button"
                            onClick={() => openAudit({ section: "grounding", passageId: passages[0].id })}
                            className="quiet-action"
                          >
                            Inspect grounding
                          </button>
                        </div>
                        {passages.slice(0, 2).map((passage) => (
                          <article key={passage.id} className="rounded-lg border border-black/10 bg-white/70 px-4 py-3">
                            <div className="flex flex-wrap items-center gap-2">
                              <Badge variant="muted">passage {passage.passage_index}</Badge>
                              <span className="text-[10px] uppercase tracking-[0.16em] text-ink/40">
                                relevance {passage.relevance_score.toFixed(2)}
                              </span>
                            </div>
                            <p className="mt-3 text-sm leading-6 text-ink/70">{passage.text}</p>
                          </article>
                        ))}
                      </div>
                    ) : null}

                    <div className="mt-3 flex flex-wrap items-center gap-4 text-sm text-ink/60">
                      {grounding ? <span>{grounding.wordCount} words grounded</span> : null}
                      {source.url ? (
                        <Link
                          href={source.url}
                          target="_blank"
                          rel="noopener noreferrer"
                          className="font-medium text-pine"
                        >
                          Open source
                        </Link>
                      ) : null}
                    </div>
                  </article>
                );
              })}
            </div>
          ) : (
            <SectionPlaceholder
              title={artifactStatusMap.get("retrieval")?.label ?? "Sources grounded"}
              note={
                artifactStatusMap.get("retrieval")?.note ??
                "Sources will appear here once retrieval and grounding finish."
              }
            />
          )}
        </Panel>
      </div>

      <aside className="min-w-0 space-y-5 break-words">
        {runId && !isFailed && <Panel className="space-y-4 p-4">
          <div className="border-b border-black/10 pb-3">
            <h2 className="panel-title">Decision journal</h2>
            <p className="mt-2 text-sm leading-6 text-ink/60">Record your initial estimate and what changed after reading the evidence.</p>
          </div>
          <div className="space-y-3">
            <div className="grid grid-cols-2 gap-2">
              <label className="text-xs font-semibold text-ink/60">Prior %
                <input className="field-control mt-1" type="number" min="0" max="100" value={beforeProbability} onChange={(event) => setBeforeProbability(event.target.value)} />
              </label>
              <label className="text-xs font-semibold text-ink/60">Intent
                <select className="field-control mt-1" value={beforeAction} onChange={(event) => setBeforeAction(event.target.value as typeof beforeAction)}>
                  <option value="no_bet">No bet</option><option value="yes">YES</option><option value="no">NO</option>
                </select>
              </label>
            </div>
            <button type="button" disabled={journalBusy || !beforeProbability.trim() || Number(beforeProbability) < 0 || Number(beforeProbability) > 100} onClick={() => void saveBefore()} className="secondary-action w-full">Save before view</button>
            {!isRunning ? (
              <div className="space-y-2 border-t border-black/10 pt-3">
                <div className="grid grid-cols-2 gap-2">
                  <select aria-label="Final decision" className="field-control" value={afterDecision} onChange={(event) => setAfterDecision(event.target.value as typeof afterDecision)}>
                    <option value="no_bet">No bet</option><option value="yes">YES</option><option value="no">NO</option>
                  </select>
                  <select aria-label="Conviction" className="field-control" value={conviction} onChange={(event) => setConviction(event.target.value)}>
                    {[1,2,3,4,5].map((value) => <option key={value} value={value}>Conviction {value}</option>)}
                  </select>
                </div>
                <textarea maxLength={4000} aria-label="Decision rationale" className="field-control" placeholder="Why this decision?" value={rationale} onChange={(event) => setRationale(event.target.value)} />
                <textarea maxLength={4000} aria-label="What changed" className="field-control" placeholder="What changed after research?" value={whatChanged} onChange={(event) => setWhatChanged(event.target.value)} />
                <button type="button" disabled={journalBusy || !rationale.trim()} onClick={() => void saveAfter()} className="secondary-action w-full disabled:opacity-50">Save after decision</button>
              </div>
            ) : null}
            {journalEvents.length > 0 && <details className="border-t border-line pt-3">
              <summary className="cursor-pointer text-sm font-semibold text-brand">Saved entries ({journalEvents.length})</summary>
              {journalEvents.slice().reverse().map((entry) => {
                const payload = entry.payload_json;
                return (
                  <article key={entry.id} className="mt-3 space-y-1 break-words text-[13px] leading-5 text-slateText">
                    <p className="text-xs">{formatDate(entry.created_at)}</p>
                    <p className="font-semibold text-ink">
                      {entry.event_type === "before"
                        ? `Before · ${formatPercent(Number(payload.prior_probability))} Yes · ${humanizeLabel(String(payload.intended_action))}`
                        : `After · ${humanizeLabel(String(payload.decision))} · ${payload.conviction}/5`}
                    </p>
                    {typeof payload.rationale === "string" && <p>{payload.rationale}</p>}
                    {typeof payload.what_changed === "string" && payload.what_changed && <p>{payload.what_changed}</p>}
                  </article>
                );
              })}
            </details>}
            {journalError ? <p role="alert" className="text-xs leading-5 text-ember">{journalError}</p> : null}
          </div>
        </Panel>}

        <Panel className="hidden space-y-4 p-4 xl:block">
          <div className="space-y-3">
            <button
              type="button"
              onClick={() => openAudit({ section: "scoring" })}
              disabled={!detail.audit}
              className="primary-action w-full"
            >
              How this was calculated
            </button>
            <button
              type="button"
              onClick={handleRerun}
              disabled={isRerunning || isRunning || journalBusy}
              className="secondary-action w-full"
            >
              {isRerunning ? "Rerunning..." : isRunning ? "Analysis running" : "Rerun analysis"}
            </button>
            <Link
              href="/history"
              className="secondary-action w-full"
            >
              Back to research log
            </Link>
          </div>
        </Panel>

        <Panel className="hidden space-y-4 p-4 xl:block">
          <h3 className="text-sm">Jump to</h3>
          <div className="grid grid-cols-2 gap-2">
            {detailNavItems.map((item) => (
              <button
                key={item.id}
                type="button"
                onClick={() => scrollToDetailSection(item.id)}
                className="quiet-action justify-center"
              >
                {item.label}
              </button>
            ))}
          </div>
        </Panel>

        <Panel id="analysis-status" className="scroll-mt-24 space-y-4 p-4">
          <div className="border-b border-black/10 pb-3">
            <p className="section-label">Run status</p>
            <p className="mt-2 text-2xl font-semibold text-ink">{detail.progress.percent_complete}%</p>
            <p className="mt-2 text-sm leading-6 text-ink/60">
              {isFailed
                ? detail.request.error_message ?? "The run stopped before completion."
                : detail.progress.current_note ?? "Waiting for the next stage."}
            </p>
          </div>
          <div className="h-1.5 rounded-full bg-black/5">
            <div
              className={`h-1.5 rounded-full transition-all ${
                isFailed ? "bg-ember" : "bg-pine"
              }`}
              style={{ width: `${Math.max(8, detail.progress.percent_complete)}%` }}
            />
          </div>
          <div className="space-y-3">
            {artifactStatuses.map((artifact) => (
              <ArtifactRow key={artifact.key} artifact={artifact} />
            ))}
          </div>
        </Panel>

        <Panel id="analysis-market" className="scroll-mt-24 space-y-4 p-4">
          <div className="border-b border-black/10 pb-3">
            <p className="section-label">Market context</p>
            <h3 className="mt-2 text-lg font-semibold text-ink">
              {detail.market?.title ?? "Analysis-only run"}
            </h3>
          </div>
          <div className="space-y-2 text-sm leading-7 text-ink/60">
            <p>{detail.market?.url ? "Linked to a Polymarket market." : "No linked market was used for this run."}</p>
            {detail.market ? (
              <>
                <p>Liquidity: {compactCurrency(detail.market.liquidity)}</p>
                <p>Spread: {formatPercent(detail.market.spread)}</p>
                <p>Status: {detail.market.status ?? "n/a"}</p>
              </>
            ) : null}
          </div>
        </Panel>

        <Panel id="analysis-rules" className="scroll-mt-24 space-y-4 p-4">
          <div className="border-b border-black/10 pb-3">
            <p className="section-label">Rule parse</p>
            <h3 className="mt-2 text-lg font-semibold text-ink">
              {humanizeLabel(detail.latest_rule_parse?.template_detected ?? "Pending")}
            </h3>
          </div>
          {detail.latest_rule_parse ? (
            <div className="space-y-3 text-sm leading-7 text-ink/60">
              <p>
                <span className="font-semibold text-ink">Claim family:</span>{" "}
                {humanizeLabel(detail.latest_rule_parse.claim_family)}
              </p>
              <p>
                <span className="font-semibold text-ink">YES:</span> {detail.latest_rule_parse.yes_condition}
              </p>
              <p>
                <span className="font-semibold text-ink">NO:</span> {detail.latest_rule_parse.no_condition}
              </p>
              <p>
                <span className="font-semibold text-ink">Clarity / risk:</span>{" "}
                {detail.latest_rule_parse.clarity_score.toFixed(2)} / {detail.latest_rule_parse.resolution_risk.toFixed(2)}
              </p>
            </div>
          ) : (
            <SectionPlaceholder
              title={artifactStatusMap.get("rule_parse")?.label ?? "Rules interpreted"}
              note={artifactStatusMap.get("rule_parse")?.note ?? "The parsed proposition will appear here."}
            />
          )}
        </Panel>
      </aside>
    </div>
  );
}
