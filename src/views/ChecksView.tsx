// ChecksView.tsx - read-only environment checks + "take me there" buttons.
// Gently live: power plan / pagefile / battery state can change while the
// user is on this tab (unplugging the charger is the classic case).

import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  Cpu,
  Database,
  Info,
  Plug,
  RefreshCw,
  RotateCw,
  ShieldAlert,
  ShieldOff,
  Video,
  Zap,
} from "lucide-react";
import { Button, Dialog, EmptyState, IntroCard, dispatchModalOpen, APP_DIALOG_OPEN_EVENT } from "../components/components";
import { SummaryArchive, VerdictBanner } from "../components/sections";
import { useIntervalTick } from "../useIntervalTick";
import { api, FEATURE_STATE_CHANGED_EVENT, type SystemChecks } from "../bridge";
import { toErrorBody } from "../errors";
import { useLang } from "../i18n";
import { useIntroCard } from "../useIntroCard";
import { useActionFailure } from "../useActionFailure";

const LIVE_INTERVAL_MS = 30000;

export function ChecksView(props: { active: boolean; onOpenTool?: (id: string) => void }) {
  const { active, onOpenTool } = props;
  const { t } = useLang();
  const [checks, setChecks] = useState<SystemChecks | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // never stack queries: a 30s tick that fires while a slow PowerShell batch
  // is still in flight is skipped, not queued (same guard as ProcessesView)
  const busyRef = useRef(false);
  const hasLoadedRef = useRef(false);
  // one pending slot for a manual press that lands mid-query: instead of
  // swallowing the click silently, the button spins immediately and the
  // press runs right after the in-flight query finishes - one click suffices
  const pendingManualRef = useRef(false);
  /** background-note dialog behind a card's (?) button (null = closed).
      Same unified Dialog as everywhere: one modal surface, yields to the
      App-level dialog like every view dialog. */
  const [hint, setHint] = useState<{ title: string; body: string } | null>(null);
  // a shortcut that would not open says so on the same notice surface
  const {
    notice: actionNotice,
    onFailure: onActionFailure,
    clear: clearActionNotice,
  } = useActionFailure(t);
  /** one-shot page guidance (replaces the static header line below):
      the smooth-or-stuttering verdict and the one-click fix path.
      Declared with every other hook (never past the error/loading early
      returns): the intro read must fire on mount, not one tick after the
      data lands, or the card pops in late. Transient error/loading
      headers above keep their own hint line. */
  const intro = useIntroCard("health");

  const load = async (silent: boolean, force = false) => {
    if (busyRef.current) {
      if (!silent) {
        pendingManualRef.current = true;
        setBusy(true);
      }
      return;
    }
    busyRef.current = true;
    if (!silent) setBusy(true);
    try {
      setChecks(await api.systemChecks(force));
      hasLoadedRef.current = true;
      setError(null);
    } catch (e) {
      // the locale copy for known backend keys, with the raw message riding
      // along as a technical line only for novel failures
      if (!silent) {
        setError(toErrorBody(e, t));
      }
    } finally {
      busyRef.current = false;
      if (pendingManualRef.current) {
        pendingManualRef.current = false;
        void load(false, true);
      } else if (!silent) {
        setBusy(false);
      }
    }
  };

  // live poll wiring lives in one hook (interval plus off-tab plus
  // hidden-document skip); the silent body stays here with its own
  // busy and error contract
  useIntervalTick(active, LIVE_INTERVAL_MS, () => void load(true));

  useEffect(() => {
    if (!active) return;
    void load(hasLoadedRef.current, true);
    // returning from Windows Settings (after flipping a toggle) refreshes
    // immediately: force pays one PowerShell spawn, skipped while busy
    const onFocus = () => void load(true, true);
    const onFeatureStateChanged = () => void load(true, true);
    window.addEventListener("focus", onFocus);
    window.addEventListener(FEATURE_STATE_CHANGED_EVENT, onFeatureStateChanged);
    return () => {
      window.removeEventListener("focus", onFocus);
      window.removeEventListener(FEATURE_STATE_CHANGED_EVENT, onFeatureStateChanged);
    };
    // load reads busyRef/pendingManualRef (refs) and queues itself; its
    // identity is not part of the subscription contract
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active]);

  // a dialog mounting under a parked cursor never fires mouseleave - tell
  // every tooltip to hide the moment ours opens (same signal as the shell)
  useEffect(() => {
    if (hint) {
      dispatchModalOpen();
    }
  }, [hint]);

  // one modal surface, app-wide: an App-level dialog opening on top of
  // our hint yields it instead of stacking two overlays
  useEffect(() => {
    if (!hint) return;
    const onAppDialog = () => setHint(null);
    window.addEventListener(APP_DIALOG_OPEN_EVENT, onAppDialog);
    return () => window.removeEventListener(APP_DIALOG_OPEN_EVENT, onAppDialog);
  }, [hint]);

  // the error renders INSIDE the page, below the header: the early-return
  // version hid the Refresh button too, leaving the user stuck with a dead
  // tab until the silent 30s poll or a window focus rescued it
  if (error) {
    return (
      <div className="checks">
        <div className="checks-head">
          <div className="page-head">
            <span className="page-head-text">
              <span className="page-head-title">{t.systemHealth}</span>
              <span className="page-head-sub">{t.checksHint}</span>
            </span>
          </div>
          <Button
            label={busy ? t.loading : t.refresh}
            icon={<RefreshCw size={14} className={busy ? "spin" : ""} />}
            variant="ghost"
            disabled={busy}
            onClick={() => void load(false, true)}
          />
        </div>
        <EmptyState
          icon={<ShieldAlert size={18} />}
          title={t.dialog.somethingWrong}
          hint={error}
        />
      </div>
    );
  }
  if (!checks) {
    // loading owns no retry button: the mount fetch is in flight and the
    // silent poll plus window-focus re-reads rescue it. A button here
    // would stack a second query behind the first.
    return (
      <div className="checks">
        <div className="checks-head">
          <div className="page-head">
            <span className="page-head-text">
              <span className="page-head-title">{t.systemHealth}</span>
              <span className="page-head-sub">{t.checksHint}</span>
            </span>
          </div>
        </div>
        <EmptyState icon={<RotateCw size={18} />} title={t.loading} hint="" spin />
      </div>
    );
  }

  // text follows the MODE (what Windows holds), the badge follows ok
  // (whether it is healthy): a healthy custom file used to read
  // "Managed by Windows" because the text keyed on ok instead of mode
  const pagefileText =
    checks.pagefile_mode === "off"
      ? t.pagefileOff
      : checks.pagefile_mode === "manual"
        ? t.pagefileManual(checks.pagefile_mb)
        : t.pagefileAuto;
  // pending reboot (same marker the editor shows): the configured state
  // above is honest, but Windows still runs the old one until restart
  const pagefileState = checks.pagefile_pending
    ? `${pagefileText} · ${t.tweakPfPendingBadge}`
    : pagefileText;

  const chargerBad = checks.laptop && !checks.on_ac;

  /** one data row per health card: the attention section and the
      remaining-settings list share the SAME CheckCard, so a fix can never
      drift between them (edit once, both follow). */
  type CheckItem = {
    id: string;
    ok: boolean;
    funcIcon: ReactNode;
    name: string;
    state: string;
    hint: { title: string; body: string };
    /** null = read-only card (VT, charger): state text only, no button */
    onOpen: (() => void) | null;
  };
  // power/DVR/page file have an in-app Tools row: stay inside the app
  // and land on it. Without the link, keep the Windows page.
  const openInAppOr = (toolId: string, panel: string) => () => {
    if (onOpenTool) onOpenTool(toolId);
    // a Windows page that would not open must SAY so: the button used to
    // look exactly like one that does nothing
    else void api.openWindowsPanel(panel).catch(onActionFailure);
  };
  const items: CheckItem[] = [
    {
      id: "power",
      ok: checks.power_ok,
      funcIcon: <Zap size={15} />,
      name: t.checkPower,
      state: checks.power_ok ? t.powerOk(checks.power_name) : t.powerWarn(checks.power_name),
      hint: { title: t.checkPower, body: t.checkPowerHint },
      onOpen: openInAppOr("powerplan", "power"),
    },
    {
      id: "vt",
      ok: checks.vt_enabled,
      funcIcon: <Cpu size={15} />,
      name: t.checkVt,
      state: checks.vt_enabled ? t.vtOk : t.vtWarn,
      hint: { title: t.checkVt, body: t.checkVtHint },
      onOpen: null,
    },
    {
      id: "dvr",
      ok: !checks.game_dvr_enabled,
      funcIcon: <Video size={15} />,
      name: t.checkDvr,
      state: checks.game_dvr_enabled ? t.dvrWarn : t.dvrOk,
      hint: { title: t.checkDvr, body: t.tweakDvrHint },
      onOpen: openInAppOr("dvr", "gaming-captures"),
    },
    {
      id: "pagefile",
      ok: checks.pagefile_ok,
      funcIcon: <Database size={15} />,
      name: t.checkPagefile,
      state: pagefileState,
      hint: { title: t.checkPagefile, body: t.checkPagefileHint },
      onOpen: openInAppOr("pagefile", "system"),
    },
    // Memory Integrity lives in the Tools gaming rows like DVR: the
    // card reads the same live truth (ok = protection off, the
    // game-optimal state) and the button lands on the row.
    ...(checks.memory_integrity_supported
      ? [
          {
            id: "memoryintegrity",
            ok: checks.memory_integrity_off,
            funcIcon: <ShieldOff size={15} />,
            name: t.checkHvci,
            state: checks.memory_integrity_pending
              ? `${checks.memory_integrity_off ? t.checkHvciOff : t.checkHvciOn} · ${t.tweakHvciPendingBadge}`
              : checks.memory_integrity_off
                ? t.checkHvciOff
                : t.checkHvciOn,
            hint: { title: t.checkHvci, body: t.tweakHvciHint },
            onOpen: openInAppOr("memoryintegrity", "device-security"),
          } satisfies CheckItem,
        ]
      : []),
    // charger lives on laptops only - hidden on desktops, never a
    // placeholder row
    ...(checks.laptop
      ? [
          {
            id: "charger",
            ok: !chargerBad,
            funcIcon: <Plug size={15} />,
            name: t.checkCharger,
            state: chargerBad ? t.chargerWarn : t.chargerOk,
            hint: { title: t.checkCharger, body: t.checkChargerHint },
            onOpen: null,
          } satisfies CheckItem,
        ]
      : []),
  ];
  const warnItems = items.filter((item) => !item.ok);
  const openLabel = onOpenTool ? t.openInTools : t.openSettings;

  return (
    <div className="checks">
      {/* standing page header (the intro card below is one-shot guidance;
          this names the place and stays) */}
      <div className="page-head">
        <span className="page-head-text">
          <span className="page-head-title">{t.systemHealth}</span>
          <span className="page-head-sub">{t.checksHint}</span>
        </span>
      </div>
      {intro.show ? (
        <IntroCard
          title={t.introHealthTitle}
          body={t.introHealthBody}
          dismissLabel={t.dialog.dismiss}
          onDismiss={intro.dismiss}
        />
      ) : null}

      {/* one-glance verdict: derived from the five checks above, zero
          backend cost (counts warn cards, nothing more). No manual
          refresh here: the silent 30s poll plus window-focus and
          feature-state re-reads own freshness, and the error state keeps
          the only retry button (the one place no poll can rescue). */}
      <VerdictBanner
        ok={warnItems.length === 0}
        title={warnItems.length === 0 ? t.healthAllGood : t.healthNeedsTitle(warnItems.length)}
        sub={warnItems.length === 0 ? t.healthAllGoodSub : t.healthNeedsSub}
      />
      <SummaryArchive
        warnTitle={t.checkWarnBadge}
        archiveTitle={t.healthOtherSettings}
        warn={warnItems.map((item) => ({
          id: item.id,
          el: <CheckCard item={item} openLabel={openLabel} onHint={setHint} />,
        }))}
        all={items.map((item) => ({
          id: item.id,
          el: <CheckCard item={item} openLabel={openLabel} onHint={setHint} />,
        }))}
      />
      {/* background note behind a card's (?) button - the one unified
          Dialog, notice only */}
      {hint ? (
        <Dialog
          title={hint.title}
          body={hint.body}
          kind="notice"
          okLabel={t.dialog.ok}
          onClose={() => setHint(null)}
        />
      ) : null}
      {/* a shortcut that refused to open: the same notice surface, one
          modal at a time (the hint yields to it) */}
      {actionNotice ? (
        <Dialog
          title={actionNotice.title}
          body={actionNotice.body}
          kind="notice"
          okLabel={t.dialog.ok}
          onClose={clearActionNotice}
        />
      ) : null}
    </div>
  );
}

/** one health card: a single compact row (glyph, name, state, badge,
    background note behind the (?) button). The open shortcut renders
    on problem cards only - a healthy card has nowhere to send anyone.
    Featured warnings and archive rows share this card, so the rule can
    never drift between summary and list. */
function CheckCard(props: {
  item: {
    ok: boolean;
    funcIcon: ReactNode;
    name: string;
    state: string;
    hint: { title: string; body: string };
    onOpen: (() => void) | null;
  };
  openLabel: string;
  onHint: (hint: { title: string; body: string }) => void;
}) {
  const { item, openLabel, onHint } = props;
  const { t } = useLang();
  return (
    <div className={`card-sm check-row ${item.ok ? "verdict-ok" : "verdict-warn"}`}>
      <div className="check-top">
        <span className="icon-tile icon-func">{item.funcIcon}</span>
        <div className="switch-body">
          <span className="switch-name">
            {item.name}
            <button
              type="button"
              className="focus-ring-inset switch-hint"
              aria-label={t.hintAbout(item.name)}
              onClick={() => onHint(item.hint)}
            >
              <Info size={13} />
            </button>
          </span>
          <span className="switch-state">{item.state}</span>
        </div>
        <span className={`badge check-badge ${item.ok ? "ok" : "warn"}`}>
          {item.ok ? t.checkOkBadge : t.checkWarnBadge}
        </span>
      </div>
      {!item.ok && item.onOpen ? (
        <button className="focus-ring-inset row-act check-open" onClick={item.onOpen}>
          {openLabel}
        </button>
      ) : null}
    </div>
  );
}
