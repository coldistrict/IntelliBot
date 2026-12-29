"use client";

import Link from "next/link";
import { useCallback, useEffect, useRef, useState } from "react";
import { ArrowRight, ChartSpline, History, RefreshCw, Search, TrendingUp } from "lucide-react";

import { fetchAnalyses, fetchPublicMarkets, PublicMarket } from "@/lib/api";
import { marketPath } from "@/lib/routes";
import { useResource } from "@/lib/use-resource";
import { cn } from "@/lib/utils";
import { AnalysisRows } from "@/components/analysis/analysis-rows";
import { DataState } from "@/components/ui/data-state";
import { Panel } from "@/components/ui/panel";
import { compactCurrency, formatDate, formatPercent, marketYesMidpoint } from "@/components/markets/market-format";
import { MarketImage, PriceChange, SaveMarket, useSavedMarkets } from "@/components/markets/market-tools";
import { PriceChart } from "@/components/markets/price-chart";

async function trendingMarkets() {
  const { items } = await fetchPublicMarkets({ view: "trending", limit: 40 });
  const events = new Set<string>();
  // Show one contract per event. Start with active two-sided markets that
  // have a price series, avoiding an overview full of near-settled outcomes.
  const priced = items.filter((item) => marketYesMidpoint(item) != null);
  const moving = priced.filter((item) => {
    const yes = marketYesMidpoint(item)!;
    return item.yes_token_id && yes >= 0.03 && yes <= 0.97 && (item.spread ?? 1) <= 0.1;
  });
  return [...moving, ...priced, ...items].filter((item) => {
    const key = item.event_slug || item.polymarket_id;
    if (events.has(key)) return false;
    events.add(key);
    return true;
  }).slice(0, 5);
}

function MarketSearch() {
  const search = useRef<HTMLInputElement>(null);
  useEffect(() => {
    function focus(event: KeyboardEvent) {
      if (event.key === "/" && event.target === document.body && !event.metaKey && !event.ctrlKey) {
        event.preventDefault();
        search.current?.focus();
      }
    }
    document.addEventListener("keydown", focus);
    return () => document.removeEventListener("keydown", focus);
  }, []);
  return (
    <form action="/markets" role="search" className="relative w-full sm:w-[310px]">
      <Search className="pointer-events-none absolute left-3 top-3 text-slateText" size={17} />
      <input type="search" ref={search} name="q" aria-label="Search markets" placeholder="Search markets…" maxLength={200}
        className="field-control h-[42px] pl-10 pr-11" />
      <kbd className="pointer-events-none absolute right-3 top-2.5 rounded border border-line bg-canvas px-1.5 font-sans text-xs leading-5 text-slateText">/</kbd>
    </form>
  );
}

function Spotlight({ market, updated }: { market: PublicMarket; updated?: Date }) {
  const bookmarks = useSavedMarkets();
  const href = marketPath(market.polymarket_id);
  return (
    <Panel className="flex flex-col gap-5 p-4 sm:p-6">
      <div className="flex items-center gap-3.5">
        <MarketImage market={market} className="size-12 rounded-xl sm:size-[52px]" />
        <Link href={href} className="min-w-0 flex-1 hover:text-brand">
          <h2 className="text-[17px] font-semibold leading-snug tracking-[-0.025em] sm:text-[20px]">{market.title}</h2>
        </Link>
        <SaveMarket market={market} list={bookmarks} />
      </div>
      {bookmarks.error && <p className="text-sm text-ember" role="alert">Browser storage is unavailable.</p>}
      <PriceChart market={market} refreshKey={updated?.getTime()} />
      <div className="flex flex-col gap-4 border-t border-line pt-4 sm:flex-row sm:items-center sm:justify-between">
        <dl className="flex flex-1 flex-wrap items-center justify-between gap-x-3 gap-y-3 sm:justify-start sm:gap-x-8">
          {[
            ["24h volume", compactCurrency(market.volume_24h)],
            ["Liquidity", compactCurrency(market.liquidity)],
            ["Ends", formatDate(market.expiry_at)],
          ].map(([label, value]) => (
            <div key={label}>
              <dt className="section-label">{label}</dt>
              <dd className="mt-1 text-[13px] font-semibold tabular-nums sm:text-sm">{value}</dd>
            </div>
          ))}
        </dl>
        <Link href={href} className="text-link self-end sm:self-center">View market <ArrowRight size={15} /></Link>
      </div>
    </Panel>
  );
}

function TrendingList({ items, current, choose }: {
  items: PublicMarket[]; current: PublicMarket; choose: (id: string) => void;
}) {
  return (
    <Panel className="flex flex-col overflow-hidden p-0">
      <div className="flex items-center justify-between gap-3 px-5 pb-4 pt-5 sm:px-6">
        <h2 className="panel-title flex items-center gap-2"><TrendingUp size={20} className="text-brand" />Trending markets</h2>
        <Link href="/markets?view=trending" className="text-link">View all <ArrowRight size={15} /></Link>
      </div>
      <div className="list-heading flex justify-between border-b border-line px-5 pb-2.5 sm:px-6">
        <span>Market</span><span>Yes / 24h</span>
      </div>
      {items.map((item) => {
        const selected = item.polymarket_id === current.polymarket_id;
        return (
          <button type="button" key={item.polymarket_id} aria-pressed={selected}
            onClick={() => choose(item.polymarket_id)}
            title={`Show price history for ${item.title}`}
            className={cn("relative flex min-h-[72px] flex-1 items-center gap-3 border-b border-line px-5 py-3 text-left transition last:border-0 hover:bg-slate-50 sm:px-6",
              selected && "bg-[#f0f5ff] before:absolute before:inset-y-0 before:left-0 before:w-[3px] before:bg-brand hover:bg-[#f0f5ff]")}>
            <MarketImage market={item} />
            <span className="line-clamp-2 flex-1 text-[13px] font-medium leading-5 sm:text-sm">{item.title}</span>
            <span className="flex min-w-[64px] flex-col items-end gap-0.5">
              <span className={cn("text-[15px] font-semibold tabular-nums", selected && "text-brand")}>{formatPercent(marketYesMidpoint(item))}</span>
              <PriceChange value={item.change_24h} />
            </span>
          </button>
        );
      })}
    </Panel>
  );
}

function RecentAnalyses() {
  const load = useCallback(() => fetchAnalyses({ limit: 6 }), []);
  const { data, error, refresh } = useResource(load, 15_000);
  return (
    <Panel className="overflow-hidden p-0">
      <div className="flex items-center justify-between gap-3 px-4 py-5 sm:px-6">
        <h2 className="panel-title flex items-center gap-2"><History className="text-brand" size={19} />Recent analyses</h2>
        <Link href="/history" className="text-link">View history <ArrowRight size={15} /></Link>
      </div>
      {error && <DataState className="mx-5 mb-4" variant="error" title="Research history unavailable" note={error} onRetry={refresh} />}
      {data ? data.items.length ? <AnalysisRows items={data.items} /> :
        <DataState variant="empty" className="border-t border-line px-6" title="No analyses yet"
          note="Open a market or write a claim to start your first analysis."
          action={<Link href="/manual" className="secondary-action">New analysis</Link>} />
        : !error && <DataState variant="loading" className="px-6" note="Loading analyses…" />}
    </Panel>
  );
}

export function DeskLaunchpad() {
  const [selected, setSelected] = useState<string>();
  const { data, loading, updated, error, refresh } = useResource(trendingMarkets, 60_000);
  const current = data?.find((market) => market.polymarket_id === selected) ?? data?.[0];
  return (
    <div className="space-y-5 sm:space-y-6">
      <div className="flex flex-col justify-between gap-4 sm:flex-row sm:items-center">
        <div className="flex flex-wrap items-center gap-3.5">
          <h1 className="page-title">Research desk</h1>
          <div className="flex items-center gap-1.5 text-xs text-slateText">
            <span aria-hidden className={cn("size-2 rounded-full", error ? "bg-amber" : updated ? "bg-emerald-500 ring-[3px] ring-emerald-500/10" : "bg-slate-300")} />
            {error ? updated ? "Last snapshot" : "Feed offline" : updated ? "Live" : "Connecting"}
            {updated && <span className="hidden md:inline">· {updated.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}</span>}
            <button type="button" aria-label="Refresh markets" title="Refresh markets" className="icon-button size-7" onClick={refresh} disabled={loading}>
              <RefreshCw size={14} className={loading ? "animate-spin" : ""} />
            </button>
          </div>
        </div>
        <MarketSearch />
      </div>
      {error && <DataState variant="error" title="Market feed unavailable" note={error} onRetry={refresh} />}
      {data && current ? (
        <div className="grid gap-5 lg:grid-cols-[minmax(0,1.65fr)_minmax(365px,1fr)] xl:gap-6">
          <Spotlight market={current} updated={updated} />
          <TrendingList items={data} current={current} choose={(id) => {
            setSelected(id);
            if (window.matchMedia("(max-width: 1023px)").matches) {
              document.getElementById("main")?.scrollIntoView();
            }
          }} />
        </div>
      ) : !error && (loading ? (
        <div role="status" aria-label="Loading markets" className="grid gap-6 lg:grid-cols-[1.65fr_1fr]">
          {[0, 1].map((key) => <Panel key={key} className={cn("h-96 animate-pulse", key && "hidden lg:block")}>
            <ChartSpline size={28} className="text-slate-300" /><div className="mt-5 h-4 w-2/3 rounded bg-slate-100" />
            <div className="mt-5 h-56 rounded-xl bg-slate-50" />
          </Panel>)}
        </div>
      ) : <Panel><DataState variant="empty" title="No trending markets" note="Browse all open markets or start with your own question."
        action={<Link href="/markets" className="text-link">Browse markets</Link>} /></Panel>)}
      <RecentAnalyses />
    </div>
  );
}
