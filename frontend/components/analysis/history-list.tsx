"use client";

import { useCallback, useEffect, useState } from "react";
import Link from "next/link";
import { ChevronLeft, ChevronRight, Search, X } from "lucide-react";

import { AnalysisFilter, fetchAnalyses } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { DataState } from "@/components/ui/data-state";
import { Panel } from "@/components/ui/panel";
import { AnalysisRows, templates } from "./analysis-rows";
import { cn } from "@/lib/utils";

const PAGE_SIZE = 20;

export function HistoryList() {
  const [input, setInput] = useState("");
  const [query, setQuery] = useState("");
  const [state, setState] = useState<AnalysisFilter>();
  const [template, setTemplate] = useState("");
  const [offset, setOffset] = useState(0);

  useEffect(() => {
    if (input.trim() === query) return;
    const timer = setTimeout(() => {
      setQuery(input.trim());
      setOffset(0);
    }, 300);
    return () => clearTimeout(timer);
  }, [input, query]);
  const load = useCallback(() => fetchAnalyses({
    limit: PAGE_SIZE, offset, q: query, state, template,
  }), [offset, query, state, template]);
  const { data, error, refresh } = useResource(load, state === "active" ? 5000 : 30000);
  const counts = data?.status_counts;
  const filters = [
    [undefined, "All", counts ? Object.values(counts).reduce((sum, value) => sum + value, 0) : data?.total],
    ["active", "Active", (counts?.queued ?? 0) + (counts?.running ?? 0)],
    ["complete", "Complete", counts?.complete ?? 0],
    ["failed", "Failed", counts?.failed ?? 0],
  ] as const;
  const filtered = Boolean(state || query || template);
  function reset() {
    setInput("");
    setQuery("");
    setState(undefined);
    setTemplate("");
    setOffset(0);
  }
  function page(next: number) {
    setOffset(next);
    window.scrollTo({ top: 0 });
  }

  return (
    <div className="space-y-5">
      <h1 className="page-title">Analysis history</h1>
      <Panel className="overflow-hidden p-0">
        <div className="flex flex-wrap items-center justify-between gap-4 p-4">
          <div className="flex flex-wrap gap-1">
            {filters.map(([value, label, count]) => (
              <button type="button" key={label} aria-pressed={state === value}
                onClick={() => { setState(value); setOffset(0); }}
                className={cn("filter-chip px-1.5 text-xs sm:px-3 sm:text-[13px]", state === value ? "filter-chip-active" : "filter-chip-idle")}>
                {label} <span className="text-xs tabular-nums">{data ? count : "—"}</span>
              </button>
            ))}
          </div>
          <div className="flex w-full flex-wrap gap-2 sm:w-auto">
            <div className="relative min-w-[180px] flex-1">
              <Search className="absolute left-3 top-3 text-slateText" size={17} />
              <input aria-label="Search history" value={input} maxLength={200} placeholder="Search history…" className="field-control pl-10 pr-9"
                onChange={(event) => setInput(event.target.value)} />
              {input && <button type="button" className="icon-button absolute right-1 top-1" aria-label="Clear search" onClick={() => setInput("")}><X size={16} /></button>}
            </div>
            <select className="field-control w-auto flex-1 sm:flex-none" aria-label="Filter by template" value={template}
              onChange={(event) => { setTemplate(event.target.value); setOffset(0); }}>
              <option value="">All templates</option>
              {Object.entries(templates).map(([key, { name }]) => <option key={key} value={key}>{name}</option>)}
            </select>
          </div>
        </div>
        {error && <DataState variant="error" title="The research log cannot be loaded" note={error} onRetry={refresh} className="m-5" />}
        {!data && !error && <DataState className="px-6" variant="loading" note="Loading analysis history…" />}
        {data && (data.items.length ? <AnalysisRows items={data.items} /> : (
          <DataState variant="empty" className="border-t border-line px-6"
            note={filtered ? "No analyses match your filters." : "No analyses yet."}
            action={filtered ? <button onClick={reset} className="text-link">Clear filters</button> :
              <Link className="secondary-action" href="/manual">New analysis</Link>} />
        ))}
        {data && (data.total > PAGE_SIZE || offset > 0) && (
          <div className="flex items-center justify-between border-t border-line px-5 py-4 text-sm text-slateText">
            <span>{data.items.length ? `${offset + 1}–${offset + data.items.length} of ${data.total}` : "End of history"}</span>
            <div className="flex gap-2">
              <button type="button" className="quiet-action disabled:opacity-40" disabled={offset === 0} onClick={() => page(offset - PAGE_SIZE)}>
                <ChevronLeft size={15} />Previous
              </button>
              <button type="button" className="quiet-action disabled:opacity-40" disabled={offset + PAGE_SIZE >= data.total} onClick={() => page(offset + PAGE_SIZE)}>
                Next<ChevronRight size={15} />
              </button>
            </div>
          </div>
        )}
      </Panel>
    </div>
  );
}
