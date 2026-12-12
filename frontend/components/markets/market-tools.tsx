"use client";

import Image from "next/image";
import { Bookmark, ChartNoAxesCombined } from "lucide-react";
import { useEffect, useState } from "react";
import type { PublicMarket } from "@/lib/api";
import { cn } from "@/lib/utils";
import { changeLabel } from "./market-format";

type SavedMarket = Pick<PublicMarket, "title" | "polymarket_id" | "image">;
const storageKey = "copilot.saved-markets.v1";

function readSaved(): SavedMarket[] {
  try {
    const rows: unknown = JSON.parse(localStorage.getItem(storageKey) ?? "[]");
    if (Array.isArray(rows)) return rows.filter((item) =>
      item && typeof item.title === "string" && typeof item.polymarket_id === "string"
      && (item.image == null || typeof item.image === "string"));
  } catch { /* Storage may be blocked in private browsing. */ }
  return [];
}

export function useSavedMarkets() {
  const [saved, setSaved] = useState<SavedMarket[]>([]);
  const [error, setError] = useState(false);
  useEffect(() => {
    const sync = () => setSaved(readSaved());
    sync();
    window.addEventListener("storage", sync);
    return () => window.removeEventListener("storage", sync);
  }, []);
  function toggle({ title, polymarket_id, image }: SavedMarket) {
    const current = readSaved();
    const next = current.some((item) => item.polymarket_id === polymarket_id)
      ? current.filter((item) => item.polymarket_id !== polymarket_id)
      : [{ title, polymarket_id, image }, ...current];
    try {
      localStorage.setItem(storageKey, JSON.stringify(next));
      setSaved(next);
      setError(false);
    } catch { setError(true); }
  }
  return { saved, toggle, error };
}

export function SaveMarket({ market, list }: { market: SavedMarket; list: ReturnType<typeof useSavedMarkets> }) {
  const selected = list.saved.some((item) => item.polymarket_id === market.polymarket_id);
  const label = selected ? "Remove from saved markets" : "Save market";
  return (
    <button type="button" title={label} aria-label={label} aria-pressed={selected}
      className={cn("icon-button", selected && "text-brand")} onClick={() => list.toggle(market)}>
      <Bookmark size={18} fill={selected ? "currentColor" : "none"} />
    </button>
  );
}

export function MarketImage({ market, className }: { market: SavedMarket; className?: string }) {
  const [failed, setFailed] = useState<string | null>(null);
  const src = market.image;
  const canLoad = src && src !== failed && /^https:\/\/(?:polymarket-upload\.s3(?:\.us-east-2)?\.amazonaws\.com|[\w-]+\.polymarket\.com)\//.test(src);
  return (
    <span className={cn("relative grid size-10 shrink-0 place-items-center overflow-hidden rounded-[10px] bg-blue-50 text-brand ring-1 ring-inset ring-black/5", className)}>
      {canLoad ? (
        <Image unoptimized width={64} height={64} src={src} alt="" referrerPolicy="no-referrer"
          onError={() => setFailed(src)} className="size-full object-cover" />
      ) : <ChartNoAxesCombined size={20} aria-hidden />}
    </span>
  );
}

export function PriceChange({ value }: { value?: number | null }) {
  return <span title="Change in percentage points" className={cn(
    "whitespace-nowrap text-xs font-medium tabular-nums",
    !value ? "text-slateText" : value > 0 ? "text-pine" : "text-ember",
  )}>{changeLabel(value)}</span>;
}
