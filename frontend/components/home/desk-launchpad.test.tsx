import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { DeskLaunchpad } from "@/components/home/desk-launchpad";
import { AnalysisSummary, fetchAnalyses, fetchPublicMarkets, fetchPriceHistory, PublicMarket } from "@/lib/api";

vi.mock("@/lib/api", async () => {
  const actual = await vi.importActual<typeof import("@/lib/api")>("@/lib/api");
  return {
    ...actual,
    fetchAnalyses: vi.fn(),
    fetchPublicMarkets: vi.fn(),
    fetchPriceHistory: vi.fn(),
  };
});

const markets: PublicMarket[] = ["Fed", "Bitcoin"].map((title, i) => ({
  polymarket_id: String(i), title, yes_token_id: String(i + 10), yes_bid: 0.41, yes_ask: 0.43, spread: 0.02,
  status: "active", featured: false, is_new: false,
  research_edge_signal: { status: "analysis_needed", reason: "No analysis" },
}));

function summary(id: number, status: string, marketTitle: string | null): AnalysisSummary {
  return {
    id,
    mode: "manual",
    input_type: marketTitle ? "market_id" : "custom_claim",
    input_text: marketTitle ? String(900000 + id) : `Claim ${id}`,
    market_id: marketTitle ? id : null,
    market_title: marketTitle,
    template_requested: null,
    template_selected: "macro_policy",
    status,
    current_stage: status,
    error_message: null,
    started_at: "2026-06-10T04:59:04Z",
    completed_at: status === "complete" ? "2026-06-10T05:00:42Z" : null,
    created_at: "2026-06-10T04:59:04Z",
    updated_at: "2026-06-10T05:00:42Z",
    latest_recommendation_label: null,
    latest_confidence_label: null,
    review_count: 0,
    progress_percent: status === "complete" ? 100 : 40,
    current_stage_label: status,
    current_stage_note: "Note.",
    display_summary: "Summary.",
    qualitative_label: null,
  } as AnalysisSummary;
}

describe("DeskLaunchpad", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(fetchPublicMarkets).mockResolvedValue({ items: markets, has_more: false, total: 2 });
    vi.mocked(fetchPriceHistory).mockResolvedValue([
      { observed_at: "2026-06-01T00:00:00Z", price: 0.4 },
      { observed_at: "2026-06-08T00:00:00Z", price: 0.42 },
    ]);
    vi.mocked(fetchAnalyses).mockResolvedValue({ items: [summary(1, "complete", "Fed rate cut?")], total: 47 });
    vi.stubGlobal("matchMedia", () => ({ matches: false }));
  });

  it("loads market history, moves through real price points, and switches markets and ranges", async () => {
    render(<DeskLaunchpad />);
    const chart = await screen.findByRole("slider");
    expect(chart).toHaveAttribute("aria-valuenow", "1");
    fireEvent.keyDown(chart, { key: "ArrowLeft" });
    expect(chart).toHaveAttribute("aria-valuenow", "0");
    expect(chart.getAttribute("aria-valuetext")).toContain("40%");
    expect(fetchPriceHistory).toHaveBeenCalledTimes(1);
    expect(fetchPriceHistory).toHaveBeenCalledWith("10", "1w");
    fireEvent.click(screen.getByRole("button", { name: "1M" }));
    await waitFor(() => expect(fetchPriceHistory).toHaveBeenCalledWith("10", "1m"));
    fireEvent.click(screen.getByRole("button", { name: /Bitcoin/ }));
    await waitFor(() => expect(fetchPriceHistory).toHaveBeenCalledWith("11", "1m"));
    expect(screen.getByRole("link", { name: "View market" })).toHaveAttribute("href", "/markets/view?id=1");
    expect(screen.getByText("Fed rate cut?").closest("a")).toHaveAttribute("href", "/analyses/view?id=1");
    expect(screen.queryByText("900001")).not.toBeInTheDocument();
  });

  it("keeps history readable when the market feed fails and supports retry", async () => {
    vi.mocked(fetchPublicMarkets).mockRejectedValueOnce(new Error("Feed outage"));
    render(<DeskLaunchpad />);
    expect(await screen.findByText("Market feed unavailable")).toBeInTheDocument();
    expect(await screen.findByText("Fed rate cut?")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("slider")).toBeInTheDocument();
    expect(screen.queryByText("Feed outage")).not.toBeInTheDocument();
  });

  it("keeps the market feed working during a history failure", async () => {
    vi.mocked(fetchAnalyses).mockRejectedValueOnce(new Error("History outage"));
    render(<DeskLaunchpad />);
    expect(await screen.findByText("Research history unavailable")).toBeInTheDocument();
    expect(await screen.findByRole("slider")).toBeInTheDocument();
    expect(screen.queryByText("No analyses yet")).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByText("Fed rate cut?")).toBeInTheDocument();
  });
});
