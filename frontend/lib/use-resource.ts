"use client";

import { useCallback, useEffect, useState } from "react";

type Result<T> = { data?: T; error?: string; updated?: Date; loading: boolean };

// Keep the last successful result during a refresh, but never carry it over
// to another query. Serialize polling so a slow response can't rewind the UI.
export function useResource<T>(load: () => Promise<T>, intervalMs = 0, refreshKey?: number) {
  const [result, setResult] = useState<Result<T> & { source: typeof load }>({ source: load, loading: true });
  const [revision, setRevision] = useState(0);
  const refresh = useCallback(() => setRevision((value) => value + 1), []);

  useEffect(() => {
    let cancelled = false;
    let timer: number | undefined;
    async function update() {
      setResult((last) => last.source === load
        ? { ...last, loading: true, error: undefined }
        : { source: load, loading: true });
      try {
        const data = await load();
        if (!cancelled) setResult({ source: load, data, updated: new Date(), loading: false });
      } catch (error) {
        if (!cancelled) setResult((last) => ({
          ...last, loading: false,
          error: error instanceof Error ? error.message : "Unable to load data.",
        }));
      }
      if (!cancelled && intervalMs > 0) timer = window.setTimeout(poll, intervalMs);
    }
    function poll() {
      if (document.visibilityState === "visible") void update();
      else timer = window.setTimeout(poll, intervalMs);
    }
    void update();
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [load, revision, intervalMs, refreshKey]);

  const current: Result<T> = result.source === load ? result : { loading: true };
  return { ...current, refresh };
}
