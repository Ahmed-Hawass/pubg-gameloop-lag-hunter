// tests/tip.test.tsx - Tip orphan/stick contract: an empty text never
// renders a bubble, flipping text to "" clears a previously shown bubble
// (the sidebar expand orphan), and Escape/resize hide a live bubble.
import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import React from "react";
import { Tip } from "../components/components";

function open(text: string) {
  const view = render(
    <Tip text={text}>
      <button type="button">trigger</button>
    </Tip>,
  );
  return view;
}

function wrap() {
  return document.querySelector(".tip-wrap") as HTMLElement;
}

describe("Tip", () => {
  it("shows a bubble on hover when text is present", () => {
    open("hello");
    fireEvent.mouseEnter(wrap());
    expect(screen.getByRole("tooltip").textContent).toBe("hello");
  });

  it("never renders a bubble for empty text", () => {
    open("");
    fireEvent.mouseEnter(wrap());
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("clearing the text removes an already shown bubble (expand orphan)", () => {
    const view = open("expand");
    fireEvent.mouseEnter(wrap());
    expect(screen.getByRole("tooltip")).toBeTruthy();
    view.rerender(
      <Tip text="">
        <button type="button">trigger</button>
      </Tip>,
    );
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("Escape hides a live bubble", () => {
    open("hello");
    fireEvent.mouseEnter(wrap());
    expect(screen.getByRole("tooltip")).toBeTruthy();
    fireEvent.keyDown(document, { key: "Escape" });
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("keyboard focus shows the bubble (Tab users keep the tip)", () => {
    // narrow stub: only :focus-visible is forced, everything else falls
    // through to the real matches (a blanket mock breaks the query
    // engine itself, which matches selectors internally).
    const real = window.HTMLElement.prototype.matches;
    const spy = vi
      .spyOn(window.HTMLElement.prototype, "matches")
      .mockImplementation(function (this: HTMLElement, sel: string) {
        return sel === ":focus-visible" ? true : real.call(this, sel);
      });
    try {
      open("hello");
      fireEvent.focus(screen.getByRole("button", { name: "trigger" }));
      expect(screen.getByRole("tooltip").textContent).toBe("hello");
    } finally {
      spy.mockRestore();
    }
  });

  it("non-keyboard focus shows nothing (minimize-restore orphan)", () => {
    const real = window.HTMLElement.prototype.matches;
    const spy = vi
      .spyOn(window.HTMLElement.prototype, "matches")
      .mockImplementation(function (this: HTMLElement, sel: string) {
        return sel === ":focus-visible" ? false : real.call(this, sel);
      });
    try {
      open("hello");
      fireEvent.focus(screen.getByRole("button", { name: "trigger" }));
      expect(screen.queryByRole("tooltip")).toBeNull();
    } finally {
      spy.mockRestore();
    }
  });

  it("the trigger describes itself with the bubble, so a screen reader reads it", () => {
    // the bubble carries an id, so the element it describes must point at
    // it (aria-describedby) - otherwise the tip text is unreachable to
    // assistive tech
    open("hello");
    fireEvent.mouseEnter(wrap());
    const bubble = screen.getByRole("tooltip");
    const trigger = screen.getByRole("button", { name: "trigger" });
    expect(bubble.id).toBeTruthy();
    expect(trigger.getAttribute("aria-describedby")).toBe(bubble.id);
  });

  it("a hidden bubble leaves the trigger with no description", () => {
    open("hello");
    const trigger = screen.getByRole("button", { name: "trigger" });
    expect(trigger.getAttribute("aria-describedby")).toBeNull();
  });

  it("merges with a description the trigger already owns", () => {
    render(
      <Tip text="hello">
        <button type="button" aria-describedby="own-desc">
          trigger
        </button>
      </Tip>,
    );
    const trigger = screen.getByRole("button", { name: "trigger" });
    // before the bubble shows, the trigger's own description is untouched
    expect(trigger.getAttribute("aria-describedby")).toBe("own-desc");
    fireEvent.mouseEnter(wrap());
    const bubble = screen.getByRole("tooltip");
    expect(trigger.getAttribute("aria-describedby")).toBe(`own-desc ${bubble.id}`);
    // hiding restores the original description instead of dropping it
    fireEvent.mouseLeave(wrap());
    expect(screen.queryByRole("tooltip")).toBeNull();
    expect(trigger.getAttribute("aria-describedby")).toBe("own-desc");
  });

  it("the trigger keeps its own ref through the description", () => {
    // the maximize button is measured through a ref for the snap overlay
    // (a dropped ref would park the overlay and break the native picker)
    const ref = React.createRef<HTMLButtonElement>();
    render(
      <Tip text="hello">
        <button type="button" ref={ref}>
          trigger
        </button>
      </Tip>,
    );
    expect(ref.current).toBeTruthy();
    expect(ref.current?.tagName).toBe("BUTTON");
  });
});
