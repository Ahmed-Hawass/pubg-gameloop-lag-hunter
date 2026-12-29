// tests/sections.test.tsx - the shared section shapes: the verdict
// banner reads its tone from the count, and the featured-plus-archive
// list renders every row once (warnings featured, the rest archived).
// Pure props, no backend.
import { describe, expect, it } from "vitest";
import { render, screen } from "@testing-library/react";
import { SummaryArchive, VerdictBanner } from "../components/sections";

describe("VerdictBanner", () => {
  it("announces all-good versus the warn count", () => {
    const { unmount } = render(
      <VerdictBanner ok title="All good" sub="Nothing holding back" />,
    );
    expect(document.querySelector(".health-banner.ok")).toBeTruthy();
    expect(screen.getByText("All good")).toBeTruthy();
    unmount();
    render(<VerdictBanner ok={false} title="2 need attention" sub="Rest is fine" />);
    expect(document.querySelector(".health-banner.warn")).toBeTruthy();
    expect(screen.getByText("2 need attention")).toBeTruthy();
  });
});

describe("SummaryArchive", () => {
  it("features warn rows once and archives the rest", () => {
    const warn = [{ id: "power", el: <span>power card</span> }];
    const all = [
      { id: "power", el: <span>power card</span> },
      { id: "vt", el: <span>vt card</span> },
    ];
    render(
      <SummaryArchive warnTitle="Needs attention" archiveTitle="Other" warn={warn} all={all} />,
    );
    // each row renders once: the warning sits featured, never duplicated
    expect(screen.getAllByText("power card")).toHaveLength(1);
    expect(screen.getByText("Needs attention").closest("section")?.textContent).toContain(
      "power card",
    );
    expect(screen.getByText("Other").closest("section")?.textContent).toContain("vt card");
    expect(screen.getByText("Other").closest("section")?.textContent).not.toContain(
      "power card",
    );
  });

  it("drops the featured section when nothing warns", () => {
    render(
      <SummaryArchive
        warnTitle="Needs attention"
        archiveTitle="Other"
        warn={[]}
        all={[{ id: "vt", el: <span>vt card</span> }]}
      />,
    );
    expect(screen.queryByText("Needs attention")).toBeNull();
    expect(screen.getByText("vt card")).toBeTruthy();
  });

  it("hides an empty archive unless it carries a tail", () => {
    const warn = [{ id: "power", el: <span>power card</span> }];
    const { rerender } = render(
      <SummaryArchive warnTitle="Needs attention" archiveTitle="Other" warn={warn} all={warn} />,
    );
    expect(screen.queryByText("Other")).toBeNull();
    rerender(
      <SummaryArchive
        warnTitle="Needs attention"
        archiveTitle="Other"
        warn={warn}
        all={warn}
        tail={<span>tail row</span>}
      />,
    );
    expect(screen.getByText("Other")).toBeTruthy();
    expect(screen.getByText("tail row")).toBeTruthy();
  });
});
