// AppSidebar.tsx - the shell's fixed tab rail, presentational only. App
// owns every piece of state (view, update dot); this renders the nav and
// reports clicks back. Always open: the labels are always visible, so no
// collapsed rail, no tooltip-only buttons and no collapse control.

import { Info } from "lucide-react";
import type { UpdateInfo } from "../bridge";
import type { Locale } from "../locales/en";

export type SidebarView =
  | "monitor"
  | "system"
  | "processes"
  | "checks"
  | "tools"
  | "startup"
  | "reports"
  | "settings"
  | "about";

export interface SidebarTab {
  id: Exclude<SidebarView, "about">;
  icon: React.ReactNode;
  label: string;
}

export function AppSidebar(props: {
  t: Locale;
  tabs: SidebarTab[];
  view: SidebarView;
  updateInfo: UpdateInfo | null;
  onSelect: (v: Exclude<SidebarView, "about">) => void;
  onAbout: () => void;
}) {
  const { t, tabs, view, updateInfo, onSelect, onAbout } = props;
  return (
    <nav className="sidebar">
      <div className="sb-label">{t.menu}</div>
      {tabs.map((tab) => (
        <button
          key={tab.id}
          className={`focus-ring sb-item ${view === tab.id ? "is-active" : ""}`}
          // the active tab is announced as current (visual
          // is-active styling is invisible to screen readers)
          aria-current={view === tab.id ? "page" : undefined}
          onClick={() => onSelect(tab.id)}
        >
          {tab.icon}
          <span>{tab.label}</span>
        </button>
      ))}

      <button
        className={`focus-ring sb-item ${view === "about" ? "is-active" : ""}`}
        aria-current={view === "about" ? "page" : undefined}
        onClick={onAbout}
      >
        <Info size={17} />
        <span>{t.about}</span>
        {/* the update dot: hidden while About itself is open
            (the heading dot carries the signal there - never
            two yellows for one update) */}
        {updateInfo && view !== "about" ? (
          <span
            className="sb-dot"
            // role+label: an aria-label on a plain span is invisible to
            // assistive tech - status announces it politely
            role="status"
            aria-label={t.updateAvailableTitle}
          />
        ) : null}
      </button>
    </nav>
  );
}
