import type { components } from "@/lib/generated/api-types";

// Built pages come from the backend itself, so they call the address they were opened
// from. `next dev` runs on another port and needs the backend's full address.
export const API_BASE_URL = process.env.NODE_ENV === "production"
  ? ""
  : process.env.NEXT_PUBLIC_API_BASE_URL ?? "http://localhost:8000";

type Schema<TName extends keyof components["schemas"]> = components["schemas"][TName];

export type PricePoint = Schema<"MarketPricePointResponse">;
export type PriceInterval = "1d" | "1w" | "1m" | "max";
export type ProviderCheck = Schema<"ProviderCheck">;
export type AnalysisList = Schema<"AnalysisListResponse">;
export type AnalysisFilter = "active" | "complete" | "failed";
export type ProviderStatus = Schema<"ProviderStatusResponse">;
export type ProviderBilling = Schema<"ProviderBillingResponse">;
export type ProviderBillingItem = Schema<"ProviderBillingItem">;
export type AnalysisSummary = Schema<"AnalysisRequestSummary">;
export type AnalysisRun = Schema<"AnalysisRunResponse">;
export type RuleParse = Schema<"RuleParseResponse">;
export type Recommendation = Schema<"RecommendationResponse">;
export type SocialIntelSummary = Schema<"SocialIntelSummaryResponse">;
export type Source = Schema<"SourceResponse">;
export type Document = Schema<"DocumentResponse">;
export type Passage = Schema<"PassageResponse">;
export type FactClaim = Schema<"FactClaimResponse">;
export type Factor = Schema<"FactorResponse">;
export type Review = Schema<"ReviewResponse">;
export type AnalysisStage = Schema<"AnalysisStageResponse">;
export type AnalysisProgress = Schema<"AnalysisProgressResponse">;
export type FactorContribution = Schema<"FactorContributionResponse">;
export type UncertaintyAdjustment = Schema<"UncertaintyAdjustmentResponse">;
export type AnalysisAudit = Schema<"AnalysisAuditResponse">;
export type PresentationEvidenceItem = Schema<"PresentationEvidenceItemResponse">;
export type PresentationArtifactStatus = Schema<"PresentationArtifactStatusResponse">;
export type AnalysisPresentation = Schema<"AnalysisPresentationResponse">;
export type AnalysisProgressPresentation = Schema<"AnalysisProgressPresentationResponse">;
export type AnalysisDetail = Schema<"AnalysisDetailResponse">;
export type AnalysisProgressPayload = Schema<"AnalysisProgressPollResponse">;
export type ManualAnalysisPayload = Omit<Schema<"ManualAnalysisCreateRequest">, "skip_market_lookup"> & {
  skip_market_lookup?: boolean;
};
export type QueuedAnalysisResponse = Schema<"AnalysisQueuedResponse">;
export type PublicMarket = Schema<"PublicMarketResponse">;
export type PublicMarketList = Schema<"PublicMarketListResponse">;
export type ResearchEdgeSignal = Schema<"ResearchEdgeSignalResponse">;
export type CalibrationScoreboard = Schema<"CalibrationScoreboardResponse">;
export type CalibrationSummary = Schema<"ScoreboardSummary">;
export type CalibrationBucket = Schema<"CalibrationBucket">;
export type CalibrationSlice = Schema<"SliceStats">;
export type ResolvedRunRow = Schema<"ResolvedRunRow">;
export type PendingRunRow = Schema<"PendingRunRow">;
export type OutcomeRefreshSummary = Schema<"OutcomeRefreshResponse">;
export type MarketLinkCandidate = Schema<"MarketLinkCandidate">;
export type MarketLinkCandidates = Schema<"MarketLinkCandidatesResponse">;
export type JournalEvent = Schema<"JournalEventResponse">;

function extractValidationMessage(detail: unknown): string | null {
  if (!Array.isArray(detail) || detail.length === 0) {
    return null;
  }

  const first = detail[0];
  if (!first || typeof first !== "object") {
    return null;
  }

  const payload = first as { loc?: unknown; msg?: unknown };
  const location = Array.isArray(payload.loc) ? payload.loc.join(".") : null;
  const message = typeof payload.msg === "string" ? payload.msg : null;
  if (!location && !message) {
    return null;
  }
  return [location, message].filter(Boolean).join(": ");
}

function extractErrorMessage(payload: unknown): string | null {
  if (typeof payload === "string" && payload.trim()) {
    return payload.trim();
  }
  if (!payload || typeof payload !== "object") {
    return null;
  }

  const detail = (payload as { detail?: unknown }).detail;
  if (typeof detail === "string" && detail.trim()) {
    return detail.trim();
  }

  return extractValidationMessage(detail);
}

async function parseError(response: Response): Promise<string> {
  const contentType = response.headers.get("content-type") ?? "";
  if (contentType.includes("application/json")) {
    try {
      const payload = (await response.json()) as unknown;
      return extractErrorMessage(payload) ?? `Request failed with ${response.status}`;
    } catch {
      return `Request failed with ${response.status}`;
    }
  }

  const payload = await response.text();
  return payload.trim() || `Request failed with ${response.status}`;
}

async function parseResponse<T>(response: Response): Promise<T> {
  if (!response.ok) {
    throw new Error(await parseError(response));
  }
  return (await response.json()) as T;
}

async function fetchJson<T>(path: string, init?: RequestInit): Promise<T> {
  try {
    const response = await fetch(`${API_BASE_URL}${path}`, {
      cache: "no-store",
      signal: AbortSignal.timeout(30_000),
      ...init,
    });
    return await parseResponse<T>(response);
  } catch (error) {
    if (error instanceof TypeError) {
      throw new Error("Cannot reach the local API. Check that the backend is running.");
    }
    if (error instanceof Error && error.name === "TimeoutError") {
      throw new Error(init?.method === "POST" && (path.endsWith("/manual") || path.endsWith("/rerun"))
        ? "The request timed out. Check History before submitting another run."
        : "The request timed out. Try again in a moment.");
    }
    throw error;
  }
}

export function checkProviders() {
  return fetchJson<ProviderCheck[]>("/api/providers/check", { method: "POST" });
}

export function fetchPriceHistory(token: string, interval: PriceInterval) {
  return fetchJson<PricePoint[]>(`/api/markets/history/${encodeURIComponent(token)}?interval=${interval}`);
}

export async function fetchProviderStatus(): Promise<ProviderStatus> {
  return fetchJson<ProviderStatus>("/api/providers/status");
}

export async function fetchProviderBilling(refresh = false): Promise<ProviderBilling> {
  return fetchJson<ProviderBilling>(`/api/providers/billing${refresh ? "?refresh=true" : ""}`);
}

export async function fetchAnalyses(params?: {
  polymarket_id?: string;
  q?: string;
  state?: AnalysisFilter;
  template?: string;
  limit?: number;
  offset?: number;
}): Promise<Schema<"AnalysisListResponse">> {
  const searchParams = new URLSearchParams();
  if (params?.q) searchParams.set("q", params.q);
  if (params?.state) searchParams.set("state", params.state);
  if (params?.template) searchParams.set("template", params.template);
  if (params?.polymarket_id) {
    searchParams.set("polymarket_id", params.polymarket_id);
  }
  if (params?.limit) {
    searchParams.set("limit", String(params.limit));
  }
  if (params?.offset) {
    searchParams.set("offset", String(params.offset));
  }
  const suffix = searchParams.toString() ? `?${searchParams.toString()}` : "";
  return fetchJson<Schema<"AnalysisListResponse">>(`/api/analyses${suffix}`);
}

export async function fetchAnalysis(id: string | number): Promise<AnalysisDetail> {
  return fetchJson<AnalysisDetail>(`/api/analyses/${id}`);
}

export async function fetchAnalysisProgress(
  id: string | number,
): Promise<AnalysisProgressPayload> {
  return fetchJson<AnalysisProgressPayload>(`/api/analyses/${id}/progress`);
}

export async function createManualAnalysis(
  payload: ManualAnalysisPayload,
): Promise<QueuedAnalysisResponse> {
  return fetchJson<QueuedAnalysisResponse>("/api/analyses/manual", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
}

export async function fetchMarketLinkCandidates(customClaim: string): Promise<MarketLinkCandidates> {
  return fetchJson<MarketLinkCandidates>("/api/markets/link-candidates", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ custom_claim: customClaim }),
  });
}

export async function fetchJournal(id: string | number): Promise<Schema<"JournalResponse">> {
  return fetchJson<Schema<"JournalResponse">>(`/api/analyses/${id}/journal`);
}

export async function saveBeforeJournal(
  id: string | number,
  payload: Schema<"JournalBeforeRequest">,
): Promise<JournalEvent> {
  return fetchJson<JournalEvent>(`/api/analyses/${id}/journal/before`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
}

export async function saveAfterJournal(
  id: string | number,
  payload: Schema<"JournalAfterRequest">,
): Promise<JournalEvent> {
  return fetchJson<JournalEvent>(`/api/analyses/${id}/journal/after`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
}

export async function rerunAnalysis(
  id: string | number,
): Promise<QueuedAnalysisResponse> {
  return fetchJson<QueuedAnalysisResponse>(`/api/analyses/${id}/rerun`, {
    method: "POST",
  });
}

export async function fetchPublicMarkets(params?: {
  q?: string;
  view?: string;
  limit?: number;
  cursor?: string;
}): Promise<PublicMarketList> {
  const searchParams = new URLSearchParams();
  if (params?.q) {
    searchParams.set("q", params.q);
  }
  if (params?.view) {
    searchParams.set("view", params.view);
  }
  if (params?.limit) {
    searchParams.set("limit", String(params.limit));
  }
  if (params?.cursor) {
    searchParams.set("cursor", params.cursor);
  }
  const suffix = searchParams.toString() ? `?${searchParams.toString()}` : "";
  return fetchJson<PublicMarketList>(`/api/markets/discover${suffix}`);
}

export async function fetchPublicMarket(polymarketId: string): Promise<PublicMarket> {
  return fetchJson<PublicMarket>(`/api/markets/remote/${encodeURIComponent(polymarketId)}`);
}

export async function fetchCalibrationScoreboard(): Promise<CalibrationScoreboard> {
  return fetchJson<CalibrationScoreboard>("/api/calibration/scoreboard");
}

export async function refreshCalibrationOutcomes(): Promise<OutcomeRefreshSummary> {
  return fetchJson<OutcomeRefreshSummary>("/api/calibration/refresh", {
    method: "POST",
  });
}
