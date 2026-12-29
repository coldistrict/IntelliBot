"use client";

import { Suspense } from "react";
import { useSearchParams } from "next/navigation";
import { MarketDetailClient } from "@/components/markets/market-detail-client";
import { DataState } from "@/components/ui/data-state";

function finiteOrDefault(value: string | null, fallback: number) {
  const parsed = Number(value ?? undefined);
  return Number.isFinite(parsed) ? parsed : fallback;
}

function MarketFromAddress() {
  const query = useSearchParams();
  const id = query.get("id");
  if (!id) return <DataState variant="empty" title="No market selected" note="Open one from Markets." />;
  const stake = Math.max(finiteOrDefault(query.get("stake"), 100), 1);
  const chance = Math.min(Math.max(finiteOrDefault(query.get("chance"), 60), 50), 99.9);
  const profit = Math.max(finiteOrDefault(query.get("profit"), 1), 0);
  return (
    <MarketDetailClient
      key={id}
      polymarketId={id}
      initialReturnSettings={{
        stake,
        minimumProbability: chance / 100,
        minimumProfit: profit,
      }}
    />
  );
}

export default function MarketDetailPage() {
  return (
    <Suspense fallback={<DataState variant="loading" note="Loading market…" />}>
      <MarketFromAddress />
    </Suspense>
  );
}
