import { render, screen } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";

import AnalysisDetailPage from "@/app/analyses/view/page";
import MarketDetailPage from "@/app/markets/view/page";
import { analysisPath, marketPath } from "@/lib/routes";

const analysis = vi.fn();
const market = vi.fn();
let address = "";

vi.mock("next/navigation", () => ({
  useSearchParams: () => new URL(address, "http://localhost").searchParams,
}));
vi.mock("@/components/analysis/analysis-detail-client", () => ({
  AnalysisDetailClient: (props: unknown) => { analysis(props); return null; },
}));
vi.mock("@/components/markets/market-detail-client", () => ({
  MarketDetailClient: (props: unknown) => { market(props); return null; },
}));

beforeEach(() => vi.clearAllMocks());

it("opens the analysis named in its link", () => {
  address = analysisPath(47);
  render(<AnalysisDetailPage />);
  expect(address).toBe("/analyses/view?id=47");
  expect(analysis).toHaveBeenCalledWith({ analysisId: "47" });
});

it("opens the market named in its link with the chosen return settings", () => {
  address = marketPath("a&id=2/ü", { stake: "50", chance: "70", profit: "0" });
  render(<MarketDetailPage />);
  expect(market).toHaveBeenCalledWith({
    polymarketId: "a&id=2/ü",
    initialReturnSettings: { stake: 50, minimumProbability: 0.7, minimumProfit: 0 },
  });
});

it("uses the default return settings when they are missing or unreadable", () => {
  address = "/markets/view?id=1&stake=abc";
  render(<MarketDetailPage />);
  expect(market).toHaveBeenCalledWith({
    polymarketId: "1",
    initialReturnSettings: { stake: 100, minimumProbability: 0.6, minimumProfit: 1 },
  });
});

it("explains what to do when the link has no id", () => {
  address = "/analyses/view";
  render(<AnalysisDetailPage />);
  expect(screen.getByText("No analysis selected")).toBeInTheDocument();
  expect(analysis).not.toHaveBeenCalled();
});
