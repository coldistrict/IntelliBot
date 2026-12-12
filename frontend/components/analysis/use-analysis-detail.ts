"use client";

import { useCallback, useEffect, useRef, useState } from "react";

import {
  AnalysisDetail,
  AnalysisProgressPayload,
  fetchAnalysis,
  fetchAnalysisProgress,
  rerunAnalysis,
} from "@/lib/api";

function mergeProgressIntoDetail(
  detail: AnalysisDetail,
  progressPayload: AnalysisProgressPayload,
): AnalysisDetail {
  const auditArtifact = progressPayload.presentation.artifact_statuses?.find(
    (artifact) => artifact.key === "audit",
  );
  return {
    ...detail,
    request: progressPayload.request,
    progress: progressPayload.progress,
    audit: auditArtifact && !auditArtifact.available ? null : detail.audit,
    presentation: {
      ...detail.presentation,
      artifact_statuses: progressPayload.presentation.artifact_statuses ?? [],
    },
    last_updated_at: progressPayload.last_updated_at ?? null,
  };
}

function artifactAvailable(progressPayload: AnalysisProgressPayload, key: string) {
  return (progressPayload.presentation.artifact_statuses ?? []).some(
    (artifact) => artifact.key === key && artifact.available,
  );
}

function shouldRefreshDetailForUnlockedArtifacts(
  detail: AnalysisDetail,
  progressPayload: AnalysisProgressPayload,
) {
  if (artifactAvailable(progressPayload, "rule_parse") && !detail.latest_rule_parse) {
    return true;
  }
  if (artifactAvailable(progressPayload, "retrieval") && (detail.sources ?? []).length === 0) {
    return true;
  }
  if (artifactAvailable(progressPayload, "social_intelligence") && !detail.social_intel_summary) {
    return true;
  }
  if (artifactAvailable(progressPayload, "factor_mapping") && (detail.factors ?? []).length === 0) {
    return true;
  }
  if (artifactAvailable(progressPayload, "brief_generation") && !detail.latest_run?.final_summary) {
    return true;
  }
  if (artifactAvailable(progressPayload, "audit") && !detail.audit) {
    return true;
  }
  return false;
}

export function useAnalysisDetail(analysisId: string) {
  const [detail, setDetail] = useState<AnalysisDetail | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [isRerunning, setIsRerunning] = useState(false);
  const mountedRef = useRef(true);
  const sequence = useRef(0);
  const polling = useRef(false);
  // Mirror of `detail` so the polling callback can read the latest value
  // without depending on it, which would reset the interval on every merge.
  const detailRef = useRef<AnalysisDetail | null>(null);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    detailRef.current = detail;
  }, [detail]);

  const loadDetail = useCallback(async () => {
    const request = ++sequence.current;
    try {
      const payload = await fetchAnalysis(analysisId);
      if (!mountedRef.current || request !== sequence.current) {
        return;
      }
      setDetail(payload);
      setError(null);
    } catch (loadError) {
      if (!mountedRef.current || request !== sequence.current) {
        return;
      }
      setError(loadError instanceof Error ? loadError.message : "Unable to load analysis.");
    }
  }, [analysisId]);

  const loadProgress = useCallback(async () => {
    if (polling.current || document.visibilityState === "hidden") return;
    polling.current = true;
    const request = sequence.current;
    try {
      const payload = await fetchAnalysisProgress(analysisId);
      if (!mountedRef.current || request !== sequence.current) {
        return;
      }

      const currentDetail = detailRef.current;
      const needsDetailRefresh = currentDetail
        ? shouldRefreshDetailForUnlockedArtifacts(currentDetail, payload)
        : false;

      if (
        payload.request.status === "complete" ||
        payload.request.status === "failed" ||
        needsDetailRefresh
      ) {
        // Don't stop polling until the final artifacts have actually loaded.
        await loadDetail();
      } else {
        setDetail((current) => (current ? mergeProgressIntoDetail(current, payload) : current));
        setError(null);
      }
    } catch (loadError) {
      if (!mountedRef.current || request !== sequence.current) {
        return;
      }
      setError(loadError instanceof Error ? loadError.message : "Unable to refresh analysis progress.");
    } finally {
      polling.current = false;
    }
  }, [analysisId, loadDetail]);

  useEffect(() => {
    setDetail(null);
    detailRef.current = null;
    setError(null);
    void loadDetail();
  }, [loadDetail]);

  const requestStatus = detail?.request.status ?? null;

  useEffect(() => {
    if (!requestStatus || ["complete", "failed"].includes(requestStatus)) {
      return;
    }

    const interval = window.setInterval(() => {
      void loadProgress();
    }, 2000);

    return () => {
      window.clearInterval(interval);
    };
  }, [requestStatus, loadProgress]);

  async function handleRerun() {
    setIsRerunning(true);
    try {
      await rerunAnalysis(analysisId);
      setDetail(null);
      await loadDetail();
    } catch (rerunError) {
      setError(rerunError instanceof Error ? rerunError.message : "Unable to rerun analysis.");
    } finally {
      setIsRerunning(false);
    }
  }

  return {
    detail,
    error,
    isRerunning,
    handleRerun,
    refreshDetail: () => loadDetail(),
  };
}
