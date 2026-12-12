"use client";

import { useState } from "react";
import { PlugZap, RefreshCw } from "lucide-react";

import { checkProviders, fetchProviderStatus, ProviderCheck } from "@/lib/api";
import { useResource } from "@/lib/use-resource";
import { Badge } from "@/components/ui/badge";
import { DataState } from "@/components/ui/data-state";
import { Panel } from "@/components/ui/panel";

const rows = [
  ["openai", "openai_configured", "OpenAI", "Rules, evidence and research summaries", "OPENAI_API_KEY"],
  ["grok", "grok_configured", "Grok", "Evidence review and optional X search", "XAI_API_KEY"],
  ["search", "search_configured", "Tavily", "Web search and source discovery", "TAVILY_API_KEY"],
  [null, "fred_configured", "FRED", "Optional economic data", "FRED_API_KEY"],
  [null, "premium_session_available", "Premium session", "Optional publisher access", "PREMIUM_SESSION_STATE_PATH"],
] as const;
const labels = {
  accepted: "Key accepted", not_configured: "Not configured", rejected: "Key rejected",
  unavailable: "Check unavailable", limited: "Access limited", model_missing: "Model unavailable",
};

export function ProviderStatusPanel() {
  const { data, error, refresh } = useResource(fetchProviderStatus);
  const [checks, setChecks] = useState<ProviderCheck[]>([]);
  const [checking, setChecking] = useState(false);
  const [message, setMessage] = useState<string>();
  async function verify() {
    setChecks([]);
    setMessage(undefined);
    setChecking(true);
    refresh();
    try {
      setChecks(await checkProviders());
    } catch (err) {
      setMessage(err instanceof Error ? err.message : "Provider check unavailable.");
    } finally {
      setChecking(false);
    }
  }
  return (
    <Panel className="p-5 sm:p-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <h2 className="panel-title flex items-center gap-2"><PlugZap className="text-brand" size={20} />Provider connections</h2>
        <button type="button" onClick={() => void verify()} className="secondary-action" disabled={checking || !data}>
          <RefreshCw size={15} className={checking ? "animate-spin" : ""} />{checking ? "Checking…" : "Check keys"}
        </button>
      </div>
      <p className="mt-2 text-sm leading-6 text-slateText">
        Check OpenAI, Grok and Tavily with read-only requests. A successful check confirms access to provider metadata. Usage limits and billing may still affect analyses.
      </p>
      {error && <DataState variant="error" title="Provider status unavailable" note={error} onRetry={refresh} className="mt-4" />}
      {message && <p role="alert" className="mt-4 text-sm text-ember">{message}</p>}
      {data ? (
        <div aria-live="polite" className="mt-4 border-t border-line">
          {rows.map(([provider, key, label, description, env]) => {
            const result = checks.find((item) => item.provider === provider);
            const connected = result?.status === "accepted";
            const warning = result && !connected && result.status !== "not_configured";
            return (
              <div key={key} className="grid items-center gap-2 border-b border-line py-4 sm:grid-cols-[minmax(0,1fr)_auto_auto] sm:gap-5">
                <div>
                  <p className="text-sm font-semibold">{label}</p>
                  <p className="mt-1 text-[13px] text-slateText">{description}</p>
                </div>
                <code className="break-all text-xs text-slateText">{result?.model || env}</code>
                <Badge variant={connected ? "yes" : warning ? "no" : "muted"}>
                  {result ? labels[result.status] : data[key] ? "Configured" : provider ? "Not configured" : "Off"}
                </Badge>
              </div>
            );
          })}
          <p className="mt-4 text-xs leading-5 text-slateText">Settings come from the root <code>.env</code> file. Restart the API after changes. Secret values stay on the server.</p>
        </div>
      ) : !error && <DataState variant="loading" note="Loading provider configuration…" />}
    </Panel>
  );
}
