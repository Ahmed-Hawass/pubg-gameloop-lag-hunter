// ToolsView.tsx - one card per area (game performance, virtual memory,
// disk cleanup, storage), each opening its own details section. A switch
// MIRRORS THE LIVE RESULT of its named action (ON = the action holds
// right now, whoever made it hold), so manual changes outside the app
// appear on the next fresh read. Sections own their reads and their
// state; this shell only routes cards and deep-links and owns the two
// shared dialogs (hint, failed-write notice).

import { useEffect, useRef, useState } from "react";
import { ArrowLeft } from "lucide-react";
import { Dialog, dispatchModalOpen, APP_DIALOG_OPEN_EVENT } from "../components/components";
import { api, type CleanupHistory } from "../bridge";
import type { Notice } from "../errors";
import { useLang } from "../i18n";
import { GamingSection } from "./tools/GamingSection";
import { PagefileSection } from "./tools/PagefileSection";
import { StorageSection } from "./tools/StorageSection";
import { SweepSection } from "./tools/SweepSection";
import { cleanupMb, cleanupWhen, summarizePagefile, summarizeTweaks } from "./tools/summary";
import { useHour12 } from "../useHour12";
import { useSpotTheme } from "./tools/useSpotTheme";
import spotGamingDark from "../assets/spot-gaming-dark.svg?url";
import spotGamingLight from "../assets/spot-gaming-light.svg?url";
import spotPagefileDark from "../assets/spot-page-file-dark.svg?url";
import spotPagefileLight from "../assets/spot-page-file-light.svg?url";
import spotCleanupDark from "../assets/spot-clean-temp-dark.svg?url";
import spotCleanupLight from "../assets/spot-clean-temp-light.svg?url";
import spotStorageDark from "../assets/spot-storage-dark.svg?url";
import spotStorageLight from "../assets/spot-storage-light.svg?url";

type ToolCard = "gaming" | "storage" | "pagefile" | "cleanup";

export function ToolsView(props: {
  active: boolean;
  /** health-card deep-link target (a gaming row id, or "pagefile" for
      the virtual-memory page): one-shot, cleared by the landing section
      once it finishes - same contract as the Reports openId */
  toolOpenId: string | null;
  onToolOpened: () => void;
  /** reports cleanup activity to the shell (the exit confirm needs it) */
  onCleaningChange?: (active: boolean) => void;
  /** reveal rows this Windows cannot run, greyed with their reason
      (owned by App like the theme: pills, link, and page share it) */
  showUnsupported: boolean;
  onShowUnsupported: () => void;
}) {
  const { active, toolOpenId, onToolOpened, onCleaningChange, showUnsupported, onShowUnsupported } = props;
  const { t, lang } = useLang();
  const spotTheme = useSpotTheme();
  /** OS clock convention for the history line (null until the read
      lands: raw 24-hour meanwhile, the stored truth itself) */
  const hour12 = useHour12();
  /** which card's details are open (the landing cards need no data) */
  const [openCard, setOpenCard] = useState<ToolCard | null>(null);
  /** the card to focus after Back (keyboard users return to where they were) */
  const [returnFocus, setReturnFocus] = useState<ToolCard | null>(null);
  const gamingCardRef = useRef<HTMLButtonElement>(null);
  const pagefileCardRef = useRef<HTMLButtonElement>(null);
  const cleanupCardRef = useRef<HTMLButtonElement>(null);
  const storageCardRef = useRef<HTMLButtonElement>(null);
  /** failed-write notice (null = no notice) */
  const [notice, setNotice] = useState<Notice | null>(null);
  /** sweep scan/clean in flight: Back is pinned so the section stays
      mounted (never loses the live progress or starts an overlapping op) */
  const [sweepBusy, setSweepBusy] = useState(false);
  /** synchronous mirror of sweepBusy for Back clicks in the same tick */
  const sweepBusyRef = useRef(false);
  const onSweepBusy = (busy: boolean) => {
    sweepBusyRef.current = busy;
    setSweepBusy(busy);
  };
  /** background-note dialog behind a row's (?) button (null = closed).
      The same unified Dialog as the failed-write notice: one modal surface,
      so the two can never stack (a flip needs a click, impossible behind
      an open modal). */
  const [hint, setHint] = useState<{ title: string; body: string } | null>(null);

  /** landing badge math (null = unread yet or unreadable: the card
      shows no badge rather than a guessed one; the details page owns
      its own read and never waits on this) */
  const [summary, setSummary] = useState<{ shown: number; on: number } | null>(null);
  /** page file health for the virtual-memory badge (null = same
      no-guess rule as above; the editor owns the full read) */
  const [pfHealthy, setPfHealthy] = useState<boolean | null>(null);
  /** storage sense for the storage badge: the same landing read already
      carries it (zero new IPC), null hides the badge like every other */
  const [storageOn, setStorageOn] = useState<boolean | null>(null);
  /** last sweep memory for the cleanup card line (null = unread yet or
      unreadable: the card shows no line rather than a guessed one).
      Line only, no badge: cleanup is not a health state, a color would
      invent one. */
  const [clHistory, setClHistory] = useState<CleanupHistory | null>(null);

  /** background note behind a row's (?) button: title + body into the one
      shared Dialog below */
  const showHint = (title: string, body: string) => setHint({ title, body });

  // landing reads: cheap calls while the cards show (and a refresh
  // every return from the details, so flips land on the cards).
  // Silent failure: a badge or line that cannot be read is hidden,
  // never an error on a page whose job is only routing. The cleanup
  // line reads the persisted sweep memory (no scan: measuring stays
  // user-triggered, like every other read here).
  useEffect(() => {
    if (!active || openCard) return;
    let live = true;
    void api
      .tweakStates()
      .then((s) => {
        if (live) setSummary(summarizeTweaks(s));
        if (live) setStorageOn(s.storage_sense);
      })
      .catch(() => {
        if (live) setSummary(null);
        if (live) setStorageOn(null);
      });
    void api
      .pagefileSettings()
      .then((s) => {
        if (live) setPfHealthy(summarizePagefile(s));
      })
      .catch(() => {
        if (live) setPfHealthy(null);
      });
    void api
      .cleanupHistory()
      .then((h) => {
        if (live) setClHistory(h);
      })
      .catch(() => {
        if (live) setClHistory(null);
      });
    return () => {
      live = false;
    };
  }, [active, openCard]);

  // deep-link: a health card jumps here (DVR to the GAMING page, the
  // page file to its own BACKUP-MEMORY page). The link opens the right
  // page first; the section's landing effect scrolls once data arrives.
  useEffect(() => {
    if (!toolOpenId) return;
    const card = toolOpenId === "pagefile" ? "pagefile" : "gaming";
    if (openCard !== card) setOpenCard(card);
    // one-shot per link arrival, like the Reports openId effect
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [toolOpenId]);

  // Back returns focus to the card that opened the section: the grid is
  // unmounted while details show, so the ref is the only route back.
  useEffect(() => {
    if (openCard !== null || returnFocus === null) return;
    const target =
      returnFocus === "gaming"
        ? gamingCardRef.current
        : returnFocus === "pagefile"
          ? pagefileCardRef.current
          : returnFocus === "cleanup"
            ? cleanupCardRef.current
            : storageCardRef.current;
    target?.focus();
    setReturnFocus(null);
  }, [openCard, returnFocus]);

  const goBack = () => {
    if (openCard === "cleanup" && sweepBusyRef.current) return;
    setReturnFocus(openCard);
    setOpenCard(null);
  };

  // a dialog mounting under a parked cursor never fires mouseleave - tell
  // every tooltip to hide the moment ours opens (same signal as the shell)
  useEffect(() => {
    if (notice || hint) {
      dispatchModalOpen();
    }
  }, [notice, hint]);

  // one modal surface, app-wide: if the App-level dialog (gameloop
  // closed, an advice, the exit confirm) opens while one of ours is up,
  // ours yields instead of stacking two overlays where one Escape closes
  // both. The notice and hint are informational. (Section confirms yield
  // through their own listeners, next to their dialogs.)
  useEffect(() => {
    if (!notice && !hint) return;
    const onAppDialog = () => {
      setNotice(null);
      setHint(null);
    };
    window.addEventListener(APP_DIALOG_OPEN_EVENT, onAppDialog);
    return () => window.removeEventListener(APP_DIALOG_OPEN_EVENT, onAppDialog);
  }, [notice, hint]);

  if (openCard) {
    // back control rides the section header row (inline end, opposite
    // the title): passed down as the header trail so all four sections
    // share one row shape instead of repeating this button
    const backBtn = (
      <button
        className="focus-ring-inset back-btn"
        disabled={openCard === "cleanup" && sweepBusy}
        onClick={goBack}
      >
        <ArrowLeft size={16} aria-hidden="true" />
        {t.toolsBack}
      </button>
    );
    return (
      <div className="tools">
        {openCard === "gaming" ? (
          <GamingSection
            active={active}
            linkTarget={toolOpenId}
            onLinkDone={onToolOpened}
            showHint={showHint}
            failNotice={setNotice}
            showUnsupported={showUnsupported}
            onShowUnsupported={onShowUnsupported}
            headerTrail={backBtn}
          />
        ) : openCard === "pagefile" ? (
          <PagefileSection
            active={active}
            linkTarget={toolOpenId}
            onLinkDone={onToolOpened}
            failNotice={setNotice}
            headerTrail={backBtn}
          />
        ) : openCard === "cleanup" ? (
          <SweepSection
            showHint={showHint}
            failNotice={setNotice}
            onCleaningChange={onCleaningChange}
            onBusyChange={onSweepBusy}
            headerTrail={backBtn}
          />
        ) : (
          <StorageSection
            active={active}
            showHint={showHint}
            failNotice={setNotice}
            headerTrail={backBtn}
          />
        )}
        {/* background note behind a row's (?) button - the same unified
            Dialog as the failed-write notice below (one modal surface) */}
        {hint ? (
          <Dialog
            title={hint.title}
            body={hint.body}
            kind="notice"
            okLabel={t.dialog.ok}
            onClose={() => setHint(null)}
          />
        ) : null}
        {/* failed write - the unified Dialog, notice only (the flip itself
            is the consent, there is no confirm step) */}
        {notice ? (
          <Dialog
            title={notice.title}
            body={notice.body}
            kind="notice"
            okLabel={t.dialog.ok}
            onClose={() => setNotice(null)}
          />
        ) : null}
      </div>
    );
  }

  return (
    <div className="tools">
      {/* standing page header (title plus scope line): the old intro
          paragraph died because it repeated the card descriptions below;
          this names the tab and states the one rule all four cards share
          instead, so it cannot duplicate them */}
      <div className="page-head">
        <span className="page-head-text">
          <span className="page-head-title">{t.tools}</span>
          <span className="page-head-sub">{t.toolsScope}</span>
        </span>
      </div>
      <div className="tools-grid">
        <button
          className="focus-ring card tool-card"
          ref={gamingCardRef}
          onClick={() => setOpenCard("gaming")}
        >
          <img
            className="tool-spot"
            src={spotTheme === "light" ? spotGamingLight : spotGamingDark}
            alt=""
            aria-hidden="true"
            draggable={false}
          />
          <span className="tool-title-row">
            <span className="tool-title">{t.toolGamingTweaks}</span>
          </span>
          <span className="tool-desc">{t.toolGamingTweaksDesc}</span>
          {summary ? (
            <span className={`badge check-badge tool-badge ${summary.on === summary.shown ? "ok" : "warn"}`}>
              {t.toolBadgeOptimized(summary.on, summary.shown)}
            </span>
          ) : null}
        </button>
        <button
          className="focus-ring card tool-card"
          ref={pagefileCardRef}
          onClick={() => setOpenCard("pagefile")}
        >
          <img
            className="tool-spot"
            src={spotTheme === "light" ? spotPagefileLight : spotPagefileDark}
            alt=""
            aria-hidden="true"
            draggable={false}
          />
          <span className="tool-title-row">
            <span className="tool-title">{t.tweakPfTitle}</span>
          </span>
          <span className="tool-desc">{t.toolPagefileDesc}</span>
          {pfHealthy !== null ? (
            <span className={`badge check-badge tool-badge ${pfHealthy ? "ok" : "warn"}`}>
              {pfHealthy ? t.checkOkBadge : t.checkWarnBadge}
            </span>
          ) : null}
        </button>
        <button
          className="focus-ring card tool-card"
          ref={cleanupCardRef}
          onClick={() => setOpenCard("cleanup")}
        >
          <img
            className="tool-spot"
            src={spotTheme === "light" ? spotCleanupLight : spotCleanupDark}
            alt=""
            aria-hidden="true"
            draggable={false}
          />
          <span className="tool-title-row">
            <span className="tool-title">{t.toolCleanup}</span>
          </span>
          <span className="tool-desc">{t.toolCleanupDesc}</span>
          {clHistory ? (
            <span className="tool-desc">
              {clHistory.last_at
                ? t.cleanupLast(
                    cleanupMb(clHistory.last_freed_bytes),
                    cleanupWhen(clHistory.last_at, hour12, lang),
                  )
                : t.cleanupLastNever}
            </span>
          ) : null}
        </button>
        <button
          className="focus-ring card tool-card"
          ref={storageCardRef}
          onClick={() => setOpenCard("storage")}
        >
          <img
            className="tool-spot"
            src={spotTheme === "light" ? spotStorageLight : spotStorageDark}
            alt=""
            aria-hidden="true"
            draggable={false}
          />
          <span className="tool-title-row">
            <span className="tool-title">{t.toolStorage}</span>
          </span>
          <span className="tool-desc">{t.toolStorageDesc}</span>
          {storageOn !== null ? (
            <span className={`badge check-badge tool-badge ${storageOn ? "ok" : "warn"}`}>
              {storageOn ? t.checkOkBadge : t.checkWarnBadge}
            </span>
          ) : null}
        </button>
      </div>
    </div>
  );
}
