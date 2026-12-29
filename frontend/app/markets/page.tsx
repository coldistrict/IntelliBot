import { Suspense } from "react";
import { MarketBrowserClient } from "@/components/markets/market-browser-client";
import { DataState } from "@/components/ui/data-state";

export const metadata = { title: "Markets" };

export default function MarketsPage() {
  return (
    <Suspense fallback={<DataState variant="loading" note="Loading markets…" />}>
      <MarketBrowserClient />
    </Suspense>
  );
}
