"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useRef, useState } from "react";
import { ArrowRight, ChevronDown, FileText, Hash, Link2, Search, SlidersHorizontal } from "lucide-react";
import {
  createManualAnalysis, fetchMarketLinkCandidates, ManualAnalysisPayload, MarketLinkCandidate,
} from "@/lib/api";
import { analysisPath } from "@/lib/routes";
import { cn } from "@/lib/utils";
import { Panel } from "@/components/ui/panel";
import { templates } from "./analysis-rows";

const modes = [
  { key: "custom_claim", label: "Custom claim", icon: FileText, placeholder: "Will the Fed cut rates by June 2027?" },
  { key: "polymarket_url", label: "Polymarket URL", icon: Link2, placeholder: "https://polymarket.com/event/…" },
  { key: "polymarket_market_id", label: "Market ID", icon: Hash, placeholder: "Enter a numeric market ID" },
] as const;
type InputMode = typeof modes[number]["key"];
type Template = NonNullable<ManualAnalysisPayload["template_requested"]> | "auto";
const examples = [
  "Will the Federal Reserve cut interest rates by June 2027?",
  "Will Bitcoin reach $100,000 by December 31, 2027?",
];

export function ManualAnalysisForm() {
  const router = useRouter();
  const [mode, setMode] = useState<InputMode>("custom_claim");
  const [drafts, setDrafts] = useState({ custom_claim: "", polymarket_url: "", polymarket_market_id: "" });
  const [template, setTemplate] = useState<Template>("auto");
  const [deadline, setDeadline] = useState("");
  const [premium, setPremium] = useState(false);
  const [liveX, setLiveX] = useState<boolean>();
  const [error, setError] = useState<string>();
  const [submitting, setSubmitting] = useState(false);
  const [checking, setChecking] = useState(false);
  const [candidates, setCandidates] = useState<MarketLinkCandidate[]>([]);
  const [selected, setSelected] = useState<string>();
  const [skipLink, setSkipLink] = useState(false);
  const [note, setNote] = useState<string>();
  const previewId = useRef(0);
  const claim = mode === "custom_claim";
  const value = drafts[mode].trim();
  const includeX = liveX ?? template !== "official_event";
  const valid = claim ? value.length >= 5 : mode === "polymarket_market_id"
    ? /^[0-9]+$/.test(value) : /^https?:\/\/(www\.)?polymarket\.com\/[^\s]+$/i.test(value);

  function resetMatches() {
    previewId.current++;
    setCandidates([]);
    setSelected(undefined);
    setNote(undefined);
    setChecking(false);
    setError(undefined);
  }

  function edit(next: string) {
    setDrafts({ ...drafts, [mode]: next });
    resetMatches();
  }

  async function preview() {
    resetMatches();
    const id = previewId.current;
    setChecking(true);
    try {
      const result = await fetchMarketLinkCandidates(value);
      if (id !== previewId.current) return;
      setCandidates(result.candidates);
      if (result.auto_link) setSelected(result.candidates[0]?.market_id);
      setNote(!result.candidates.length ? "No close match found. You can still research this claim."
        : result.auto_link ? "Review the selected market and its deadline before starting."
        : "Select a market only if it resolves the same question. Leaving it unselected keeps this run unlinked.");
    } catch (err) {
      if (id === previewId.current) setNote(err instanceof Error ? err.message : "Unable to check markets.");
    } finally {
      if (id === previewId.current) setChecking(false);
    }
  }

  async function submit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!valid || submitting || checking) return;
    setError(undefined);
    setSubmitting(true);
    const payload: ManualAnalysisPayload = {
      [mode]: value,
      include_premium: premium,
      include_live_x_intelligence: includeX,
    };
    if (template !== "auto") payload.template_requested = template;
    if (deadline.trim()) payload.deadline_text = deadline.trim();
    if (claim && selected) payload.confirmed_polymarket_market_id = selected;
    if (claim && (skipLink || (candidates.length > 0 && !selected))) payload.skip_market_lookup = true;
    try {
      const result = await createManualAnalysis(payload);
      router.push(analysisPath(result.request.id));
    } catch (err) {
      setError(err instanceof Error ? err.message : "Unable to start the analysis.");
      setSubmitting(false);
    }
  }

  return (
    <div className="mx-auto max-w-5xl space-y-6">
      <div>
        <h1 className="page-title">New analysis</h1>
        <p className="page-intro mt-2">Research a question or choose an existing <Link className="text-brand hover:underline" href="/markets">Polymarket market</Link>.</p>
      </div>
      <form onSubmit={submit} className="grid items-start gap-5 lg:grid-cols-[minmax(0,1.7fr)_minmax(300px,1fr)]">
        <Panel className="space-y-5 p-5 sm:p-6">
          <h2 className="panel-title">Research question</h2>
          <div role="group" aria-label="Input type" className="grid grid-cols-3 gap-1 rounded-xl bg-canvas p-1">
            {modes.map(({ key, label, icon: Icon }) => (
              <button key={key} type="button" aria-pressed={mode === key} onClick={() => { if (mode !== key) { resetMatches(); setMode(key); } }}
                className={cn("flex flex-wrap items-center justify-center gap-1.5 rounded-lg px-1 py-2 text-xs font-medium sm:text-[13px]",
                  mode === key ? "bg-white font-semibold text-brand shadow-sm" : "text-slateText hover:text-ink")}>
                <Icon size={15} className="hidden sm:block" />{label}
              </button>
            ))}
          </div>
          <div>
            <textarea className="field-control min-h-24 resize-y text-base" aria-label="Primary input" value={drafts[mode]}
              placeholder={modes.find((item) => item.key === mode)?.placeholder} rows={claim ? 5 : 2}
              required maxLength={claim ? 500 : mode === "polymarket_market_id" ? 255 : 2048}
              onChange={(event) => edit(event.target.value)} />
            <p className="mt-2 text-xs leading-5 text-slateText">
              {claim ? <><span className="float-right ml-2">{drafts[mode].length}/500</span>Use a Yes/No question with a clear deadline.</>
                : mode === "polymarket_market_id" ? "Use the number shown in the market details."
                : "Paste a full Polymarket URL. For events with several markets, select a specific outcome first."}
            </p>
          </div>
          {claim && <>
            <details className="group">
              <summary className="text-link cursor-pointer list-none">Example questions <ChevronDown size={14} className="group-open:rotate-180" /></summary>
              <div className="mt-2 space-y-2">
                {examples.map((example) => <button key={example} type="button" onClick={() => edit(example)}
                  className="block text-left text-sm leading-6 text-slateText hover:text-brand">{example}</button>)}
              </div>
            </details>
            <div className="space-y-4 border-t border-line pt-5">
              <label className="flex items-start gap-2.5 text-sm font-medium">
                <input type="checkbox" className="mt-0.5 size-4 shrink-0 accent-brand" checked={!skipLink}
                  onChange={(event) => { resetMatches(); setSkipLink(!event.target.checked); }} />
                <span>Link a matching market
                  <span className="mt-1 block text-[13px] font-normal leading-5 text-slateText">Include market odds and track the outcome on the scoreboard when a confident match exists.</span>
                </span>
              </label>
              {!skipLink && <button type="button" className="secondary-action" disabled={!valid || checking || submitting} onClick={() => void preview()}>
                <Search size={16} />{checking ? "Checking markets…" : "Preview market matches"}
              </button>}
              {note && <p role="status" className="text-sm leading-6 text-slateText">{note}</p>}
              {candidates.length > 0 && <fieldset className="space-y-2">
                <legend className="section-label mb-2">Candidate markets</legend>
                {candidates.map((candidate) => (
                  <label key={candidate.market_id} className="flex cursor-pointer gap-3 rounded-lg border border-line p-3 has-[:checked]:border-blue-300 has-[:checked]:bg-blue-50">
                    <input type="radio" name="market" checked={candidate.market_id === selected} className="mt-1 size-4 shrink-0 accent-brand"
                      onChange={() => setSelected(candidate.market_id)} />
                    <span className="text-sm font-medium">{candidate.title}
                      <span className="mt-1 block text-xs font-normal capitalize text-slateText">{candidate.confidence} confidence · {Math.round(candidate.score * 100)}% match</span>
                    </span>
                  </label>
                ))}
                <button type="button" className="quiet-action" onClick={() => { resetMatches(); setSkipLink(true); }}>Run without a linked market</button>
              </fieldset>}
            </div>
          </>}
        </Panel>
        <Panel className="space-y-5 p-5 sm:p-6">
          <h2 className="panel-title flex items-center gap-2"><SlidersHorizontal size={18} className="text-brand" />Analysis settings</h2>
          <label className="block text-sm font-medium">Template
            <select value={template} onChange={(event) => setTemplate(event.target.value as Template)} className="field-control mt-2">
              <option value="auto">Auto-detect</option>
              {Object.entries(templates).map(([key, item]) => <option key={key} value={key}>{item.name}</option>)}
            </select>
          </label>
          <label className="block text-sm font-medium">Optional deadline
            <input value={deadline} placeholder="e.g. June 30, 2027" className="field-control mt-2" onChange={(event) => setDeadline(event.target.value)} />
          </label>
          <label className="flex gap-2.5 text-sm">
            <input type="checkbox" className="mt-0.5 size-4 shrink-0 accent-brand" checked={includeX} onChange={(event) => setLiveX(event.target.checked)} />
            Include live X intelligence
          </label>
          <label className="flex gap-2.5 text-sm">
            <input type="checkbox" className="mt-0.5 size-4 shrink-0 accent-brand" checked={premium} onChange={(event) => setPremium(event.target.checked)} />
            Enable premium retrieval
          </label>
          <div className="space-y-3 border-t border-line pt-5">
            <p className="text-xs leading-5 text-slateText">Runs use your configured providers and may incur API charges. <Link href="/settings" className="text-brand hover:underline">Check settings</Link></p>
            {error && <p role="alert" className="text-sm text-ember">{error}</p>}
            <button type="submit" disabled={!valid || checking || submitting} className="primary-action w-full">
              {submitting ? "Starting analysis…" : "Run analysis"}<ArrowRight size={16} />
            </button>
          </div>
        </Panel>
      </form>
    </div>
  );
}
