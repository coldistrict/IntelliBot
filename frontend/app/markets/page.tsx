import { MarketBrowserClient } from "@/components/markets/market-browser-client";

export const metadata = { title: "Markets" };

export default async function MarketsPage({
  searchParams,
}: { searchParams: Promise<{ q?: string; view?: string }> }) {
  const params = await searchParams;
  const q = typeof params.q === "string" ? params.q.slice(0, 200).trim() : "";
  const view = typeof params.view === "string" ? params.view : "trending";
  return <MarketBrowserClient key={`${q}-${view}`} initialQuery={q} initialView={view} />;
}
