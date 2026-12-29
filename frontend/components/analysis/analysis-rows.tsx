import Link from "next/link";
import { ChevronRight, FileText, Landmark, Scale, ScrollText, MessagesSquare } from "lucide-react";
import { AnalysisSummary } from "@/lib/api";
import { analysisPath } from "@/lib/routes";
import { cn } from "@/lib/utils";
import { formatPercent } from "@/components/markets/market-format";
import { Badge } from "@/components/ui/badge";

export const templates = {
  official_event: { name: "Official event", Icon: Landmark, tone: "bg-blue-50 text-brand" },
  macro_policy: { name: "Macro policy", Icon: ScrollText, tone: "bg-violet-50 text-violet-600" },
  legal_case: { name: "Legal case", Icon: Scale, tone: "bg-amber-50 text-amber-700" },
  narrative_manual: { name: "Narrative", Icon: MessagesSquare, tone: "bg-cyan-50 text-cyan-700" },
  generic_manual: { name: "General", Icon: FileText, tone: "bg-blue-50 text-brand" },
} as const;

const columns = "grid-cols-[minmax(0,1fr)_auto] sm:grid-cols-[minmax(0,1fr)_6rem_7rem_1rem] lg:grid-cols-[minmax(0,1fr)_6rem_6rem_7rem_7rem_8rem_1rem]";

export function AnalysisRows({ items }: { items: AnalysisSummary[] }) {
  return (
    <div>
      <div aria-hidden className={cn("list-heading hidden items-center gap-4 border-y border-line bg-[#f9fafc] px-6 py-3 sm:grid", columns)}>
        <span>Market or claim</span>
        <span className="hidden lg:block">Market Yes</span>
        <span>Model Yes</span>
        <span className="hidden lg:block">Confidence</span>
        <span>Status</span>
        <span className="hidden lg:block">Updated</span>
      </div>
      {items.map((item) => {
        const template = templates[item.template_selected ?? "generic_manual"];
        const active = item.status === "running" || item.status === "queued";
        const invalid = item.quality_state === "invalid";
        const status = active ? item.status : item.status === "failed" ? "failed" : invalid ? "invalid" : "complete";
        const date = new Date(item.updated_at);
        return (
          <Link key={item.id} href={analysisPath(item.id)} prefetch={false}
            className={cn("group grid items-center gap-3 border-b border-line px-4 py-4 text-sm transition last:border-0 hover:bg-blue-50/50 sm:gap-4 sm:px-6", columns)}>
            <div className="flex min-w-0 items-center gap-3">
              <span className={cn("hidden size-9 shrink-0 place-items-center rounded-[10px] min-[420px]:grid", template.tone)}>
                <template.Icon size={18} aria-hidden />
              </span>
              <div className="min-w-0">
                <p className="line-clamp-2 break-words font-semibold leading-5 group-hover:text-brand">{item.market_title ?? item.input_text}</p>
                <p className="mt-1 truncate text-xs text-slateText">
                  {active ? `${item.current_stage_label ?? "Queued"} · ${item.progress_percent ?? 0}%`
                    : invalid ? "Insufficient evidence" : item.template_selected ? template.name : "Analysis"}
                  {item.journal_event_count > 0 && " · Journaled"}
                  {item.quality_state === "warning" && " · Review notes"}
                  <span className="lg:hidden"> · {date.toLocaleDateString()}</span>
                </p>
              </div>
            </div>
            <span className="hidden tabular-nums text-slateText lg:block"><span className="sr-only">Market Yes </span>{formatPercent(item.market_prior)}</span>
            <span className="hidden font-semibold tabular-nums sm:block"><span className="sr-only">Model Yes </span>{invalid ? "—" : formatPercent(item.forecast_yes)}</span>
            <span className="hidden capitalize text-slateText lg:block">{invalid ? "—" : item.latest_confidence_label ?? "—"}</span>
            <div className="flex flex-col items-end gap-1 sm:items-start">
              <Badge className="capitalize" variant={active ? "warning" : status === "complete" ? "yes" : "no"}>{status}</Badge>
              {item.forecast_yes != null && !invalid && <span className="text-xs font-semibold sm:hidden">Yes {formatPercent(item.forecast_yes)}</span>}
            </div>
            <time className="hidden text-[13px] text-slateText lg:block" dateTime={item.updated_at} title={date.toLocaleString()}>
              {date.toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" })}
            </time>
            <ChevronRight className="hidden text-slate-400 group-hover:text-brand sm:block" size={16} aria-hidden />
          </Link>
        );
      })}
    </div>
  );
}
