import React from "react";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ManualAnalysisForm } from "@/components/analysis/manual-analysis-form";
import { createManualAnalysis, fetchMarketLinkCandidates } from "@/lib/api";

vi.mock("next/navigation", () => ({ useRouter: () => ({ push: vi.fn() }) }));
vi.mock("@/lib/api", () => ({ createManualAnalysis: vi.fn(), fetchMarketLinkCandidates: vi.fn() }));

const result = {
  auto_link: true,
  candidates: [{ market_id: "1", title: "Prior candidate", confidence: "high", score: 0.9, margin: 0.5, reason_codes: [] }],
};
const enter = (value: string) => fireEvent.change(screen.getByLabelText("Primary input"), { target: { value } });
const click = (name: string) => fireEvent.click(screen.getByRole("button", { name }));

describe("ManualAnalysisForm", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(createManualAnalysis).mockRejectedValue(new Error("Backend rejected the claim."));
    vi.mocked(fetchMarketLinkCandidates).mockResolvedValue(result);
  });

  it("uses the right defaults and keeps an explicit X preference when switching templates", () => {
    render(<ManualAnalysisForm />);
    const live = screen.getByLabelText("Include live X intelligence");
    expect(live).toBeChecked();
    expect(screen.getByLabelText("Enable premium retrieval")).not.toBeChecked();
    fireEvent.change(screen.getByLabelText("Template"), { target: { value: "official_event" } });
    expect(live).not.toBeChecked();
    fireEvent.click(live);
    fireEvent.change(screen.getByLabelText("Template"), { target: { value: "legal_case" } });
    expect(live).toBeChecked();
  });

  it("fills an example and keeps drafts separate when switching input modes", () => {
    render(<ManualAnalysisForm />);
    fireEvent.click(screen.getByText("Example questions"));
    fireEvent.click(screen.getByRole("button", { name: /Federal Reserve/ }));
    click("Market ID");
    expect(screen.getByLabelText("Primary input")).toHaveValue("");
    enter("invalid id");
    expect(screen.getByRole("button", { name: "Run analysis" })).toBeDisabled();
    click("Custom claim");
    expect(screen.getByLabelText("Primary input")).toHaveValue("Will the Federal Reserve cut interest rates by June 2027?");
  });

  it("sends a confirmed ID only for the exact claim previewed", async () => {
    render(<ManualAnalysisForm />);
    enter("Original claim?");
    click("Preview market matches");
    await screen.findByText("Prior candidate");
    enter("Updated claim?");
    expect(screen.queryByText("Prior candidate")).not.toBeInTheDocument();
    click("Run analysis");
    expect((await screen.findByRole("alert"))).toHaveTextContent("Backend rejected the claim.");
    expect(vi.mocked(createManualAnalysis).mock.calls[0][0]).not.toHaveProperty("confirmed_polymarket_market_id");
  });

  it("does not restore a stale match when a slow preview completes", async () => {
    let finish!: (payload: typeof result) => void;
    vi.mocked(fetchMarketLinkCandidates).mockImplementationOnce(() => new Promise((resolve) => { finish = resolve; }));
    render(<ManualAnalysisForm />);
    enter("First question?");
    click("Preview market matches");
    enter("Different question?");
    await act(async () => finish(result));
    expect(screen.queryByText("Prior candidate")).not.toBeInTheDocument();
  });

  it("makes the unlinked choice explicit in the submission", async () => {
    render(<ManualAnalysisForm />);
    enter("Question without a prior?");
    click("Preview market matches");
    await screen.findByText("Prior candidate");
    click("Run without a linked market");
    click("Run analysis");
    await waitFor(() => expect(createManualAnalysis).toHaveBeenCalledWith({
      custom_claim: "Question without a prior?", skip_market_lookup: true,
      include_premium: false, include_live_x_intelligence: true,
    }));
  });
});
