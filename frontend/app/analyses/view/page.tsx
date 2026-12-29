"use client";

import { Suspense } from "react";
import { useSearchParams } from "next/navigation";
import { AnalysisDetailClient } from "@/components/analysis/analysis-detail-client";
import { DataState } from "@/components/ui/data-state";

function AnalysisFromAddress() {
  const id = useSearchParams().get("id");
  if (!id) return <DataState variant="empty" title="No analysis selected" note="Open one from History." />;
  return <AnalysisDetailClient key={id} analysisId={id} />;
}

export default function AnalysisDetailPage() {
  return (
    <Suspense fallback={<DataState variant="loading" note="Loading analysis…" />}>
      <AnalysisFromAddress />
    </Suspense>
  );
}
