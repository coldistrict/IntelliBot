"use client";

import { useCallback, useEffect, useState } from "react";
import Link from "next/link";
import { RefreshCw } from "lucide-react";

import {
  CalibrationScoreboard,
  OutcomeRefreshSummary,
  fetchCalibrationScoreboard,
  refreshCalibrationOutcomes,
} from "@/lib/api";
import { analysisPath } from "@/lib/routes";
import { Badge } from "@/components/ui/badge";
import { DataState } from "@/components/ui/data-state";
import { Panel } from "@/components/ui/panel";
import { cn } from "@/lib/utils";

// Below this many head-to-head runs, a Brier comparison is noise, not signal.
const HEAD_TO_HEAD_MIN_RUNS = 5;
// Brier deltas smaller than this are treated as a tie.
const BRIER_DELTA_DEAD_BAND = 0.01;

function formatPercent(value: number | null | undefined) {
  if (value === null || value === undefined) {
    return "—";
  }
  return `${Math.round(value * 100)}%`;
}

function formatProbability(value: number | null | undefined) {
  if (value === null || value === undefined) {
    return "—";
  }
  const percent = value * 100;
  if (percent > 99 && percent < 100) {
    return ">99%";
  }
  if (percent > 0 && percent < 1) {
    return "<1%";
  }
  return `${percent.toFixed(0)}%`;
}

function formatBrier(value: number | null | undefined) {
  if (value === null || value === undefined) {
    return "—";
  }
  if (value > 0 && value < 0.001) {
    return "<0.001";
  }
  return value.toFixed(3);
}

function formatPnl(value: number | null | undefined) {
  if (value === null || value === undefined) {
    return "—";
  }
  const sign = value > 0 ? "+" : "";
  return `${sign}$${value.toFixed(2)}`;
}

function pnlTone(value: number | null | undefined) {
  if (value === null || value === undefined || value === 0) {
    return "text-ink/60";
  }
  return value > 0 ? "text-pine" : "text-ember";
}

function formatLabel(value: string | null | undefined) {
  if (!value) {
    return "—";
  }
  return value.replaceAll("_", " ");
}

export function ScoreboardClient() {
  const [scoreboard, setScoreboard] = useState<CalibrationScoreboard | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [hasLoaded, setHasLoaded] = useState(false);
  const [isRefreshing, setIsRefreshing] = useState(false);
  const [refreshNote, setRefreshNote] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const payload = await fetchCalibrationScoreboard();
      setScoreboard(payload);
      setError(null);
    } catch (loadError) {
      setError(loadError instanceof Error ? loadError.message : "Unable to load the scoreboard.");
    } finally {
      setHasLoaded(true);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  async function handleRefresh() {
    setIsRefreshing(true);
    setRefreshNote(null);
    try {
      const summary: OutcomeRefreshSummary = await refreshCalibrationOutcomes();
      const parts = [
        `${summary.markets_checked} market(s) checked`,
        `${summary.newly_resolved} newly resolved`,
        `${summary.still_open} still open`,
      ];
      if (summary.lookup_failures > 0) {
        parts.push(`${summary.lookup_failures} lookup failure(s)`);
      }
      setRefreshNote(parts.join(" · "));
      await load();
    } catch (refreshError) {
      setRefreshNote(
        refreshError instanceof Error ? refreshError.message : "Outcome refresh failed.",
      );
    } finally {
      setIsRefreshing(false);
    }
  }

  if (error) {
    return (
      <Panel className="p-7">
        <p className="eyebrow">Scoreboard</p>
        <DataState
          variant="error"
          title="The scoreboard cannot be loaded"
          note={error}
          onRetry={() => void load()}
          className="mt-4"
        />
      </Panel>
    );
  }

  const summary = scoreboard?.summary;
  const hasResolved = (summary?.resolved_runs ?? 0) > 0;
  const headToHeadRuns = summary?.head_to_head_runs ?? 0;
  const headToHeadDelta =
    summary &&
    summary.head_to_head_model_brier !== null &&
    summary.head_to_head_model_brier !== undefined &&
    summary.head_to_head_market_brier !== null &&
    summary.head_to_head_market_brier !== undefined
      ? summary.head_to_head_market_brier - summary.head_to_head_model_brier
      : null;
  const headToHeadNote =
    headToHeadDelta === null
      ? "Needs resolved runs with a market prior"
      : headToHeadRuns < HEAD_TO_HEAD_MIN_RUNS
        ? `Too few runs to judge — ${headToHeadRuns} of ${HEAD_TO_HEAD_MIN_RUNS} head-to-head runs needed`
        : Math.abs(headToHeadDelta) < BRIER_DELTA_DEAD_BAND
          ? `Dead even with the market across ${headToHeadRuns} runs`
          : headToHeadDelta > 0
            ? `Model is beating the market price across ${headToHeadRuns} runs`
            : `Market price is still more accurate across ${headToHeadRuns} runs`;
  const unlinkedRuns = summary?.unlinked_runs ?? 0;

  return (
    <div className="space-y-6">
      <section className="flex flex-wrap items-center justify-between gap-4">
        <div className="space-y-1.5">
          <h1 className="page-title">Scoreboard</h1>
          <p className="page-intro">Forecast accuracy against resolved markets and simulated results at $100 per lean.</p>
        </div>
        <button type="button" onClick={handleRefresh} disabled={isRefreshing} className="secondary-action">
          <RefreshCw size={16} className={isRefreshing ? "animate-spin" : ""} />
          {isRefreshing ? "Checking resolutions…" : "Check for resolutions"}
        </button>
        {refreshNote && <p role="status" className="w-full text-sm text-slateText">{refreshNote}</p>}
      </section>

      <section className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
        <Panel className="p-4">
          <p className="section-label">Resolved runs</p>
          <p className="stat-number mt-2">{!hasLoaded ? "—" : summary?.resolved_runs ?? 0}</p>
          <p className="mt-1 text-sm text-ink/60">
            {summary?.pending_runs ?? 0} awaiting resolution · {summary?.unlinked_runs ?? 0} without
            a linked market
          </p>
        </Panel>
        <Panel className="p-4">
          <p className="section-label">Model vs market (Brier)</p>
          <p className="stat-number mt-2">
            {formatBrier(summary?.head_to_head_model_brier)}
            <span className="text-base font-normal text-ink/60">
              {" "}
              vs {formatBrier(summary?.head_to_head_market_brier)}
            </span>
          </p>
          <p className="mt-1 text-sm text-ink/60">{headToHeadNote}</p>
        </Panel>
        <Panel className="p-4">
          <p className="section-label">Direction hit rate</p>
          <p className="stat-number mt-2">
            {formatPercent(summary?.direction_hit_rate)}
          </p>
          <p className="mt-1 text-sm text-ink/60">
            {summary?.direction_calls ?? 0} directional calls scored
          </p>
        </Panel>
        <Panel className="p-4">
          <p className="section-label">Virtual P&amp;L</p>
          <p
            className={cn(
              "mt-2 text-3xl font-semibold leading-none tracking-tight tabular-nums",
              pnlTone(summary?.total_pnl),
            )}
          >
            {!hasLoaded ? "—" : formatPnl(summary?.total_pnl ?? 0)}
          </p>
          <p className="mt-1 text-sm text-ink/60">
            {summary?.trade_count ?? 0} simulated trades · {summary?.trade_wins ?? 0} won ·{" "}
            {summary?.roi_per_trade !== null && summary?.roi_per_trade !== undefined
              ? `${(summary.roi_per_trade * 100).toFixed(1)}% per trade`
              : "no trades yet"}
          </p>
        </Panel>
      </section>

      {summary && (
        <Panel className="space-y-5 p-5 sm:p-6">
          <div>
            <h2 className="panel-title">Brier scores</h2>
            <p className="page-intro mt-1">Lower scores mean more accurate forecasts. Always forecasting 50% scores 0.25. Sample sizes vary by row.</p>
          </div>
          <div className="space-y-4">
            {([
              ["Model · all forecasts", summary.avg_model_brier, summary.scored_runs],
              ["Model · blind read", summary.avg_blind_brier, summary.blind_runs],
              ...(summary.earlier_blind_runs
                ? [["Model · earlier blind read", summary.avg_earlier_blind_brier, summary.earlier_blind_runs] as const] : []),
              ["Model · head-to-head", summary.head_to_head_model_brier, summary.head_to_head_runs],
              ["Market · head-to-head", summary.head_to_head_market_brier, summary.head_to_head_runs],
              ["You · before research", summary.avg_user_before_brier, summary.user_before_runs],
              ["You · after research", summary.avg_user_after_brier, summary.user_after_runs],
            ] as const).map(([label, score, count]) => (
              <div key={label} className="grid grid-cols-[1fr_auto_auto] items-center gap-3 text-[13px] tabular-nums sm:grid-cols-[11rem_minmax(0,1fr)_4rem_5rem] sm:gap-5">
                <p className="font-medium">{label}</p>
                <div aria-hidden className="relative hidden h-2 rounded-full bg-slate-100 sm:block">
                  <span className="absolute -top-1 left-1/4 h-4 border-l border-dashed border-slate-400" />
                  <div className={cn("h-full rounded-full", label.startsWith("Market") ? "bg-slate-500" : label.startsWith("You") ? "bg-pine" : "bg-brand")}
                    style={{ width: `${(score ?? 0) * 100}%` }} />
                </div>
                <span className="text-right font-semibold">{formatBrier(score)}</span>
                <span className="text-right text-xs text-slateText">{count ?? 0} {count === 1 ? "run" : "runs"}</span>
              </div>
            ))}
          </div>
          <div className="flex flex-wrap gap-x-6 gap-y-2 border-t border-line pt-4 text-[13px] text-slateText">
            <span>{summary.published_forecasts} eligible forecasts</span>
            <span>{summary.distinct_markets} distinct markets</span>
            <span>{summary.repeated_forecasts} repeated forecasts</span>
            <span>{summary.unknown_forecasts} excluded or unclassified attempts</span>
          </div>
        </Panel>
      )}

      {hasLoaded && unlinkedRuns > 0 ? (
        <Panel className="flex flex-wrap items-center justify-between gap-3 p-4">
          <p className="max-w-3xl text-sm leading-6 text-ink/60">
            <span className="font-semibold text-ink">
              {unlinkedRuns} run{unlinkedRuns === 1 ? "" : "s"} can never be scored
            </span>{" "}
            because they have no linked market.
          </p>
          <Link href="/markets" className="secondary-action shrink-0">
            Browse markets
          </Link>
        </Panel>
      ) : null}

      {!hasLoaded ? (
        <Panel className="p-7">
          <DataState variant="loading" note="Loading the scoreboard…" />
        </Panel>
      ) : !hasResolved ? (
        <Panel className="p-7">
          <p className="section-label">No resolved markets yet</p>
          <p className="mt-3 max-w-3xl text-sm leading-7 text-ink/60">
            Run analyses against live Polymarket markets, then come back after they resolve. Use
            “Check for resolutions” any time — once a market closes with a final outcome, the run is
            scored here automatically. Custom claims without a linked market cannot be scored.
          </p>
        </Panel>
      ) : (
        <>
          <Panel className="p-5">
            <div className="border-b border-black/10 pb-3">
              <p className="section-label">Calibration</p>
              <h3 className="panel-title mt-1.5">
                Forecasts and actual outcomes
              </h3>
            </div>
            <div className="overflow-x-auto">
              <table className="data-table mt-2 min-w-[34rem]">
                <thead>
                  <tr>
                    <th>Forecast bucket</th>
                    <th>Runs</th>
                    <th>Avg forecast</th>
                    <th>Actually resolved YES</th>
                  </tr>
                </thead>
                <tbody>
                  {scoreboard?.buckets.map((bucket) => (
                    <tr key={bucket.label}>
                      <td className="font-semibold text-ink">{bucket.label}</td>
                      <td className="text-ink/70">{bucket.count}</td>
                      <td className="text-ink/70">{formatProbability(bucket.avg_p_hat)}</td>
                      <td className="text-ink/70">
                        {formatPercent(bucket.actual_yes_rate)}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </Panel>

          <section className="grid gap-3 lg:grid-cols-2">
            <Panel className="p-5">
              <div className="border-b border-black/10 pb-3">
                <p className="section-label">By template</p>
              </div>
              <SliceTable slices={scoreboard?.template_slices ?? []} />
            </Panel>
            <Panel className="p-5">
              <div className="border-b border-black/10 pb-3">
                <p className="section-label">By confidence</p>
              </div>
              <SliceTable slices={scoreboard?.confidence_slices ?? []} />
            </Panel>
          </section>

          <Panel className="p-5">
            <div className="border-b border-black/10 pb-3">
              <p className="section-label">Resolved runs</p>
              <h3 className="panel-title mt-1.5">Every scored call</h3>
            </div>
            <div className="overflow-x-auto">
              <table className="data-table mt-2 min-w-[56rem]">
                <thead>
                  <tr>
                    <th>Market</th>
                    <th>Model</th>
                    <th>Market price</th>
                    <th>Outcome</th>
                    <th>Hit</th>
                    <th>Brier</th>
                    <th>Trade</th>
                    <th>P&amp;L</th>
                  </tr>
                </thead>
                <tbody>
                  {scoreboard?.resolved.map((row) => (
                    <tr key={row.analysis_run_id}>
                      <td className="max-w-[22rem]">
                        <Link
                          href={analysisPath(row.analysis_request_id)}
                          className="font-semibold text-ink underline-offset-2 hover:underline"
                        >
                          {row.title}
                        </Link>
                        <p className="mt-0.5 text-xs text-ink/50">
                          {formatLabel(row.template)} · {formatLabel(row.recommendation_label)}{row.is_repeat ? " · repeat" : ""}
                        </p>
                      </td>
                      <td className="text-ink/70">{formatProbability(row.p_hat)}</td>
                      <td className="text-ink/70">
                        {formatProbability(row.market_mid_prob)}
                      </td>
                      <td>
                        <Badge variant={row.outcome === "yes" ? "yes" : "no"}>
                          {row.outcome.toUpperCase()}
                        </Badge>
                      </td>
                      <td>
                        {row.direction_hit === null || row.direction_hit === undefined ? (
                          <span className="text-ink/50">—</span>
                        ) : row.direction_hit ? (
                          <Badge variant="yes">Hit</Badge>
                        ) : (
                          <Badge variant="no">Miss</Badge>
                        )}
                      </td>
                      <td className="text-ink/70">{formatBrier(row.model_brier)}</td>
                      <td className="text-ink/70">
                        {row.trade_side
                          ? `${row.trade_side.toUpperCase()} @ ${formatProbability(row.trade_entry_price)}`
                          : "—"}
                      </td>
                      <td className={cn("font-semibold tabular-nums", pnlTone(row.trade_pnl))}>
                        {formatPnl(row.trade_pnl)}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </Panel>
        </>
      )}

      {hasLoaded && (scoreboard?.pending.length ?? 0) > 0 ? (
        <Panel className="p-5">
          <div className="border-b border-black/10 pb-3">
            <p className="section-label">Awaiting resolution</p>
            <h3 className="panel-title mt-1.5">
              Pending forecasts
            </h3>
          </div>
          <div className="divide-y divide-black/5">
            {scoreboard?.pending.map((row) => (
              <Link
                key={row.analysis_run_id}
                href={analysisPath(row.analysis_request_id)}
                className="flex flex-wrap items-center justify-between gap-3 py-3 transition hover:bg-black/[0.015]"
              >
                <div className="min-w-0">
                  <p className="font-semibold text-ink">{row.title}</p>
                  <p className="mt-0.5 text-xs text-ink/50">
                    {formatLabel(row.recommendation_label)}
                    {row.is_repeat ? " · repeat" : ""}
                    {row.market_expiry_at
                      ? ` · closes ${new Date(row.market_expiry_at).toLocaleDateString()}`
                      : ""}
                  </p>
                  {row.expired_unresolved ? <Badge variant="warning">expired · unresolved</Badge> : null}
                </div>
                <p className="text-sm font-semibold text-ink/70">
                  model {formatProbability(row.p_hat)}
                </p>
              </Link>
            ))}
          </div>
        </Panel>
      ) : null}
    </div>
  );
}

function SliceTable({
  slices,
}: {
  slices: Array<{
    key: string;
    resolved_runs: number;
    avg_model_brier: number | null;
    direction_hit_rate: number | null;
    trades: number;
    total_pnl: number;
  }>;
}) {
  if (!slices.length) {
    return <p className="py-4 text-sm leading-7 text-ink/60">No resolved runs in this view yet.</p>;
  }
  return (
    <div className="overflow-x-auto">
      <table className="data-table mt-2 min-w-[24rem]">
        <thead>
          <tr>
            <th>Slice</th>
            <th>Runs</th>
            <th>Brier</th>
            <th>Hit rate</th>
            <th>P&amp;L</th>
          </tr>
        </thead>
        <tbody>
          {slices.map((slice) => (
            <tr key={slice.key}>
              <td className="font-semibold capitalize text-ink">
                {formatLabel(slice.key)}
              </td>
              <td className="text-ink/70">{slice.resolved_runs}</td>
              <td className="text-ink/70">{formatBrier(slice.avg_model_brier)}</td>
              <td className="text-ink/70">{formatPercent(slice.direction_hit_rate)}</td>
              <td className={cn("font-semibold tabular-nums", pnlTone(slice.total_pnl))}>
                {formatPnl(slice.total_pnl)}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
