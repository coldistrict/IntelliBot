"use client";

import Link from "next/link";
import { useRouter, useSearchParams } from "next/navigation";
import { useEffect, useMemo, useRef, useState } from "react";
import { Bookmark, ChevronDown, RefreshCw, Search, SlidersHorizontal, X } from "lucide-react";
import { createManualAnalysis, fetchPublicMarkets, PublicMarket } from "@/lib/api";
import { analysisPath, marketPath } from "@/lib/routes";
import { cn } from "@/lib/utils";
import { DataState } from "@/components/ui/data-state";
import { Panel } from "@/components/ui/panel";
import { compactCurrency, formatCurrency, formatDate, formatPercent, marketYesMidpoint } from "./market-format";
import { calculateHighChanceReturn, DEFAULT_RETURN_SETTINGS, ReturnSettings } from "./high-chance-return";
import { HighChanceReturnCard } from "./high-chance-return-card";
import { ResearchEdgeSignalCard } from "./research-edge-signal";
import { MarketImage, PriceChange, SaveMarket, useSavedMarkets } from "./market-tools";

const views = [
  ["trending", "Trending"], ["popular", "Popular"], ["liquidity", "High liquidity"],
  ["closing_soon", "Closing soon"], ["newest", "New"], ["saved", "Saved"],
] as const;
const PAGE_SIZE = 70;
const columns = "sm:grid-cols-[minmax(0,1fr)_5rem_6rem_8.5rem] lg:grid-cols-[minmax(0,1fr)_5rem_5rem_6rem_6rem_7rem_8.5rem]";
type Signal = "all" | "higher_chance" | "research_edge";

function ReturnFilters({ settings, change }: { settings: ReturnSettings; change: (next: ReturnSettings) => void }) {
  return (
    <details className="group open:mt-2 open:w-full">
      <summary className="quiet-action cursor-pointer list-none">
        <SlidersHorizontal size={15} />Return settings<ChevronDown className="transition group-open:rotate-180" size={14} />
      </summary>
      <div className="mt-4 grid gap-4 sm:grid-cols-3">
        {([
          ["stake", "Stake", "$", 1], ["minimumProbability", "Minimum implied chance", "%", 50],
          ["minimumProfit", "Minimum estimated profit", "$", 0],
        ] as const).map(([field, label, unit, min]) => {
          const chance = field === "minimumProbability";
          const initial = chance ? Number((settings[field] * 100).toFixed(1)) : settings[field];
          return (
            <label key={field} className="space-y-1 text-xs font-medium text-slateText">
              <span>{label} ({unit})</span>
              <input className="field-control invalid:border-ember" type="number" aria-label={label}
                defaultValue={initial} required min={min} max={chance ? 99.9 : undefined} step={chance ? 0.1 : 0.01}
                onBlur={(event) => { event.target.value = String(initial); }}
                onChange={(event) => {
                  if (!event.target.validity.valid) return;
                  const value = event.target.valueAsNumber;
                  change({ ...settings, [field]: chance ? value / 100 : value });
                }} />
            </label>
          );
        })}
      </div>
      <p className="mt-3 text-xs leading-5 text-slateText">Higher-chance matches use the midpoint, the best ask, a maximum 5-point spread and a 1% execution allowance. You could lose the entire stake.</p>
    </details>
  );
}

export function MarketBrowserClient() {
  const router = useRouter();
  // The address holds the view and the search, so Back, reload and shared links all agree.
  const address = useSearchParams();
  const query = (address.get("q") ?? "").slice(0, 200).trim();
  const view = views.find(([key]) => key === address.get("view"))?.[0] ?? "trending";
  const bookmarks = useSavedMarkets();
  const [input, setInput] = useState(query);
  const [signal, setSignal] = useState<Signal>("all");
  const [settings, setSettings] = useState(DEFAULT_RETURN_SETTINGS);
  const [items, setItems] = useState<PublicMarket[]>([]);
  const [next, setNext] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadingMore, setLoadingMore] = useState(false);
  const [revision, setRevision] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string>();
  const [analyzing, setAnalyzing] = useState<string>();
  const generation = useRef(0);
  const saved = view === "saved" && !query;

  function show(nextView: string, nextQuery: string) {
    const params = new URLSearchParams();
    if (nextQuery) params.set("q", nextQuery);
    if (nextView !== "trending") params.set("view", nextView);
    window.history.replaceState(null, "", "/markets" + (params.size ? "?" + params : ""));
    setInput(nextQuery);
  }

  useEffect(() => { setInput(query); setSignal("all"); }, [query, view]);

  useEffect(() => {
    const request = ++generation.current;
    setItems([]);
    setNext(null);
    setError(null);
    setLoading(!saved);
    setLoadingMore(false);
    if (saved) return;
    fetchPublicMarkets({ q: query || undefined, view, limit: PAGE_SIZE })
      .then((page) => {
        if (request !== generation.current) return;
        setItems(page.items);
        setNext(page.next_cursor ?? null);
      })
      .catch((err) => { if (request === generation.current) setError(err.message); })
      .finally(() => { if (request === generation.current) setLoading(false); });
    return () => { generation.current = request + 1; };
  }, [query, view, revision, saved]);

  async function loadMore() {
    if (next == null || loadingMore) return;
    const request = generation.current;
    setLoadingMore(true);
    setError(null);
    try {
      const page = await fetchPublicMarkets({ q: query || undefined, view, limit: PAGE_SIZE, cursor: next });
      if (request !== generation.current) return;
      setItems((current) => Array.from(new Map([...current, ...page.items].map((item) => [item.polymarket_id, item])).values()));
      setNext(page.next_cursor ?? null);
    } catch (err) {
      if (request === generation.current) setError(err instanceof Error ? err.message : "Unable to load more markets.");
    } finally {
      if (request === generation.current) setLoadingMore(false);
    }
  }

  async function analyze(market: PublicMarket) {
    setAnalyzing(market.polymarket_id);
    setActionError(undefined);
    try {
      const response = await createManualAnalysis({ include_premium: false, polymarket_market_id: market.polymarket_id });
      router.push(analysisPath(response.request.id));
    } catch (err) {
      setActionError(err instanceof Error ? err.message : "Unable to start the analysis.");
      setAnalyzing(undefined);
    }
  }

  const rows = useMemo(() => items.map((market) => ({ market, result: calculateHighChanceReturn(market, settings) })), [items, settings]);
  const higher = rows.filter(({ result }) => result.qualifies);
  const edge = rows.filter(({ market }) => market.research_edge_signal.status === "favorable");
  const visible = signal === "all" ? rows : signal === "higher_chance" ? higher : edge;
  const retry = () => setRevision((v) => v + 1);
  const returnSettings = {
    stake: String(settings.stake), chance: String(settings.minimumProbability * 100), profit: String(settings.minimumProfit),
  };

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <h1 className="page-title">Markets</h1>
        <form role="search" className="flex w-full items-center gap-2 sm:w-[440px]" onSubmit={(event) => {
          event.preventDefault();
          const search = input.trim();
          show(saved ? "trending" : view, search);
          setSignal("all");
          if (query === search) retry();
        }}>
          <div className="relative flex-1">
            <Search size={17} className="absolute left-3 top-3 text-slateText" aria-hidden />
            <input className="field-control pl-10 pr-10" aria-label="Search" placeholder="Search markets…" maxLength={200}
              value={input} onChange={(event) => setInput(event.target.value)} />
            {(query || input) && <button aria-label="Clear" type="button" className="icon-button absolute right-1 top-[3px]"
              onClick={() => show(view, "")}><X size={16} /><span className="sr-only">Clear</span></button>}
          </div>
          <button className="primary-action">Search</button>
        </form>
      </div>
      <Panel className="overflow-hidden p-0">
        <div className="flex items-center justify-between gap-1 border-b border-line p-3 sm:p-4">
          <select aria-label="Market view" className="field-control flex-1 sm:hidden"
            value={query ? "search" : view} onChange={(event) => {
              show(event.target.value, ""); setSignal("all");
            }}>
            {query && <option value="search" disabled>Search results</option>}
            {views.map(([key, name]) => <option key={key} value={key}>{name}</option>)}
          </select>
          <div className="hidden flex-wrap gap-1 sm:flex">
            {views.map(([value, label]) => (
              <button key={value} type="button" aria-pressed={view === value && !query}
                className={cn("filter-chip", view === value && !query ? "filter-chip-active" : "filter-chip-idle")}
                onClick={() => { show(value, ""); setSignal("all"); }}>
                {value === "saved" && <Bookmark size={15} />}{label}
                {value === "saved" && bookmarks.saved.length > 0 && <span>{bookmarks.saved.length}</span>}
              </button>
            ))}
          </div>
          {!saved && <button className="icon-button" aria-label="Refresh markets" disabled={loading} onClick={retry}>
            <RefreshCw size={16} className={loading ? "animate-spin" : ""} /></button>}
        </div>
        {bookmarks.error && <p role="alert" className="px-5 py-3 text-sm text-ember">Browser storage is unavailable.</p>}
        {saved ? bookmarks.saved.length ? (
          <div className="divide-y divide-line">
            {bookmarks.saved.map((market) => (
              <article key={market.polymarket_id} className="flex items-center gap-3 px-5 py-4">
                <MarketImage market={market} />
                <Link className="flex-1 text-sm font-semibold hover:text-brand" href={marketPath(market.polymarket_id)}>{market.title}</Link>
                <SaveMarket list={bookmarks} market={market} />
              </article>
            ))}
          </div>
        ) : <DataState className="p-6" variant="empty" title="No saved markets" note="Use the bookmark on any market to save it in this browser." /> : (
          <>
            <div className="flex flex-wrap items-start justify-between gap-2 px-3 py-3 has-[details[open]]:block sm:px-5 sm:py-4">
              <select aria-label="Filter markets" className="field-control min-w-0 flex-1 py-2 text-xs sm:hidden"
                value={signal} onChange={(event) => setSignal(event.target.value as Signal)}>
                <option value="all">All markets ({items.length})</option>
                <option value="higher_chance">Higher chance ({higher.length})</option>
                <option value="research_edge">Research edge ({edge.length})</option>
              </select>
              <div className="hidden flex-wrap items-center gap-4 text-[13px] font-medium sm:flex">
                {([
                  ["all", "All markets", rows.length],
                  ["higher_chance", "Higher-chance only", higher.length],
                  ["research_edge", "Research edge only", edge.length],
                ] as const).map(([value, label, count]) => (
                  <button type="button" key={value} aria-label={label} aria-pressed={value === signal}
                    onClick={() => setSignal(value)} className={cn("flex min-h-8 items-center gap-1.5 hover:text-brand", value === signal ? "text-brand" : "text-slateText")}>
                    {label}<span className={cn("rounded-md px-1.5 py-0.5 text-xs", value === signal ? "bg-blue-50" : "bg-slate-100")}>{loading || (error && !items.length) ? "—" : count}</span>
                  </button>
                ))}
              </div>
              <ReturnFilters settings={settings} change={setSettings} />
            </div>
            <p className="px-4 pb-3 text-xs text-slateText sm:px-5">{view === "closing_soon" && !query && "Starts with markets closing at least two days from now. "}Open a market for prices and rules. Analyze starts a run that may incur API charges.</p>
            <p aria-live="polite" className={cn("text-xs text-slateText", query || signal !== "all" ? "px-5 pb-4" : "sr-only")}>
              {query && <span>Results for “{query}” · </span>}
              {loading ? "Loading markets" : error && !items.length ? "Market list unavailable"
                : signal !== "all" ? `${visible.length} matching of ${items.length} loaded`
                : `${items.length}${next != null ? "+" : ""} markets loaded`}
            </p>
            {error && <DataState variant="error" className="m-5" title={next != null ? "Loading more markets failed" : "Markets cannot be loaded"} note={error} onRetry={next != null ? loadMore : retry} />}
            {actionError && <DataState variant="error" className="sticky top-20 z-10 mx-5 bg-red-50" title="Could not start the analysis" note={actionError} />}
            {loading ? <DataState className="p-6" variant="loading" note="Loading open Yes/No markets…" /> : visible.length ? (
              <>
                <div className={cn("list-heading hidden items-center gap-3 border-y border-line bg-canvas px-5 py-3 sm:grid", columns)}>
                  <span>Market</span><span>Yes</span><span className="hidden lg:block">24h</span>
                  <span>24h volume</span><span className="hidden lg:block">Liquidity</span><span className="hidden lg:block">Ends</span><span />
                </div>
                {visible.map(({ market, result }) => {
                  const id = market.polymarket_id;
                  const checked = market.research_edge_signal.status !== "analysis_needed";
                  const href = marketPath(id, returnSettings);
                  return (
                    <article key={id} className="border-b border-line px-4 py-4 last:border-0 hover:bg-slate-50/60 sm:px-5">
                      <div className={cn("grid items-center gap-3 text-[13px]", columns)}>
                        <div className="flex min-w-0 items-center gap-3 break-words">
                          <MarketImage market={market} />
                          <div className="min-w-0">
                            <Link prefetch={false} href={href} className="text-sm font-semibold leading-5 hover:text-brand">{market.title}</Link>
                            <div className="mt-1 flex flex-wrap gap-x-2 text-xs text-slateText">
                              {market.category && <span>{market.category}</span>}
                              {result.qualifies && <span className="font-medium text-amber-700">Higher chance · {result.side?.toUpperCase()}</span>}
                              {market.research_edge_signal.status === "favorable" && <span className="text-pine">Research edge</span>}
                            </div>
                          </div>
                        </div>
                        <div className="flex items-center justify-between gap-3 sm:contents">
                          <span className="font-semibold tabular-nums text-brand"><span className="sm:hidden">Yes </span>{formatPercent(marketYesMidpoint(market))}</span>
                          <span className="sm:hidden lg:block"><PriceChange value={market.change_24h} /></span>
                          <span className="tabular-nums text-slateText">{compactCurrency(market.volume_24h)}<span className="sm:hidden"> vol.</span></span>
                          <span className="hidden tabular-nums text-slateText lg:block">{formatCurrency(market.liquidity)}</span>
                          <span className="hidden text-slateText lg:block">{formatDate(market.expiry_at)}</span>
                        </div>
                        <div className="flex items-center justify-end gap-1.5">
                          <SaveMarket market={market} list={bookmarks} />
                          <button className="secondary-action min-h-9 w-full px-3 text-xs sm:w-24" disabled={!!analyzing || market.status !== "active"} onClick={() => void analyze(market)}>
                            {analyzing === id ? "Starting…" : checked ? "Reanalyze" : "Analyze"}
                          </button>
                        </div>
                      </div>
                      {(signal === "higher_chance" || checked) && <div className="mt-3 grid gap-3 sm:ml-[52px]">
                        {signal === "higher_chance" && <HighChanceReturnCard result={result} settings={settings} compact />}
                        {checked && <ResearchEdgeSignalCard signal={market.research_edge_signal} compact />}
                      </div>}
                    </article>
                  );
                })}
              </>
            ) : !error && <DataState variant="empty" className="px-5" note={
              items.length ? "No loaded market matches this filter."
                : next != null ? "No Yes/No markets found yet. Load more to keep looking." : "No markets matched this view."
            } action={items.length ? <button onClick={() => setSignal("all")} className="text-link">Clear filter</button> : undefined} />}
            {next != null && !error && <div className="p-4 text-center">
              <button className="secondary-action" type="button" disabled={loadingMore} onClick={() => void loadMore()}>
                {loadingMore ? "Loading more…" : `Load more (${items.length} loaded)`}
              </button>
            </div>}
          </>
        )}
      </Panel>
    </div>
  );
}
