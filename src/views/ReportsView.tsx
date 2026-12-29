// ReportsView.tsx - saved sessions list + in-app friendly report reader.
// Content comes from the engine (keys + English fallbacks); the UI translates.

import { useEffect, useRef, useState } from "react";
import { AlertTriangle, ArrowLeft, CheckCircle2, ChevronDown, Clock, FileText, FileWarning, Folder, RotateCw, Trash2 } from "lucide-react";
import { Button, Dialog, EmptyState, NoteCard, Tip, diagnosisIcon, APP_DIALOG_OPEN_EVENT } from "../components/components";
import { api, type FriendlyReport, type SessionEntry } from "../bridge";
import { errorDialog, toErrorBody } from "../errors";
import { useLang } from "../i18n";
import { useHour12 } from "../useHour12";
import { formatClockTime, formatStoredDate } from "../clock";

/** moment dot severity from the engine kind (no backend change - the
    kinds are a closed, documented set): sustained drops read danger,
    load warnings read warn, session notes stay neutral. Unknown future
    kinds read warn (a highlight the engine bothered to emit is worth a
    glance, never a muted shrug). */
function highlightTone(kind: string): "hl-bad" | "hl-warn" | "" {
  switch (kind) {
    case "spike":
    case "cpu_saturation":
    case "gpu_activity_cliff":
    case "gpu_activity_cliff_loaded":
    case "hard_faults":
      return "hl-bad";
    case "nothing":
    case "noSamples":
    case "mostly_background":
      return "";
    default:
      return "hl-warn";
  }
}

/** "Xm Ys" report-row duration: a deliberately different shape from the
 *  live session's mm:ss clock in components.tsx fmtDur (this one reads
 *  naturally in a list row, hence the fmtListDur name to prevent confusion).
 *  Units come from the locale, and the Arabic rows read the Arabic
 *  abbreviations (د / ث) instead of Latin ones. */
function fmtListDur(sec: number, units: { m: string; s: string }) {
  if (sec <= 0) return "--";
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  return m > 0 ? `${m}${units.m} ${s}${units.s}` : `${s}${units.s}`;
}

export function ReportsView(props: {
  openId: string | null;
  onOpened: () => void;
  /** tells App which session was deleted (Monitor resets if it was showing it) */
  onDeleted?: (id: string) => void;
  /** bulk deletion completed (ids actually removed) */
  onDeletedAll?: (ids: string[]) => void;
  /** id of the currently-running session, if any (bulk delete disabled while set) */
  runningSessionId?: string | null;
  /** true while the Reports tab is the visible one */
  active?: boolean;
}) {
  const { openId, onOpened, onDeleted, onDeletedAll, runningSessionId, active } = props;
  const { t, lang } = useLang();
  /** OS clock convention for the key-moment clocks (null until the
      read lands: raw 24-hour meanwhile, the stored truth itself) */
  const hour12 = useHour12();
  const [entries, setEntries] = useState<SessionEntry[] | null>(null);
  const [report, setReport] = useState<FriendlyReport | null>(null);
  const [loadingId, setLoadingId] = useState<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState<string | null>(null);
  const [confirmDeleteAll, setConfirmDeleteAll] = useState(false);
  /** key moments collapse (same toggle as the monitor feed, open by
      default: a report is a record, hiding its moments takes a tap) */
  const [momentsOpen, setMomentsOpen] = useState(true);
  /** the session row to focus after Back (keyboard users return to it) */
  const [returnFocus, setReturnFocus] = useState<string | null>(null);
  const rowRefs = useRef(new Map<string, HTMLButtonElement>());

  const outcomeMeta: Record<string, { label: string; tone: "ok" | "bad" | "warn" }> = {
    clean: { label: t.clean, tone: "ok" },
    issues: { label: t.findings, tone: "warn" },
    laggy: { label: t.lagCaptured, tone: "bad" },
    partial: { label: t.partial, tone: "warn" },
  };
  /** a partial scan is interrupted, so its badge says so even when it
      also captured spikes; other outcomes keep the spike count */
  const outcomeBadge = (outcome: string, spikes: number, meta: { label: string }) =>
    outcome !== "partial" && spikes > 0 ? t.spikeCount(spikes) : meta.label;

  /** LOAD failures (the list itself) are a PAGE state: EmptyState + retry,
      per the app's one-modal-surface rule - an action failure must never
      grab the modal while the page itself can carry the bad news. ACTION
      failures (open report, delete, open folder) are dialogs: the user
      asked for something and it did not happen; that deserves the one
      modal surface, exactly like the Tools tab's failed-write notice. */
  const [loadFailed, setLoadFailed] = useState<string | null>(null);
  /** action-failure notice (null = no notice): the raw error (or the missing
      session marker) stays in state so the locale is applied at render time
      and a language switch re-localizes an open notice instead of freezing
      the language it was raised in */
  type ReportNotice = { kind: "error"; raw: string } | { kind: "missing" };
  const [notice, setNotice] = useState<ReportNotice | null>(null);
  /** the report-request sequence: two fast clicks (A then B) can resolve
      OUT OF ORDER, and the older report must never overwrite the newer
      one the user actually picked */
  const loadSeqRef = useRef(0);
  /** the list-read sequence: a refresh that started before a delete or a
      newer refresh must never resurrect a removed row on arrival */
  const listSeqRef = useRef(0);

  const refresh = () => {
    const seq = ++listSeqRef.current;
    api
      .sessionEntries()
      .then((e) => {
        if (seq !== listSeqRef.current) return;
        setEntries(e);
        setLoadFailed(null);
      })
      .catch((e) => {
        if (seq !== listSeqRef.current) return;
        setLoadFailed(typeof e === "string" ? e : String(e));
      });
  };

  /** an action failed: keep the raw error and map it with the current locale
      at render time (known codes get their copy via errorDialog, novel
      failures the localized unknown-error body with the raw technical line) */
  const actionFailed = (e: unknown) => {
    setNotice({ kind: "error", raw: typeof e === "string" ? e : String(e) });
  };

  // mount-time fetch only; the visibility effect and the deep-link below
  // own every later attempt - refresh's identity is not part of the contract
  useEffect(refresh, []);

  // The view stays MOUNTED (tab switch = CSS visibility only), so a session
  // that just finished would never appear without this: re-read the list
  // every time the tab becomes visible - the report of the session the user
  // just ran is there the moment they switch to it.
  useEffect(() => {
    if (active) refresh();
    // same as above: the interval-of-visibility contract reads `active`,
    // refresh re-resolves t/refs through the fresh closure each fire
  }, [active]);

  // deep-link: "Open full report" on the Monitor tab jumps here + opens the session.
  // The link can arrive with a STALE list (the tab refreshes on visibility,
  // so a just-finished session is never in it yet): a first miss triggers
  // one fresh re-read and resolves on it. Only a miss on the fresh list
  // reports "no longer saved".
  const linkRetriedRef = useRef(false);
  useEffect(() => {
    if (!openId) linkRetriedRef.current = false;
  }, [openId]);

  useEffect(() => {
    if (openId && entries) {
      if (!entries.some((e) => e.id === openId)) {
        if (!linkRetriedRef.current) {
          linkRetriedRef.current = true;
          setLoadingId(openId);
          refresh();
          return;
        }
        setLoadingId(null);
        // the linked session is gone (deleted meanwhile): say so instead
        // of silently opening somebody else's report. An empty list with
        // the "latest" fallback link is not an error - just clear it.
        // onOpened() must still fire: the App-level link is one-shot, and
        // leaving it set would re-raise this error on every list refresh.
        if (entries.length > 0) {
          setNotice({ kind: "missing" });
        }
        onOpened();
        return;
      }
      const target = openId;
      setLoadingId(target);
      const seq = ++loadSeqRef.current;
      api
        .loadReport(target)
        .then((r) => {
          if (seq !== loadSeqRef.current) return; // a newer request won
          setReport(r);
        })
        .catch((e) => {
          if (seq !== loadSeqRef.current) return;
          actionFailed(e);
        })
        .finally(() => {
          if (seq !== loadSeqRef.current) return;
          setLoadingId(null);
          onOpened();
        });
    }
    // deliberate: the deep-link runs once per openId/entries change; the
    // copy deps would re-run a finished deep-link on a language switch
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [openId, entries]);

  const openReport = (id: string) => {
    const seq = ++loadSeqRef.current;
    setLoadingId(id);
    setNotice(null);
    api
      .loadReport(id)
      .then((r) => {
        if (seq !== loadSeqRef.current) return; // a newer request won
        setReport(r);
      })
      .catch((e) => {
        if (seq !== loadSeqRef.current) return;
        actionFailed(e);
      })
      .finally(() => {
        if (seq !== loadSeqRef.current) return;
        setLoadingId(null);
      });
  };

  // Back returns focus to the row that opened the report: the list is a
  // fresh mount, so the ref is the only route back.
  useEffect(() => {
    if (report !== null || returnFocus === null) return;
    rowRefs.current.get(returnFocus)?.focus();
    setReturnFocus(null);
  }, [report, returnFocus]);

  const rowRef = (id: string) => (el: HTMLButtonElement | null) => {
    if (el) rowRefs.current.set(id, el);
    else rowRefs.current.delete(id);
  };

  const removeSession = async (id: string) => {
    try {
      await api.deleteSession(id);
      setConfirmDelete(null);
      if (report?.id === id) setReport(null);
      onDeleted?.(id);
      refresh();
    } catch (e) {
      actionFailed(e);
    }
  };

  const removeAllSessions = async () => {
    try {
      const ids = await api.deleteAllSessions(runningSessionId ?? null);
      setConfirmDeleteAll(false);
      setReport(null);
      onDeletedAll?.(ids);
      refresh();
    } catch (e) {
      actionFailed(e);
    }
  };

  const openRootFolder = async () => {
    try {
      // the ENGINE names the sessions root - no path string surgery in
      // the UI (the old lastIndexOf("\") derivation assumed a flat
      // layout). The buttons render only with saved sessions, but the
      // engine names the folder regardless.
      const root = await api.sessionsRoot();
      if (!root) return;
      await api.openPath(root);
    } catch (e) {
      actionFailed(e);
    }
  };

  // one modal surface, app-wide: when the App-level dialog (gameloop
  // closed, an advice, an error) opens while OUR delete confirmation is
  // up, two overlays stack and one Escape keydown closes BOTH. App
  // broadcasts APP_DIALOG_OPEN_EVENT for exactly this class of moment -
  // our confirmation yields (the delete is re-askable, the pushed dialog
  // is not). No state is destroyed: closing the confirm is a plain cancel.
  useEffect(() => {
    if (!confirmDelete && !confirmDeleteAll) return;
    const onAppDialog = () => {
      setConfirmDelete(null);
      setConfirmDeleteAll(false);
    };
    window.addEventListener(APP_DIALOG_OPEN_EVENT, onAppDialog);
    return () => window.removeEventListener(APP_DIALOG_OPEN_EVENT, onAppDialog);
  }, [confirmDelete, confirmDeleteAll]);

  const noticeCopy =
    notice === null
      ? null
      : notice.kind === "missing"
        ? { title: t.dialog.somethingWrong, body: t.reportNotFound }
        : (() => {
            const d = errorDialog(notice.raw, t.errors, {
              somethingWrong: t.dialog.somethingWrong,
              scanNeedsGame: t.dialog.scanNeedsGame,
              scanNeedsGameBody: t.dialog.scanNeedsGameBody,
              unknownErrorBody: t.dialog.unknownErrorBody,
            });
            return { title: d.title, body: d.body };
          })();
  const noticeDialog = noticeCopy ? (
    <Dialog
      title={noticeCopy.title}
      body={noticeCopy.body}
      kind="notice"
      okLabel={t.dialog.ok}
      onClose={() => setNotice(null)}
    />
  ) : null;
  // the notice yields to the app-level dialog, same as the confirms
  // above - one modal surface, one Escape closing one thing
  const noticeYield = <NoticeYield notice={notice} setNotice={setNotice} />;

  // ---- report reader ------------------------------------------------
  if (report) {
    const meta = outcomeMeta[report.outcome] ?? outcomeMeta.partial;
    const reportDate = formatStoredDate(report.date, hour12 ?? false, lang);
    // findings carry keys - translate; fall back to the backend's English text
    return (
      <div className="reports">
        <div className="section-top">
          <div className="page-head">
            <span className="page-head-text">
              <span className="page-head-title">{t.sessionReport}</span>
              <span className="page-head-sub">
                {reportDate} · {fmtListDur(report.duration_sec, { m: t.minUnit, s: t.secUnit })} · {t.sampleCount(report.samples)}
              </span>
            </span>
            <div className={`badge report-badge badge-${meta.tone}`}>
              {outcomeBadge(report.outcome, report.lag_spikes, meta)}
            </div>
          </div>
          <button
            className="focus-ring-inset back-btn"
            onClick={() => {
              setReturnFocus(report.id);
              setReport(null);
            }}
          >
            <ArrowLeft size={16} aria-hidden="true" />
            {t.allSessions}
          </button>
        </div>

        {/* findings - translated from engine keys */}
        {report.findings.length > 0 ? (
          <section className="report-section">
            <h3>{t.whatWeFound}</h3>
            {report.findings.map((f) => {
              const copy = t.diagnoses[f.key] ?? { title: f.title, simple: f.simple, fix: f.fix };
              return (
                <NoteCard
                  key={f.key}
                  title={copy.title}
                  simple={copy.simple}
                  fix={copy.fix}
                  severity={f.severity}
                  fixLabel={t.fixLabel}
                  icon={diagnosisIcon(f.key)}
                />
              );
            })}
          </section>
        ) : (
          <section className="report-section">
            <h3>{t.whatWeFound}</h3>
            <div className="card">
              <EmptyState
                icon={<CheckCircle2 size={18} />}
                title={t.noIssuesCaptured}
                hint={t.noIssuesCapturedHint}
              />
            </div>
          </section>
        )}

        {/* key moments - composed in the user's language from raw facts,
            behind the same toggle as the monitor feed */}
        <section className="report-section">
          <h3>{t.keyMoments}</h3>
          <button
            type="button"
            className="focus-ring feed-toggle"
            aria-expanded={momentsOpen}
            onClick={() => setMomentsOpen(!momentsOpen)}
          >
            <ChevronDown size={14} />
            {momentsOpen ? t.hideKeyMoments : t.showKeyMoments}
          </button>
          {momentsOpen ? (
            <ul className="card report-moments">
              {report.highlights.map((h) => {
                const base = t.highlights[h.kind] ?? h.kind;
                // empty clocks ride summary entries (nothing happened at a
                // time); live ones follow the OS convention like the feed
                const clock = h.clock ? ` (${formatClockTime(h.clock, hour12 ?? false, lang)})` : "";
                const dur = h.dur_sec ? ` - ${fmtListDur(Math.round(h.dur_sec), { m: t.minUnit, s: t.secUnit })}` : "";
                const tone = highlightTone(h.kind);
                return (
                  <li key={`${h.kind}|${h.clock}|${h.dur_sec ?? ""}`} className={tone === "" ? undefined : tone}>
                    {`${base}${dur}${clock}`}
                  </li>
                );
              })}
            </ul>
          ) : null}
        </section>

        {/* metrics in plain language - composed from machine keys + numbers */}
        {report.metrics_summary.length > 0 ? (
          <section className="report-section">
            <h3>{t.theNumbers}</h3>
            <ul className="card report-metrics">
              {report.metrics_summary.map((m) => {
                const fmt = t.metrics[m.key];
                return (
                  <li key={m.key}>
                    {fmt ? fmt(Math.round(m.value)) : `${m.key}: ${m.value}`}
                  </li>
                );
              })}
            </ul>
          </section>
        ) : null}

        <div className="report-actions">
          <Button
            label={t.openReportFile}
            icon={<FileText size={15} />}
            variant="ghost"
              onClick={() => {
                // open the report file externally - an action, so a
                // failure lands in the notice dialog (never an unhandled
                // rejection leaving the user with a silently dead button)
                api.openPath(report.raw_path).catch(actionFailed);
              }}
          />
        </div>
        {noticeDialog}
        {noticeYield}
      </div>
    );
  }

  // ---- sessions list --------------------------------------------------
  return (
    <div className="reports">
      <div className="reports-title-row">
        <h2 className="reports-title">{t.sessions}</h2>
      </div>
      <p className="page-head-sub">{t.sessionsHint}</p>
      {loadFailed ? (
        // the LIST failed to load: a page state with a retry (never a
        // modal - the one surface stays free for action failures), same
        // shape as SystemView's honest error state
        <>
          <div className="procs-retry">
            <Button
              label={t.refresh}
              icon={<RotateCw size={14} />}
              variant="ghost"
              onClick={() => refresh()}
            />
          </div>
          <EmptyState
            icon={<FileWarning size={18} />}
            title={t.dialog.somethingWrong}
            hint={toErrorBody(loadFailed, t)}
          />
        </>
      ) : entries === null ? (
        <EmptyState icon={<RotateCw size={18} />} title={t.loadingSessions} hint="" spin />
      ) : entries.length === 0 ? (
        <EmptyState
          icon={<FileWarning size={18} />}
          title={t.noSessions}
          hint={t.noSessionsHint}
        />
      ) : (
        <>
          {/* one-glance totals over the saved sessions: how many, and how
              many had issues (spikes or an issue/laggy outcome - a partial
              scan is interrupted, not an issue, so it stays out) */}
          <div className="card totals">
            <div className="total">
              <div className="total-num num">{entries.length}</div>
              <div className="total-label">{t.reportTotalSessions}</div>
            </div>
            <div className="total">
              <div className="total-num num total-warn">
                {
                  entries.filter(
                    (e) =>
                      e.lag_spikes > 0 || e.outcome === "issues" || e.outcome === "laggy",
                  ).length
                }
              </div>
              <div className="total-label">{t.reportTotalIssues}</div>
            </div>
          </div>
          <ul className="card session-list">
            {entries.map((e) => {
              const meta = outcomeMeta[e.outcome] ?? outcomeMeta.partial;
              const rowDate = formatStoredDate(e.date, hour12 ?? false, lang);
              return (
                <li key={e.id} className={loadingId === e.id ? "is-loading" : ""}>
                  {/* accessible row: a dedicated open button plus a delete
                      button, never nested interactives inside a clickable li */}
                  <button
                    type="button"
                    className="focus-ring-inset sl-open"
                    aria-label={t.reportOpenLabel(rowDate, meta.label)}
                    ref={rowRef(e.id)}
                    onClick={() => openReport(e.id)}
                  >
                    <span className={`sl-icon sl-icon-${meta.tone}`}>
                      {meta.tone === "ok" ? (
                        <CheckCircle2 size={17} />
                      ) : meta.tone === "bad" ? (
                        <AlertTriangle size={17} />
                      ) : e.outcome === "issues" ? (
                        <FileWarning size={17} />
                      ) : (
                        <Clock size={17} />
                      )}
                    </span>
                    <span className="sl-main">
                      <span className="sl-date">{rowDate}</span>
                      <span className="sl-sub">
                        {fmtListDur(e.duration_sec, { m: t.minUnit, s: t.secUnit })} · {t.sampleCount(e.samples)}
                      </span>
                    </span>
                    <span className={`badge sl-badge sl-badge-${meta.tone}`}>
                      {outcomeBadge(e.outcome, e.lag_spikes, meta)}
                    </span>
                  </button>
                  <span className="sl-actions">
                    <Tip text={t.deleteSession}>
                      <button
                        type="button"
                        className="focus-ring-inset row-act sl-act sl-act-danger"
                        aria-label={t.deleteSession}
                        onClick={() => setConfirmDelete(e.id)}
                      >
                        <Trash2 size={14} />
                      </button>
                    </Tip>
                  </span>
                </li>
              );
            })}
          </ul>
        </>
      )}

      {/* one global folder button at the bottom of the sessions list -
          shown ONLY with saved sessions (a fresh user meets the empty
          state, not action buttons over an empty folder). The engine
          still names the root itself: no path string surgery here, and
          the button never depends on a session existing to derive it */}
      {entries && entries.length > 0 ? (
        <div className="reports-actions">
          <Button
            label={t.openSessionsFolder}
            icon={<Folder size={14} />}
            variant="ghost"
            onClick={() => openRootFolder()}
          />
          <Button
            label={t.deleteAllSessions}
            icon={<Trash2 size={14} />}
            variant="ghost"
            className="reports-delete-all"
            disabled={runningSessionId != null}
            onClick={() => setConfirmDeleteAll(true)}
          />
        </div>
      ) : null}

      {/* delete confirmation - the unified Dialog component */}
      {confirmDelete ? (
        <Dialog
          title={t.dialog.deleteTitle}
          body={t.dialog.deleteBody}
          kind="confirm"
          danger
          confirmLabel={t.dialog.delete}
          cancelLabel={t.dialog.cancel}
          onConfirm={() => {
            void removeSession(confirmDelete);
          }}
          onClose={() => setConfirmDelete(null)}
        />
      ) : null}

      {/* delete-all confirmation - same Dialog, dynamic count in the body */}
      {confirmDeleteAll ? (
        <Dialog
          title={t.dialog.deleteAllTitle}
          body={t.dialog.deleteAllBody(entries?.length ?? 0)}
          kind="confirm"
          danger
          confirmLabel={t.dialog.delete}
          cancelLabel={t.dialog.cancel}
          onConfirm={() => {
            void removeAllSessions();
          }}
          onClose={() => setConfirmDeleteAll(false)}
        />
      ) : null}

      {/* action failure (open report / delete / open folder) - the
          unified Dialog, exactly like the Tools tab's failed-write
          notice: the user asked for something and it did not happen */}
      {noticeDialog}
      {noticeYield}
    </div>
  );
}

/** the APP_DIALOG_OPEN_EVENT subscription for the notice (a tiny
 *  component so the effect's deps stay honest without dragging the whole
 *  view into it) */
function NoticeYield(props: {
  notice: { kind: "error"; raw: string } | { kind: "missing" } | null;
  setNotice: (v: { kind: "error"; raw: string } | { kind: "missing" } | null) => void;
}) {
  const { notice, setNotice } = props;
  useEffect(() => {
    if (!notice) return;
    const onAppDialog = () => setNotice(null);
    window.addEventListener(APP_DIALOG_OPEN_EVENT, onAppDialog);
    return () => window.removeEventListener(APP_DIALOG_OPEN_EVENT, onAppDialog);
  }, [notice, setNotice]);
  return null;
}
