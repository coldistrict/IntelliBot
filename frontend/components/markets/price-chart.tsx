"use client";

import { ArrowDownRight, ArrowUpRight, ChartSpline } from "lucide-react";
import { useCallback, useId, useState } from "react";
import { fetchPriceHistory, PriceInterval, PricePoint, PublicMarket } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { cn } from "@/lib/utils";
import { changeLabel, formatPercent, marketYesMidpoint } from "./market-format";

const ranges = [
  ["1d", "1D"], ["1w", "1W"], ["1m", "1M"], ["max", "ALL"],
] as const;

function axisDate(at: number, interval: PriceInterval) {
  const format: Intl.DateTimeFormatOptions = interval === "1d"
    ? { hour: "numeric", minute: "2-digit" }
    : { month: "short", day: "numeric", year: interval === "max" ? "2-digit" : undefined };
  return new Date(at).toLocaleString("en-US", format);
}

function Plot({ points, interval }: { points: PricePoint[]; interval: PriceInterval }) {
  const id = useId().replaceAll(":", "");
  const [cursor, setCursor] = useState<number | null>(null);
  const values = points.map(({ price }) => price * 100);
  const times = points.map(({ observed_at }) => new Date(observed_at).getTime());
  const start = times[0];
  const end = times[times.length - 1];
  const days = (end - start) / 86_400_000;
  const ticks = days < 1.5 ? 4 : Math.min(7, Math.round(days));
  const labelInterval = days < 1.5 ? "1d" : days < 300 ? "1w" : interval;
  const min = Math.min(...values);
  const max = Math.max(...values);
  const step = [0.1, 0.25, 0.5, 1, 2, 2.5, 5, 10, 15, 20, 25].find((s) =>
    Math.ceil(max / s) - Math.floor(min / s) <= 4) ?? 25;
  const low = Math.max(0, Math.min(100 - 4 * step, Math.floor(min / step) * step));
  const x = (i: number) => (times[i] - start) / (end - start || 1) * 100;
  const y = (i: number) => (1 - (values[i] - low) / (4 * step)) * 100;
  const line = values.map((_, i) => `${x(i) * 10},${y(i) * 2}`).join(" ");
  const selected = Math.min(cursor ?? values.length - 1, values.length - 1);

  function inspect(event: React.PointerEvent<HTMLDivElement>) {
    const rect = event.currentTarget.getBoundingClientRect();
    const t = start + (end - start) * ((event.clientX - rect.left) / rect.width);
    let best = 0;
    for (let i = 1; i < times.length; i++) {
      if (Math.abs(times[i] - t) < Math.abs(times[best] - t)) best = i;
    }
    setCursor(best);
  }

  return (
    <div className="relative h-full min-h-[180px] select-none pb-7 pl-11 pr-1 pt-2 text-[11px] tabular-nums text-slateText">
      <div role="slider" aria-label="Historical Yes price" tabIndex={0} aria-valuemin={0}
        aria-valuemax={times.length - 1} aria-valuenow={selected}
        aria-valuetext={`${new Date(times[selected]).toLocaleString()}, ${formatPercent(points[selected].price)}`}
        className="relative h-full min-h-[164px] touch-pan-y cursor-crosshair"
        onPointerMove={inspect} onPointerDown={inspect} onPointerLeave={() => setCursor(null)}
        onBlur={() => setCursor(null)} onKeyDown={(event) => {
          if (event.key === "Escape") setCursor(null);
          if (["Home", "End", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(event.key)) {
            event.preventDefault();
            const delta = event.key === "ArrowLeft" || event.key === "ArrowDown" ? -1 : 1;
            setCursor(event.key === "Home" ? 0 : event.key === "End" ? times.length - 1
              : Math.max(0, Math.min(times.length - 1, selected + delta)));
          }
        }}>
        {[0, 1, 2, 3, 4].map((n) => (
          <div key={n} className="absolute inset-x-0 border-t border-dashed border-[#dce3ee]" style={{ top: n * 25 + "%" }}>
            <span className="absolute right-full mr-2 -translate-y-1/2 whitespace-nowrap">{Number((low + (4 - n) * step).toFixed(2))}%</span>
          </div>
        ))}
        <svg aria-hidden viewBox="0 0 1000 200" preserveAspectRatio="none" className="absolute inset-0 h-full w-full overflow-visible">
          <defs>
            <linearGradient id={id} x1="0" x2="0" y1="0" y2="1">
              <stop stopColor="#367afd" stopOpacity=".24" />
              <stop offset="1" stopColor="#367afd" stopOpacity=".015" />
            </linearGradient>
          </defs>
          <polygon fill={`url(#${id})`} points={`0,200 ${line} 1000,200`} />
          <polyline points={line} fill="none" stroke="#306df5" strokeWidth="2.35" strokeLinecap="round" strokeLinejoin="round" vectorEffect="non-scaling-stroke" />
        </svg>
        {Array.from({ length: ticks + 1 }, (_, n) => (
          <span key={n} className={cn("absolute top-full mt-3 whitespace-nowrap", n !== ticks && (n % 2 !== 0 || ticks - n === 1) && "hidden sm:block")}
            style={{ left: n / ticks * 100 + "%", transform: `translateX(-${n === 0 ? 0 : n === ticks ? 100 : 50}%)` }}>
            {axisDate(start + n * (end - start) / ticks, labelInterval)}
          </span>
        ))}
        {cursor !== null && <>
          <div className="absolute inset-y-0 border-l border-dashed border-brand/70" style={{ left: x(selected) + "%" }} />
          <div className="pointer-events-none absolute z-10 whitespace-nowrap rounded-lg bg-ink px-3 py-2 text-[11px] text-white shadow-lg"
            style={{ top: y(selected) > 50 ? "5%" : undefined, bottom: y(selected) <= 50 ? "5%" : undefined,
              left: `clamp(76px, ${x(selected)}%, 100% - 76px)`, transform: "translateX(-50%)" }}>
            {new Date(times[selected]).toLocaleString("en-US", { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" })}
            <p className="mt-1 text-sm font-semibold">Yes {formatPercent(points[selected].price)}</p>
          </div>
        </>}
        <span className="absolute size-3 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-white bg-brand ring-4 ring-brand/15"
          style={{ left: x(selected) + "%", top: y(selected) + "%" }} />
      </div>
    </div>
  );
}

export function PriceChart({ market, refreshKey }: { market: PublicMarket; refreshKey?: number }) {
  const [interval, setRange] = useState<PriceInterval>("1w");
  const token = market.yes_token_id;
  const load = useCallback(async () => {
    if (!token || market.cached_at) return [];
    return fetchPriceHistory(token, interval);
  }, [interval, token, market.cached_at]);
  const { data, loading, error, refresh } = useResource(load, 0, refreshKey);
  const midpoint = marketYesMidpoint(market);
  const delta = data && data.length > 1 ? data[data.length - 1].price - data[0].price : null;
  return (
    <div className="flex flex-1 flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-wrap items-baseline gap-2">
          <span className="text-[32px] font-bold leading-tight tracking-[-0.045em] tabular-nums text-brand">{formatPercent(midpoint)}</span>
          <span className="text-sm font-medium text-slateText">Yes</span>
          {delta != null && <span title="Historical Yes price change over the displayed period"
            className={cn("ml-1 inline-flex items-center gap-0.5 rounded-md px-1.5 py-1 text-xs font-semibold tabular-nums",
              delta < 0 ? "bg-red-50 text-ember" : delta > 0 ? "bg-emerald-50 text-pine" : "bg-slate-100 text-slateText")}>
            {delta < 0 ? <ArrowDownRight size={14} /> : delta > 0 ? <ArrowUpRight size={14} /> : null}
            {changeLabel(delta)}
          </span>}
        </div>
        <div className="flex items-center gap-0.5 rounded-lg bg-[#f1f4f9] p-1" role="group" aria-label="Price history range">
          {ranges.map(([key, label]) => (
            <button key={key} onClick={() => setRange(key)} aria-pressed={interval === key}
              className={cn("min-w-9 rounded-md px-2 py-1 text-xs font-semibold transition",
                interval === key ? "bg-white text-brand shadow-sm" : "text-slateText hover:text-brand")}>{label}</button>
          ))}
        </div>
      </div>
      {error && data && data.length > 1 && (
        <p role="status" className="text-xs text-ember">Showing earlier prices. <button onClick={refresh} className="text-link">Retry refresh</button></p>
      )}
      <div className="grid min-h-[200px] flex-1 items-center">
        {data && data.length > 1 ? (
          <Plot key={`${token}-${interval}`} points={data} interval={interval} />
        ) : loading ? <div role="status" aria-label="Loading price history" className="h-44 animate-pulse rounded-xl bg-slate-50" />
          : <div className="flex flex-col items-center gap-2 text-center text-sm text-slateText">
            <ChartSpline size={26} />
            {error || "No price history for this period."}
            {error && <button className="text-link" onClick={refresh}>Try again</button>}
          </div>}
      </div>
    </div>
  );
}
