// SweepSection.tsx - the storage sweep: manual scan of the safe places,
// delete only the ticked ones. Fully self-owned (page header, state,
// runners, confirm): the section never scans by itself, the Scan button
// below is the only trigger, so the sweep costs nothing until asked.

import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { Check, CheckCircle2, History, Info, LoaderCircle } from "lucide-react";
import { Button, Dialog } from "../../components/components";
import { PageIntro } from "../../components/sections";
import { api, type CleanupCategory, type CleanupHistory, type CleanupResult, type CleanupScan } from "../../bridge";
import { isCancelled, normalizeError, type Notice } from "../../errors";
import { useLang } from "../../i18n";
import { useHour12 } from "../../useHour12";
import { useRovingRadio } from "../../useRovingRadio";
import { cleanupHistoryLine, defaultCheckedIds, formatSweepBytes, BYTES_PER_GB, BYTES_PER_MB } from "./summary";
import { useModalSignal, useYieldToAppDialog } from "./useModalSignals";
import { Spot } from "../../components/spots/Spot";
import type { Locale } from "../../locales/en";

/** categorical dot/bar color per place (identity, never severity:
    token hues readable on both themes, unknown ids fall muted).
    Module-level: never recreated per render. */
const CL_CATEGORY_COLORS: Record<string, string> = {
  user_temp: "var(--cat-user-temp)",
  system_temp: "var(--cat-system-temp)",
  recycle_bin: "var(--cat-muted)",
  delivery_opt: "var(--cat-delivery)",
  thumb_cache: "var(--cat-thumb)",
  error_reports: "var(--cat-reports)",
  old_minidumps: "var(--cat-dumps)",
  update_download: "var(--cat-download)",
  system_logs: "var(--cat-logs)",
};

/** machine id to translated name/hint via locale getters.
    Module-level getter maps: the functions never change, only the
    locale passed per call does, so no per-render object is built.
    Unknown ids fall back to the raw id (never a sibling's name). */
const CL_NAME_GETTERS: Record<string, (t: Locale) => string> = {
  user_temp: (t) => t.cleanupCatUserTemp,
  system_temp: (t) => t.cleanupCatSystemTemp,
  recycle_bin: (t) => t.cleanupCatRecycle,
  delivery_opt: (t) => t.cleanupCatDelivery,
  thumb_cache: (t) => t.cleanupCatThumb,
  error_reports: (t) => t.cleanupCatReports,
  old_minidumps: (t) => t.cleanupCatDumps,
  update_download: (t) => t.cleanupCatDownload,
  system_logs: (t) => t.cleanupCatLogs,
};

const CL_HINT_GETTERS: Record<string, (t: Locale) => string> = {
  user_temp: (t) => t.cleanupCatUserTempHint,
  system_temp: (t) => t.cleanupCatSystemTempHint,
  recycle_bin: (t) => t.cleanupCatRecycleHint,
  delivery_opt: (t) => t.cleanupCatDeliveryHint,
  thumb_cache: (t) => t.cleanupCatThumbHint,
  error_reports: (t) => t.cleanupCatReportsHint,
  old_minidumps: (t) => t.cleanupCatDumpsHint,
  update_download: (t) => t.cleanupCatDownloadHint,
  system_logs: (t) => t.cleanupCatLogsHint,
};

/** the two sweep modes, in pill order */
const CL_MODES = ["quick", "deep"] as const;

export function SweepSection(props: {
  showHint: (title: string, body: string) => void;
  failNotice: (notice: Notice | null) => void;
  /** reports cleanup activity to the shell (the exit confirm needs it) */
  onCleaningChange?: (active: boolean) => void;
  /** reports any in-flight scan/clean so the shell can pin Back and
      keep the section mounted while work is running */
  onBusyChange?: (busy: boolean) => void;
  /** back control from the shell, rendered at the header row end */
  headerTrail?: ReactNode;
}) {
  const { showHint, failNotice, onCleaningChange, onBusyChange, headerTrail } = props;
  const { t, lang } = useLang();
  const hour12 = useHour12();
  /** one-shot page guidance (the header keeps its title only): the
      trust rule and what counts as leftovers (owned by PageIntro below) */
  /** storage sweep: measured places + memory (null = never scanned),
      ticked ids, last clean result, confirm gate, and scan-read failure.
      Own busy ref so a scan/clean never blocks the switches above. */
  const [clScan, setClScan] = useState<CleanupScan | null>(null);
  const [clChecked, setClChecked] = useState<string[]>([]);
  const [clResult, setClResult] = useState<CleanupResult[] | null>(null);
  const [clScanError, setClScanError] = useState<string | null>(null);
  const [clConfirm, setClConfirm] = useState(false);
  const [clBusy, setClBusy] = useState(false);
  const clBusyRef = useRef(false);
  /** payoff flash: true from a successful clean until the next scan
      starts - the cleaned hero owns the moment, then the work card
      takes back over with fresh truth */
  const [clCleanedFlash, setClCleanedFlash] = useState(false);
  /** deep scan answer (null = never asked). Deep places are NEVER
      auto-ticked, however big they measure. The card flips to
      whichever scan ran last: one list visible, one selection shared. */
  const [clDeep, setClDeep] = useState<CleanupScan | null>(null);
  const [clDeepError, setClDeepError] = useState<string | null>(null);
  /** sweep memory for the history line under the page header (null =
      unread yet: no line rather than a guessed one). A persisted read,
      never a scan: measuring stays user-triggered. */
  const [clHistory, setClHistory] = useState<CleanupHistory | null>(null);
  useEffect(() => {
    let live = true;
    void api
      .cleanupHistory()
      .then((h) => {
        if (live) setClHistory(h);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, []);
  /** scan mode doubles as the visible set: one toggle, one Scan button,
      no twin buttons. A completed scan flips the mode to its own
      results; flipping the toggle by hand only switches the display. */
  const [clMode, setClMode] = useState<"quick" | "deep">("quick");
  const modeRadio = useRovingRadio(CL_MODES, clMode, setClMode);
  /** live progress: current step; phase tells scan apart from clean.
      clSteps records the scan categories already announced, so the
      working panel can paint one honest step per real progress event. */
  const [clProg, setClProg] = useState<{ index: number; total: number; id: string } | null>(null);
  const [clPhase, setClPhase] = useState<"scan" | "clean" | null>(null);
  const [clSteps, setClSteps] = useState<string[]>([]);

  const clYield = useCallback(() => setClConfirm(false), []);
  useYieldToAppDialog(clConfirm, clYield);
  useModalSignal(clConfirm);

  /** sweep helpers: machine id to translated name/hint, measured bytes
      to a Latin-unit size (units stay Latin in Arabic, like every other
      measurement), and the scan/clean runners with the ref busy gate */
  const clName = (id: string) => CL_NAME_GETTERS[id]?.(t) ?? id;
  const clColor = (id: string) => CL_CATEGORY_COLORS[id] ?? "var(--cat-muted)";
  const clHintBody = (id: string) => CL_HINT_GETTERS[id]?.(t) ?? t.cleanupDesc;
  const clSize = (bytes: number | null, partial = false) => formatSweepBytes(bytes, partial);
  const clProgress = (phase: "scan" | "clean") => (ev: { event: string; id: string; index: number; total: number }) => {
    if (ev.event !== "category") return;
    setClPhase(phase);
    setClProg({ index: ev.index, total: ev.total, id: ev.id });
    if (phase === "scan") {
      setClSteps((prev) =>
        ev.index === 0
          ? [ev.id]
          : prev.includes(ev.id)
            ? prev
            : [...prev, ev.id],
      );
    }
  };
  const runClScan = async () => {
    if (clBusyRef.current) return;
    clBusyRef.current = true;
    setClBusy(true);
    onBusyChange?.(true);
    setClCleanedFlash(false);
    setClProg(null);
    setClPhase("scan");
    setClSteps([]);
    setClScanError(null);
    try {
      const scan = await api.storageScan(clProgress("scan"));
      setClScan(scan);
      setClMode("quick");
      // every non-empty place ticked by default (the user unticks, never
      // us); zero/unknown rows render muted with a disabled checkbox
      setClChecked(defaultCheckedIds(scan.categories));
      setClResult(null);
    } catch {
      setClScanError(t.cleanupScanFailed);
    } finally {
      clBusyRef.current = false;
      setClBusy(false);
      onBusyChange?.(false);
      setClProg(null);
      setClPhase(null);
      setClSteps([]);
    }
  };
  const runClDeepScan = async () => {
    if (clBusyRef.current) return;
    clBusyRef.current = true;
    setClBusy(true);
    onBusyChange?.(true);
    setClCleanedFlash(false);
    setClProg(null);
    setClPhase("scan");
    setClSteps([]);
    setClDeepError(null);
    try {
      const deep = await api.storageDeepScan(clProgress("scan"));
      setClDeep(deep);
      setClMode("deep");
      // opt-in means opt-in: deep places are never auto-ticked, however
      // big they measure. The user ticks, never us.
    } catch {
      setClDeepError(t.cleanupScanFailed);
    } finally {
      clBusyRef.current = false;
      setClBusy(false);
      onBusyChange?.(false);
      setClProg(null);
      setClPhase(null);
      setClSteps([]);
    }
  };
  const runClClean = async () => {
    if (clBusyRef.current || clCleanIds.length === 0) return;
    setClConfirm(false);
    clBusyRef.current = true;
    setClBusy(true);
    onBusyChange?.(true);
    setClCleanedFlash(false);
    onCleaningChange?.(true);
    setClProg(null);
    setClPhase("clean");
    setClSteps([]);
    try {
      const res = await api.storageClean(clCleanIds, clProgress("clean"));
      setClResult(res);
      setClCleanedFlash(true);
      // re-measure so the list shows the verified live truth, not hope
      // (both groups when both were scanned)
      try {
        const freshScan = await api.storageScan(clProgress("scan"));
        setClScan(freshScan);
        // the scan answer carries the fresh sweep memory (the clean
        // above just recorded into it): no extra read needed
        setClHistory(freshScan.history);
        let freshCategories = [...freshScan.categories];
        if (clDeep !== null) {
          const freshDeep = await api.storageDeepScan(clProgress("scan"));
          setClDeep(freshDeep);
          freshCategories = [...freshCategories, ...freshDeep.categories];
        }
        setClChecked((prev) =>
          prev.filter((id) =>
            freshCategories.some((c) => c.id === id && (c.bytes ?? 0) > 0),
          ),
        );
      } catch {
        // the clean already verified by re-measure inside; a failed
        // refresh only leaves the old sizes painted, never wrong data
      }
    } catch (e) {
      const raw = normalizeError(e);
      // a refused elevation is a choice, not a failure (same
      // exact-cancellation contract as the switch flips above)
      if (isCancelled(e)) return;
      failNotice({ title: t.dialog.somethingWrong, body: t.dialog.unknownErrorBody(raw) });
    } finally {
      clBusyRef.current = false;
      setClBusy(false);
      onBusyChange?.(false);
      onCleaningChange?.(false);
      setClProg(null);
      setClPhase(null);
      setClSteps([]);
    }
  };
  // unknown verdicts add nothing to the hero number (a null is not a
  // zero); the note below owns the honesty instead
  const clFreedBytes = clResult
    ? clResult.reduce((s, r) => s + (r.freed_bytes ?? 0), 0)
    : 0;
  const clUnmeasured = clResult?.some((r) => r.freed_bytes == null) ?? false;
  /** hero number: GB above 1 GB, MB below (Latin units either way) */
  const clHero =
    clFreedBytes >= BYTES_PER_GB
      ? { num: (clFreedBytes / BYTES_PER_GB).toFixed(1), unit: "GB" }
      : { num: (clFreedBytes / BYTES_PER_MB).toFixed(1), unit: "MB" };
  const clFreedMb = Math.round((clFreedBytes / BYTES_PER_MB) * 10) / 10;
  /** successful freed categories with a measured positive number (the
      cleaned payoff shows one row each; unknown/zero stay out) */
  const clFreedRows = (clResult ?? []).filter((r) => (r.freed_bytes ?? 0) > 0);
  /** visible rows (the mode): the toggle below acts on these only,
      never on the hidden set behind the mode */
  const clModeScan = clMode === "deep" ? clDeep : clScan;
  const clVisible = clModeScan?.categories ?? [];
  /** Clean acts on the visible set only: rows ticked in Quick then
      hidden behind the Deep flip are never swept along silently. The
      "Selected" line counts the same ids Clean will take. */
  const clCleanIds = clChecked.filter((id) => clVisible.some((c) => c.id === id));
  const clSelectedBytes = clVisible
    .filter((c) => clCleanIds.includes(c.id))
    .reduce((s, c) => s + (c.bytes ?? 0), 0);
  const clTickable = clVisible.filter((c) => (c.bytes ?? 0) > 0);
  /** breakdown bar inputs: measured places of the visible set, share of
      their own total (a zero total hides the bar, never a flat one) */
  const clMeasured = clVisible.filter((c) => (c.bytes ?? 0) > 0);
  const clMeasuredTotal = clMeasured.reduce((s, c) => s + (c.bytes ?? 0), 0);
  /** one row per measured place (shared by both groups so the two lists
      can never drift apart in behavior) */
  const renderClRows = (cats: CleanupCategory[]) =>
    cats.map((c) => {
      // zero/unknown rows stay visible but muted with a
      // disabled checkbox: nothing to decide, nothing to
      // clean (and an unmeasured clean could never report
      // an honest freed number)
      const empty = (c.bytes ?? 0) <= 0;
      const checked = !empty && clChecked.includes(c.id);
      const share =
        clMeasuredTotal > 0 && !empty
          ? ((c.bytes ?? 0) / clMeasuredTotal) * 100
          : 0;
      const inputId = `cleanup-cat-${c.id}`;
      const toggle = () => {
        if (clBusyRef.current || empty) return;
        setClChecked((prev) =>
          prev.includes(c.id)
            ? prev.filter((id) => id !== c.id)
            : [...prev, c.id],
        );
      };
      return (
        <div
          key={c.id}
          className={`inset-row cleanup-row${empty ? " is-empty" : ""}${checked ? " is-selected" : ""}`}
          onClick={(e) => {
            const target = e.target as HTMLElement;
            if (target.closest("button, input, label")) return;
            toggle();
          }}
        >
          <span
            className="cleanup-dot"
            style={{ background: clColor(c.id) }}
            aria-hidden="true"
          />
          <span className="cleanup-check-wrap">
            <input
              id={inputId}
              type="checkbox"
              className="focus-ring cleanup-check"
              aria-label={clName(c.id)}
              checked={clChecked.includes(c.id)}
              disabled={clBusy || empty}
              onChange={(e) =>
                setClChecked((prev) =>
                  e.target.checked
                    ? [...prev, c.id]
                    : prev.filter((id) => id !== c.id),
                )
              }
            />
            <Check size={12} strokeWidth={3} className="cleanup-check-mark" aria-hidden="true" />
          </span>
          <label htmlFor={inputId} className="cleanup-name">
            <span className="cleanup-title">{clName(c.id)}</span>
            {share > 0 ? (
              <span className="cleanup-share" aria-hidden="true">
                <span
                  style={{ width: `${share}%`, background: clColor(c.id) }}
                />
              </span>
            ) : null}
          </label>
          <button
            type="button"
            className="focus-ring-inset switch-hint"
            aria-label={t.hintAbout(clName(c.id))}
            onClick={() => {
              showHint(clName(c.id), clHintBody(c.id));
            }}
          >
            <Info size={13} />
          </button>
          <span className="cleanup-size">{clSize(c.bytes, c.partial)}</span>
        </div>
      );
    });
  /** scanned this session (either group): the work card replaces the
      idle hero from here on */
  const clScanned = clScan !== null || clDeep !== null;
  /** both groups' rows for the three verdict notes: computed once
      instead of spelled out three times */
  const allScannedCategories = [
    ...(clScan?.categories ?? []),
    ...(clDeep?.categories ?? []),
  ];
  const clAllTicked =
    clTickable.length > 0 && clTickable.every((c) => clChecked.includes(c.id));
  const toggleClAll = () => {
    if (clBusyRef.current) return;
    setClChecked((prev) =>
      clAllTicked
        ? prev.filter((id) => !clTickable.some((c) => c.id === id))
        : [
            ...prev,
            ...clTickable.map((c) => c.id).filter((id) => !prev.includes(id)),
          ],
    );
  };
  return (
    <div className="check-list">
      {/* standing page header plus the one-shot card below it (the
          header keeps the section name with its short scope line; the
          card keeps the friendly title and the full guidance) */}
      <PageIntro
        id="cleanup"
        headerTitle={t.toolCleanup}
        headerSub={t.toolCleanupDesc}
        cardTitle={t.introCleanupTitle}
        cardBody={t.introCleanupBody}
        headerTrail={headerTrail}
      />
      {/* sweep memory under the header (last run plus last-30-days):
          past measured truth, never a reason to scan */}
      {clHistory ? (
        <p className="tool-note cleanup-memory">
          <History size={13} className="cleanup-memory-ico" aria-hidden="true" />
          <span>{cleanupHistoryLine(t, clHistory, hour12, lang)}</span>
        </p>
      ) : null}
      {/* cleaned payoff first: right after a verified clean the card
          celebrates the measured number with a way back (Scan again).
          The work card below takes over on the next scan. */}
      {clCleanedFlash && clResult ? (
        <div className="card-sm cleanup-cleaned">
          <span className="cleanup-done">
            <CheckCircle2 size={30} aria-hidden="true" />
          </span>
          <div className="cleanup-hero">
            <span className="cleanup-hero-num">{clHero.num}</span>
            <span className="cleanup-hero-unit">{clHero.unit}</span>
          </div>
          <p className="cleanup-result">{t.cleanupFreed(clFreedMb)}</p>
          {clUnmeasured ? <p className="tool-note">{t.cleanupUnmeasured}</p> : null}
          {clFreedRows.length > 0 ? (
            <div className="cleanup-freed">
              <span className="cleanup-freed-title">{t.cleanupFreedByPlace}</span>
              <ul className="cleanup-freed-list">
                {clFreedRows.map((r) => (
                  <li key={r.id} className="cleanup-freed-row">
                    <span
                      className="cleanup-dot"
                      style={{ background: clColor(r.id) }}
                      aria-hidden="true"
                    />
                    <span className="cleanup-freed-name">{clName(r.id)}</span>
                    <span className="cleanup-freed-size">{clSize(r.freed_bytes)}</span>
                  </li>
                ))}
              </ul>
            </div>
          ) : null}
          <p className="cleanup-tagline">{t.cleanupCleanedTag}</p>
          <Button
            label={t.cleanupRescan}
            disabled={clBusy}
            onClick={() => void (clMode === "deep" ? runClDeepScan() : runClScan())}
          />
        </div>
      ) : (
        <div className="card-sm cleanup">
          {/* idle hero: the only invitation before the first scan
              (mode pills + Scan ride below it, like the concept) */}
          {!clScanned && !clBusy ? (
            <div className="cleanup-idle">
              <Spot name="clean-temp" />
            </div>
          ) : null}
          {clScanError ? <p className="tool-note">{clScanError}</p> : null}
          {clDeepError ? <p className="tool-note">{clDeepError}</p> : null}
          {/* toolbar: one mode toggle decides what Scan measures and
              what the list shows; bulk selection never leaves the
              visible set */}
          <div className="cleanup-toolbar">
            <div
              className="cleanup-mode"
              role="radiogroup"
              aria-label={t.cleanupTitle}
              onKeyDown={modeRadio.onKeyDown}
            >
              {CL_MODES.map((m) => (
                <button
                  key={m}
                  type="button"
                  role="radio"
                  aria-checked={clMode === m}
                  className={`focus-ring-inset lang-seg${clMode === m ? " is-active" : ""}`}
                  disabled={clBusy}
                  tabIndex={modeRadio.tabIndexFor(m)}
                  ref={(el) => modeRadio.setItemRef(m, el)}
                  onClick={() => setClMode(m)}
                >
                  {m === "quick" ? t.cleanupModeQuick : t.cleanupModeDeep}
                </button>
              ))}
            </div>
            {clTickable.length > 0 && !clBusy ? (
              <Button
                label={clAllTicked ? t.cleanupDeselectAll : t.cleanupSelectAll}
                variant="ghost"
                disabled={clBusy}
                onClick={toggleClAll}
              />
            ) : null}
          </div>
          {/* working panel: one honest step per category announced by the
              engine, with the live bar and active category named */}
          {clBusy ? (
            <div className="cleanup-progress" role="status">
              <div className="cleanup-working-head">
                <Spot name="clean-temp" className="cleanup-working-spot" />
                <div className="cleanup-working-copy">
                  <span className="cleanup-working-title">
                    <span>
                      {clPhase === "clean" ? t.cleanupCleaning : t.cleanupScanning}
                    </span>
                    {clProg ? (
                      <span className="cleanup-step-count">
                        {clProg.index + 1} / {clProg.total}
                      </span>
                    ) : null}
                  </span>
                  <p className="cleanup-working-note">
                    {clProg
                      ? clPhase === "clean"
                        ? t.cleanupCleaningCat(clName(clProg.id))
                        : t.cleanupScanningCat(clName(clProg.id))
                      : clPhase === "clean"
                        ? t.cleanupCleaning
                        : t.cleanupScanning}
                  </p>
                </div>
              </div>
              {clProg ? (
                <div className="progress cleanup-progress-track">
                  <div
                    className="progress-fill"
                    style={{ width: `${((clProg.index + 1) / Math.max(clProg.total, 1)) * 100}%` }}
                  />
                </div>
              ) : null}
              {clPhase === "clean" && clCleanIds.length > 0 ? (
                <ol className="cleanup-steps">
                  {clCleanIds.map((id, idx) => {
                    const done = clProg ? idx < clProg.index : false;
                    const active = clProg?.id === id;
                    return (
                      <li
                        key={id}
                        className={`cleanup-step ${active ? "is-active" : done ? "is-done" : "is-pending"}`}
                      >
                        <span className="cleanup-step-mark" aria-hidden="true">
                          {active ? (
                            <LoaderCircle size={14} className="spin" />
                          ) : done ? (
                            <Check size={13} strokeWidth={3} />
                          ) : null}
                        </span>
                        <span>{clName(id)}</span>
                      </li>
                    );
                  })}
                </ol>
              ) : clPhase === "scan" && clSteps.length > 0 ? (
                <ol className="cleanup-steps">
                  {clSteps.map((id, idx) => {
                    const active = idx === clSteps.length - 1;
                    return (
                      <li
                        key={id}
                        className={`cleanup-step ${active ? "is-active" : "is-done"}`}
                      >
                        <span className="cleanup-step-mark" aria-hidden="true">
                          {active ? (
                            <LoaderCircle size={14} className="spin" />
                          ) : (
                            <Check size={13} strokeWidth={3} />
                          )}
                        </span>
                        <span>{clName(id)}</span>
                      </li>
                    );
                  })}
                  {clProg
                    ? Array.from({
                        length: Math.max(clProg.total - clSteps.length, 0),
                      }).map((_, i) => (
                        <li
                          key={`skel-${i}`}
                          className="cleanup-step is-pending"
                          aria-hidden="true"
                        >
                          <span className="cleanup-step-skel" />
                        </li>
                      ))
                    : null}
                </ol>
              ) : null}
            </div>
          ) : null}
          {/* results: what the ticked rows would free right now, the
              per-place breakdown bar, then one list visible */}
          {!clBusy && clScanned ? (
            <>
              {clSelectedBytes > 0 || clMeasuredTotal > 0 ? (
                <div className="cleanup-summary">
                  {clSelectedBytes > 0 ? (
                    <div className="cleanup-summary-top">
                      <div className="cleanup-hero">
                        <span className="cleanup-hero-num">
                          {clSelectedBytes >= BYTES_PER_GB
                            ? (clSelectedBytes / BYTES_PER_GB).toFixed(1)
                            : (clSelectedBytes / BYTES_PER_MB).toFixed(1)}
                        </span>
                        <span className="cleanup-hero-unit">
                          {clSelectedBytes >= BYTES_PER_GB ? "GB" : "MB"}
                        </span>
                      </div>
                      <p className="cleanup-result">{t.cleanupReadyToFree}</p>
                    </div>
                  ) : null}
                  {clMeasuredTotal > 0 ? (
                    <div className="cleanup-bars" aria-hidden="true">
                      {clMeasured.map((c) => (
                        <span
                          key={c.id}
                          style={{
                            width: `${((c.bytes ?? 0) / clMeasuredTotal) * 100}%`,
                            background: clColor(c.id),
                          }}
                        />
                      ))}
                    </div>
                  ) : null}
                </div>
              ) : null}
              {clModeScan ? (
                <div className="inset-list cleanup-list">
                  {renderClRows(clModeScan.categories)}
                </div>
              ) : null}
              {/* all-unreadable is a read failure, not a clean drive:
                  "--" everywhere must never read as "nothing to clean".
                  Both groups count: deep rows join the verdict once
                  scanned. */}
              {allScannedCategories.every((c) => c.bytes == null) ? (
                <p className="tool-note">{t.cleanupScanFailed}</p>
              ) : null}
              {allScannedCategories.some((c) => c.bytes != null) &&
              allScannedCategories.every((c) => (c.bytes ?? 0) <= 0) ? (
                <p className="tool-note">{t.cleanupNothing}</p>
              ) : null}
              {allScannedCategories.some((c) => c.partial) ? (
                <p className="tool-note">{t.cleanupPartialNote}</p>
              ) : null}
            </>
          ) : null}
          {/* footer: both actions pinned to the end side (the hero
              above already counts what Clean will take) */}
          <div className="cleanup-foot">
            <span className="cleanup-foot-btns">
              <Button
                label={
                  clMode === "deep"
                    ? clDeep
                      ? t.cleanupRescan
                      : t.cleanupDeepScan
                    : clScan
                      ? t.cleanupRescan
                      : t.cleanupScan
                }
                variant={
                  clMode === "deep"
                    ? clDeep
                      ? "ghost"
                      : "primary"
                    : clScan
                      ? "ghost"
                      : "primary"
                }
                disabled={clBusy}
                onClick={() => void (clMode === "deep" ? runClDeepScan() : runClScan())}
              />
              {clModeScan ? (
                <Button
                  label={clBusy ? t.cleanupCleaning : t.cleanupClean}
                  disabled={clBusy || clCleanIds.length === 0}
                  // no empty-selection error path: the disabled gate
                  // above makes it unreachable (dead code is a lie)
                  onClick={() => setClConfirm(true)}
                />
              ) : null}
            </span>
          </div>
        </div>
      )}
      {/* destructive confirm (recycle bin is permanent): names the
          ticked places like the pagefile-off confirm names its drive */}
      {clConfirm ? (
        <Dialog
          title={t.cleanupConfirmTitle}
          body={t.cleanupConfirmBody(clCleanIds.map(clName).join(", "))}
          kind="confirm"
          danger
          confirmLabel={t.cleanupClean}
          cancelLabel={t.dialog.cancel}
          onConfirm={() => void runClClean()}
          onClose={() => setClConfirm(false)}
        />
      ) : null}
    </div>
  );
}
