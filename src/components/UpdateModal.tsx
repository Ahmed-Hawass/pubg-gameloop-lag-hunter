// UpdateModal.tsx - the update dialog: offer → download (progress, cancellable)
// → verified success (open folder) → failure (retry). Four states, one surface.
// Own overlay + trap (a second structural root beside Dialog); the App shows
// only one visible surface at a time via `suspended`. Offer pins the dialog
// (no click-outside) and autofocuses Download: a deliberate exception to the
// safe-side rule, the offer IS the point here, not a destructive confirm.
// Scope contract (engine/update.rs): no self-replace, no restart - the most
// this modal does is put a VERIFIED file next to the user and open its folder.

import { useEffect, useId, useRef, useState } from "react";
import { ArrowUpRight, FolderOpen, ShieldCheck, TriangleAlert } from "lucide-react";
import { api, saveDialog, type UpdateInfo } from "../bridge";
import { useLang } from "../i18n";
import { errorDialog, isCancelled, normalizeError } from "../errors";
import { formatSweepBytes } from "../views/tools/summary";

type Phase =
  | { kind: "offer" }
  | { kind: "downloading"; pct: number; mb: string }
  | { kind: "done"; path: string }
  | { kind: "failed"; reason: string };

/** download progress size uses the shared sweep byte formatter
    (GB above 1 GiB, MB below) soMB/GB shapes never drift between
    the update modal and the storage sweep. */

export function UpdateModal(props: {
  info: UpdateInfo;
  onClose: () => void;
  /** reports download activity to the shell (the exit confirm needs it) */
  onDownloadingChange?: (active: boolean) => void;
  /** hidden but mounted under the exit confirm: keeps the download alive
      (unmounting would cancel it) while hiding the offer/progress UI */
  suspended?: boolean;
}) {
  const { info, onClose, onDownloadingChange, suspended } = props;
  const { t, lang } = useLang();
  // true while the offer's Download action is in flight (the OS save
  // dialog does not block the WebView - without the gate a second click
  // opened a second dialog and raced two downloads)
  const [phase, setPhase] = useState<Phase>({ kind: "offer" });
  const [offerBusy, setOfferBusy] = useState(false);
  /** synchronous offer gate: state lags a tick, a same-tick double click
      must never open two save dialogs */
  const offerBusyRef = useRef(false);
  // a failed SIDE action (open the notes link, open the download folder)
  // explains itself ON this modal: a second dialog would be two modal
  // surfaces at once, and a silent no-op looks like a broken button.
  const [actionError, setActionError] = useState<string | null>(null);
  // closes exactly once: Escape-during-download closes the modal, then the
  // cancelled download's promise rejects LATER and would call onClose again
  // (on an unmounted component) - the ref keeps the second call a no-op
  const closedRef = useRef(false);
  // "a download is in flight" lives in a REF, not in the phase: the unmount
  // cleanup must cancel only a download that is still running, and a phase
  // change (downloading → done) must never cancel a finished download.
  const downloadingRef = useRef(false);
  const boxRef = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const bodyId = useId();
  const close = () => {
    if (closedRef.current) return;
    closedRef.current = true;
    // the shell's exit gate mirrors this flag; a close during a download
    // must clear it at once, not wait for the component to vanish
    onDownloadingChange?.(false);
    onClose();
  };

  // focus restore: the modal autofocuses a button, and the element that
  // opened it must get the focus back when the modal goes away (the
  // WAI-ARIA dialog pattern) - otherwise the next Tab restarts from the
  // top of the document.
  //
  // The opener is captured in a lazy state initializer, NOT in an effect:
  // an effect runs after the commit, and by then the modal's own autoFocus
  // has already taken the focus (the effect would capture the modal's own
  // button and restore focus to a node that is gone).
  const [opener] = useState<HTMLElement | null>(
    () => (typeof document === "undefined" ? null : (document.activeElement as HTMLElement | null)),
  );
  useEffect(() => {
    return () => {
      if (opener && opener.isConnected) opener.focus();
    };
  }, [opener]);

  // Escape closes the offer; while downloading it CANCELS (closing the modal
  // mid-download must never leave an orphaned stream - cancel kills it).
  // Suspended (under the exit confirm) the modal owns no keys: Escape
  // belongs to the confirm alone, or it would cancel the download behind it.
  useEffect(() => {
    if (suspended) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        if (phase.kind === "downloading") {
          downloadingRef.current = false;
          void api.cancelUpdateDownload().catch(() => {});
        }
        close();
      }
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
    // close is a stable-once wrapper (closedRef guards the double call);
    // re-running the effect on its identity would re-arm a fired Escape
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [onClose, phase.kind, suspended]);

  // focus trap: same contract as Dialog (buttons, links, inputs,
  // tabindex), a keyboard user must never Tab out of the update modal
  // into the dead page behind it.
  useEffect(() => {
    if (suspended) return;
    const onTab = (e: KeyboardEvent) => {
      if (e.key !== "Tab") return;
      const box = boxRef.current;
      if (!box) return;
      const focusables = box.querySelectorAll<HTMLElement>(
        'button:not([disabled]), a[href], input, [tabindex]:not([tabindex="-1"])',
      );
      if (focusables.length === 0) return;
      const first = focusables[0];
      const last = focusables[focusables.length - 1];
      // focus must never sit outside the modal: a plain Tab from the
      // page behind (or a lost activeElement) re-captures it at the
      // near edge instead of walking into the dead page
      if (!box.contains(document.activeElement)) {
        e.preventDefault();
        (e.shiftKey ? last : first).focus();
      } else if (e.shiftKey && document.activeElement === first) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first.focus();
      }
    };
    document.addEventListener("keydown", onTab);
    return () => document.removeEventListener("keydown", onTab);
  }, [suspended]);

  // report download activity to the shell (ref-stable callback from App)
  useEffect(() => {
    onDownloadingChange?.(phase.kind === "downloading");
  }, [phase.kind, onDownloadingChange]);

  // The modal can also vanish WITHOUT close() (App swaps it for an advice
  // or error dialog). The effect above already told the shell "true", so
  // reset that mirror on the way out or the exit confirm keeps claiming a
  // download that no longer exists.
  useEffect(() => {
    return () => onDownloadingChange?.(false);
  }, [onDownloadingChange]);

  // UNMOUNT mid-download = the same orphan the Escape path guards against:
  // App can swap this modal out for the advice/error dialog while the
  // stream runs (gameloop_closed push, a one-shot advice). The component
  // dies, but the engine-side download keeps streaming - cancel it here,
  // exactly like Escape does. App-level re-mounts start a fresh offer.
  //
  // The flag is the REF, not the phase: this cleanup also runs on a phase
  // change, and the old phase-based check cancelled a download that had
  // just finished successfully.
  useEffect(() => {
    closedRef.current = false;
    return () => {
      closedRef.current = true;
      // a download in flight when the modal vanished without a click:
      // the engine's cancel is idempotent, so calling it whenever a
      // download was still running is safe (no download = no-op)
      if (downloadingRef.current) {
        downloadingRef.current = false;
        void api.cancelUpdateDownload().catch(() => {});
      }
    };
  }, []);

  const startDownload = async () => {
    // one flight at a time: the OS save dialog does NOT block the WebView,
    // so a second click while it is open would open a second dialog and
    // race two downloads. The engine refuses the second registration, but
    // the UI must not even try (the same busy pattern every other button
    // in the app uses).
    if (offerBusyRef.current) return;
    offerBusyRef.current = true;
    setOfferBusy(true);
    try {
      // the Windows save dialog (official plugin, through the bridge): the
      // user picks the location, the official asset name comes pre-filled
      const dest = await saveDialog({
        defaultPath: info.asset_name,
        filters: [{ name: t.updateExeFilter, extensions: ["exe"] }],
      });
      if (!dest) return; // save dialog cancelled - back to the offer state
      // the modal may have been closed (Escape) while the OS dialog was
      // up: starting a download with no attached UI would orphan the
      // stream - same guard the failure branch uses
      if (closedRef.current) return;

      setPhase({ kind: "downloading", pct: 0, mb: formatSweepBytes(0) });
      downloadingRef.current = true;
      const finalPath = await api.downloadUpdate(info.version, dest, (ev) => {
        if (closedRef.current) return;
        if (ev.event === "progress") {
          const pct = ev.total > 0 ? Math.round((ev.downloaded / ev.total) * 100) : 0;
          setPhase({
            kind: "downloading",
            pct,
            mb: formatSweepBytes(ev.downloaded),
          });
        }
        // done/failed also arrive via the command's own return - handled below
      });
      downloadingRef.current = false;
      if (closedRef.current) return;
      setPhase({ kind: "done", path: finalPath });
    } catch (e) {
      downloadingRef.current = false;
      const reason = normalizeError(e);
      // exact match, not a substring: the backend rejects a cancelled
      // download with precisely "cancelled" (legacy string or structured
      // code) - a real failure message that merely CONTAINS the word must
      // still land on the error card
      if (isCancelled(e)) {
        close(); // user cancelled - treat as a clean close, no error card
        return;
      }
      if (!closedRef.current) {
        setPhase({ kind: "failed", reason });
      }
    } finally {
      // the busy gate covers the whole offer→save-dialog→download handoff;
      // once a phase transition happened (downloading/done/failed) the
      // button is gone anyway - only a cancelled save dialog lands back on
      // the offer, and it re-opens the gate here
      offerBusyRef.current = false;
      if (!closedRef.current) setOfferBusy(false);
    }
  };

  const cancel = () => {
    downloadingRef.current = false;
    void api.cancelUpdateDownload().catch(() => {});
    close();
  };

  /** a side action failed: say so on this modal, in the app's language */
  const sideActionFailed = (e: unknown) => {
    if (closedRef.current) return;
    const raw = normalizeError(e);
    setActionError(
      errorDialog(raw, t.errors, {
        somethingWrong: t.dialog.somethingWrong,
        scanNeedsGame: t.dialog.scanNeedsGame,
        scanNeedsGameBody: t.dialog.scanNeedsGameBody,
        unknownErrorBody: t.dialog.unknownErrorBody,
      }).body,
    );
  };

  /** the error line, rendered inside whichever phase is showing */
  const actionErrorLine = actionError ? (
    <div className="um-fail">
      <TriangleAlert size={16} />
      <span>{actionError}</span>
    </div>
  ) : null;

  // ---- render per phase -----------------------------------------------

  // suspended under the exit confirm: mounted (so the download survives)
  // but painting nothing, with keys already yielded above
  if (suspended) return null;

  let title = t.updateAvailableTitle;
  // declared with a definite null and reassigned in every branch below -
  // the initializers exist for type widening, not as values anyone reads
  let actions: React.ReactNode;
  let body: React.ReactNode;

  if (phase.kind === "offer") {
    // the highlights in the UI's language; a missing translation falls
    // back to the other language, then to the link-only line (older
    // releases and offline fetches carry no bullets)
    const ui = lang === "ar" ? info.notes_ar : info.notes_en;
    const notes = ui.length > 0 ? ui : lang === "ar" ? info.notes_en : info.notes_ar;
    body = (
      <div className="um-body">
        <div className="um-version num">
          v{info.version}
        </div>
        <div className="um-notes-label">{t.updateNotesLabel}</div>
        {/* bullets are engine-bounded plain text from notes.json - never HTML */}
        {notes.length > 0 ? (
          <ul className="um-notes">
            {notes.map((line, i) => (
              <li key={`${i}:${line}`}>{line}</li>
            ))}
          </ul>
        ) : (
          <p className="um-notes um-notes-empty">{t.updateNotesEmpty}</p>
        )}
        <button
          className="focus-ring-inset um-notes-link"
          onClick={() => {
            setActionError(null);
            void api.openUrl(info.notes_url).catch(sideActionFailed);
          }}
        >
          {t.updateNotesLink}
          <ArrowUpRight size={12} />
        </button>
        {actionErrorLine}
      </div>
    );
    actions = (
      <>
        <button className="focus-ring btn btn-md btn-ghost" onClick={close}>
          {t.updateClose}
        </button>
        <button
          className="focus-ring btn btn-md btn-primary"
          autoFocus
          disabled={offerBusy}
          onClick={() => void startDownload()}
        >
          {t.updateDownload}
        </button>
      </>
    );
  } else if (phase.kind === "downloading") {
    title = t.updateDownloading;
    body = (
      <div className="um-body">
        <div className="progress progress-md">
          <div className="progress-fill" style={{ width: `${phase.pct}%` }} />
        </div>
        <div className="um-progress-text num">
          {phase.pct}% · {phase.mb}
        </div>
      </div>
    );
    actions = (
      <button className="focus-ring btn btn-md btn-ghost" onClick={cancel}>
        {t.updateCancel}
      </button>
    );
  } else if (phase.kind === "done") {
    title = t.updateDoneTitle;
    body = (
      <div className="um-body">
        <div className="um-success">
          <ShieldCheck size={16} />
          <span>
            {info.asset_name}
          </span>
        </div>
        <p className="um-hint">{t.updateDoneHint}</p>
        {actionErrorLine}
      </div>
    );
    actions = (
      <>
        <button className="focus-ring btn btn-md btn-ghost" onClick={close}>
          {t.updateOk}
        </button>
        <button
          className="focus-ring btn btn-md btn-primary"
          onClick={() => {
            setActionError(null);
            void api.openDownloadFolder(phase.path).catch(sideActionFailed);
          }}
        >
          <FolderOpen size={14} />
          {t.updateOpenFolder}
        </button>
      </>
    );
  } else {
    title = t.updateFailedTitle;
    // known backend codes get their locale copy, novel failures get the
    // localized unknown-error body with the raw message as technical line
    const failBody = errorDialog(
      phase.reason,
      t.errors,
      {
        somethingWrong: t.dialog.somethingWrong,
        scanNeedsGame: t.dialog.scanNeedsGame,
        scanNeedsGameBody: t.dialog.scanNeedsGameBody,
        unknownErrorBody: t.dialog.unknownErrorBody,
      },
    ).body;
    body = (
      <div className="um-body">
        <div className="um-fail">
          <TriangleAlert size={16} />
          <span>{failBody}</span>
        </div>
      </div>
    );
    actions = (
      <>
        <button className="focus-ring btn btn-md btn-ghost" onClick={close}>
          {t.updateClose}
        </button>
        <button
          className="focus-ring btn btn-md btn-primary"
          disabled={offerBusy}
          onClick={() => void startDownload()}
        >
          {t.updateRetry}
        </button>
      </>
    );
  }

  return (
    <div className="dialog-overlay" onClick={(e) => e.stopPropagation()}>
      <div
        ref={boxRef}
        className="dialog-box um-box"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={bodyId}
      >
        <h3 id={titleId} className="dialog-title">{title}</h3>
        <div id={bodyId}>{body}</div>
        <div className="dialog-actions">{actions}</div>
      </div>
    </div>
  );
}
