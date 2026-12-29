"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useCallback, useState } from "react";
import { ArrowLeft, ArrowUpRight, FileText, History, RefreshCw, Sparkles } from "lucide-react";
import { createManualAnalysis, fetchAnalyses, fetchPublicMarket } from "@/lib/api";
import { analysisPath } from "@/lib/routes";
import { useResource } from "@/lib/use-resource";
import { Badge } from "@/components/ui/badge";
import { DataState } from "@/components/ui/data-state";
import { Panel } from "@/components/ui/panel";
import { compactCurrency, formatDate, formatPercent, marketNoMidpoint } from "./market-format";
import { calculateHighChanceReturn, DEFAULT_RETURN_SETTINGS, ReturnSettings } from "./high-chance-return";
import { HighChanceReturnCard } from "./high-chance-return-card";
import { ResearchEdgeSignalCard } from "./research-edge-signal";
import { MarketImage, SaveMarket, useSavedMarkets } from "./market-tools";
import { PriceChart } from "./price-chart";

export function MarketDetailClient({
  polymarketId, initialReturnSettings = DEFAULT_RETURN_SETTINGS,
}: { polymarketId: string; initialReturnSettings?: ReturnSettings }) {
  const router = useRouter();
  const bookmarks = useSavedMarkets();
  const [starting, setStarting] = useState(false);
  const [actionError, setActionError] = useState<string>();
  const load = useCallback(() => fetchPublicMarket(polymarketId), [polymarketId]);
  const prior = useCallback(() => fetchAnalyses({ polymarket_id: polymarketId, limit: 5 }), [polymarketId]);
  const { data: market, error, loading, refresh, updated } = useResource(load, 60_000);
  const history = useResource(prior, 60_000);
  const runs = history.data?.items ?? [];
  const running = runs.find((run) => run.status === "running" || run.status === "queued");

  async function analyze() {
    setStarting(true);
    setActionError(undefined);
    try {
      const result = await createManualAnalysis({ include_premium: false, polymarket_market_id: polymarketId });
      router.push(analysisPath(result.request.id));
    } catch (err) {
      setActionError(err instanceof Error ? err.message : "Could not start analysis.");
      setStarting(false);
    }
  }

  const back = <Link href="/markets" className="text-link"><ArrowLeft size={15} />Back to markets</Link>;
  if (!market || error) {
    return (
      <div className="space-y-5">
        {back}
        {error ? <DataState variant="error" title="Market unavailable" note={error} onRetry={refresh} />
          : <Panel><DataState variant="loading" note="Loading market…" /></Panel>}
      </div>
    );
  }
  const cached = Boolean(market.cached_at);
  const ended = market.expiry_at && new Date(market.expiry_at).getTime() <= Date.now();
  const open = !cached && !ended && market.status === "active";
  const resolved = market.description ?? market.rules_text;
  return (
    <div className="space-y-5">
      <div className="flex items-center justify-between">
        {back}
        <div className="flex items-center gap-2 text-xs text-slateText">
          {updated && !cached && <span>Updated {updated.toLocaleTimeString([], {hour: "numeric", minute: "2-digit"})}</span>}
          <button type="button" aria-label="Refresh market" className="icon-button" onClick={refresh} disabled={loading}><RefreshCw size={15} className={loading ? "animate-spin" : ""} /></button>
        </div>
      </div>
      {cached && <p role="status" className="rounded-xl bg-amber-50 p-4 text-sm text-amber-deep">The live feed is unavailable. Showing a saved snapshot from {formatDate(market.cached_at)}.</p>}
      <div className="flex items-center gap-3 sm:gap-4">
        <MarketImage market={market} className="size-12 rounded-xl sm:size-14" />
        <div className="min-w-0 flex-1">
          <div className="mb-1.5 flex items-center gap-2 text-xs text-slateText">
            <Badge variant={open ? "yes" : "muted"}>{cached ? "Saved snapshot" : open ? "Open" : "Closed"}</Badge>
            {market.category}
          </div>
          <h1 className="page-title break-words">{market.title}</h1>
        </div>
        <SaveMarket list={bookmarks} market={market} />
      </div>
      {bookmarks.error && <p role="alert" className="text-sm text-ember">Browser storage is unavailable.</p>}
      <div className="grid items-start gap-5 lg:grid-cols-[minmax(0,1.8fr)_minmax(300px,1fr)]">
        <div className="contents lg:block lg:min-w-0 lg:space-y-5">
          <Panel className="flex flex-col gap-6 p-4 sm:p-6">
            <PriceChart market={market} refreshKey={updated?.getTime()} />
            <dl className="grid grid-cols-2 gap-4 border-t border-line pt-5 sm:grid-cols-4">
              {[
                ["No midpoint", formatPercent(marketNoMidpoint(market))],
                ["24h volume", compactCurrency(market.volume_24h)],
                ["Liquidity", compactCurrency(market.liquidity)],
                ["Ends", formatDate(market.expiry_at)],
              ].map(([label, value]) => (
                <div key={label}><dt className="section-label">{label}</dt><dd className="mt-1 text-sm font-semibold">{value}</dd></div>
              ))}
            </dl>
          </Panel>
          <Panel className="order-last space-y-4 p-5 sm:p-6 lg:order-none">
            <h2 className="panel-title flex items-center gap-2"><FileText size={18} className="text-brand" />Resolution rules</h2>
            <p className="whitespace-pre-wrap break-words text-sm leading-7 text-ink/80">{resolved || "No resolution rules were returned for this market."}</p>
            {market.rules_text && market.rules_text !== resolved &&
              <p className="break-words text-sm leading-6 text-slateText">{market.rules_text}</p>}
            {market.url && <a className="text-link" href={market.url} rel="noopener noreferrer" target="_blank">
              Open on Polymarket <ArrowUpRight size={15} /></a>}
          </Panel>
        </div>
        <aside className="min-w-0 space-y-5">
          <Panel className="space-y-4 p-5">
            <h2 className="panel-title">Market prices</h2>
            <div className="grid grid-cols-2 gap-3">
              <div className="rounded-xl bg-emerald-50 p-3 text-pine">
                <p className="text-xs font-medium">Yes ask</p><p className="mt-1 text-xl font-semibold">{formatPercent(market.yes_ask)}</p>
              </div>
              <div className="rounded-xl bg-rose-50 p-3 text-ember">
                <p className="text-xs font-medium">No ask</p><p className="mt-1 text-xl font-semibold">{formatPercent(market.no_ask)}</p>
              </div>
            </div>
            <div className="flex flex-wrap justify-between gap-2 text-xs text-slateText"><span>Spread {formatPercent(market.spread)}</span><span>Market ID {market.polymarket_id}</span></div>
            {running ? <Link href={analysisPath(running.id)} className="primary-action w-full">Open active analysis</Link> :
              <button type="button" onClick={() => void analyze()} className="primary-action w-full" disabled={!open || starting || (history.loading && !history.data)}>
                <Sparkles size={16} />{cached ? "Live prices unavailable" : !open ? "Market closed" : starting ? "Starting…" : "Analyze this market"}
              </button>}
            {open && !running && <p className="text-xs leading-5 text-slateText">Running an analysis may incur provider charges.</p>}
            {actionError && <p role="alert" className="text-sm text-ember">{actionError}</p>}
            {history.error && <p role="status" className="text-sm text-slateText">Prior research for this market could not be loaded.</p>}
            {runs.length > 0 && <div className="border-t border-line pt-4">
              <h3 className="flex items-center gap-2 text-sm"><History size={16} />Already analyzed</h3>
              {runs.map((item) => (
                <Link key={item.id} href={analysisPath(item.id)} className="mt-3 flex items-center justify-between gap-2 text-sm hover:text-brand">
                  {formatDate(item.updated_at)}
                  <Badge variant={item.status === "complete" ? "yes" : item.status === "failed" ? "no" : "warning"}>{item.status}</Badge>
                </Link>
              ))}
            </div>}
          </Panel>
          {!cached && <ResearchEdgeSignalCard signal={market.research_edge_signal} />}
          {open && <HighChanceReturnCard result={calculateHighChanceReturn(market, initialReturnSettings)} settings={initialReturnSettings} />}
        </aside>
      </div>
    </div>
  );
}
