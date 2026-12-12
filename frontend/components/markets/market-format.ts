import { PublicMarket } from "@/lib/api";

export function formatPercent(value: number | null | undefined) {
  if (value === null || value === undefined) {
    return "—";
  }
  const percentage = value * 100;
  if (percentage > 0 && percentage < 0.1) return "<0.1%";
  if (percentage < 100 && percentage > 99.9) return ">99.9%";
  const rounded = Math.round(percentage);
  return Math.abs(percentage - rounded) >= 0.05 ? `${percentage.toFixed(1)}%` : `${rounded}%`;
}

export function formatCurrency(value: number | null | undefined) {
  if (value === null || value === undefined) {
    return "—";
  }
  return new Intl.NumberFormat("en-US", {
    currency: "USD",
    maximumFractionDigits: value >= 1_000_000 ? 1 : value >= 1000 ? 0 : 2,
    notation: value >= 1_000_000 ? "compact" : "standard",
    style: "currency",
  }).format(value);
}

export function formatDate(value: string | null | undefined) {
  if (!value) {
    return "Unknown";
  }
  return new Date(value).toLocaleDateString(undefined, {
    day: "numeric",
    month: "short",
    year: "numeric",
  });
}

export function marketYesMidpoint(market: PublicMarket) {
  if (market.yes_bid !== null && market.yes_bid !== undefined && market.yes_ask !== null && market.yes_ask !== undefined) {
    return (market.yes_bid + market.yes_ask) / 2;
  }
  return null;
}

export function marketNoMidpoint(market: PublicMarket) {
  if (market.no_bid !== null && market.no_bid !== undefined && market.no_ask !== null && market.no_ask !== undefined) {
    return (market.no_bid + market.no_ask) / 2;
  }
  return null;
}

const compactMoney = new Intl.NumberFormat("en-US", {
  style: "currency", currency: "USD", notation: "compact", maximumFractionDigits: 1,
});

export function compactCurrency(value?: number | null) {
  return value == null ? "—" : compactMoney.format(value);
}

export function changeLabel(value?: number | null) {
  if (value == null) return "—";
  if (value !== 0 && Math.abs(value) < 0.0005) return value < 0 ? "−<0.1 pp" : "+<0.1 pp";
  const points = Math.sign(value) * Math.round(Math.abs(value) * 1000) / 10;
  return `${points > 0 ? "+" : ""}${points} pp`;
}
