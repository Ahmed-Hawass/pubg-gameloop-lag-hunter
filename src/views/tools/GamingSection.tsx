// GamingSection.tsx - the gaming details page: eight live-mirrored
// switches. Owns its switch family (useTweaks), its reads, and its
// deep-link landing; the parent only routes which page shows.

import { useEffect, useRef, useState, type ReactNode, Fragment } from "react";
import {
  AppWindow,
  Expand,
  Eye,
  Gamepad2,
  Monitor,
  Mouse,
  RotateCw,
  ShieldOff,
  Video,
  Zap,
} from "lucide-react";
import { Button, EmptyState } from "../../components/components";
import { PageIntro, SummaryArchive, VerdictBanner, LINK_HIGHLIGHT_MS } from "../../components/sections";
import { useIntervalTick, BACKSTOP_POLL_MS } from "../../useIntervalTick";
import type { Notice } from "../../errors";
import { useLang } from "../../i18n";
import { SwitchRow } from "./SwitchRow";
import { isHiddenRowState } from "./summary";
import { TweaksErrorState } from "./TweaksErrorState";
import { useTweaks } from "./useTweaks";

export function GamingSection(props: {
  active: boolean;
  /** deep-link row id (null = no link); "pagefile" belongs to storage */
  linkTarget: string | null;
  onLinkDone: () => void;
  showHint: (title: string, body: string) => void;
  failNotice: (notice: Notice | null) => void;
  /** reveal rows this Windows cannot run, greyed with their reason
      (owned by App like the theme: pills, link, and page share it) */
  showUnsupported: boolean;
  onShowUnsupported: () => void;
  /** back control from the shell, rendered at the header row end */
  headerTrail?: ReactNode;
}) {
  const { active, linkTarget, onLinkDone, showHint, failNotice, showUnsupported, onShowUnsupported, headerTrail } = props;
  const { t } = useLang();
  const tweaks = useTweaks(failNotice);
  /** deep-link highlight row id: ringed for a moment, cleared with the link */
  const [linkedId, setLinkedId] = useState<string | null>(null);
  /** the details list element: the link landing scrolls within it */
  const listRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!active) return;
    // no fresh reads while a flip is in flight (the busy gate is a ref,
    // so this is exact even for a focus storm): the verified result is
    // the truth until it lands, and a mid-flip read could only paint
    // the pre-flip state over it
    if (tweaks.isBusy()) return;
    void tweaks.reloadSwitches();
    // the read contract is about a DETAILS page being visible, not the
    // tab alone; reload's identity is not part of the subscription contract
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active]);

  // returning from Windows Settings (after flipping something by hand)
  // re-reads live: the switch must mirror what Windows says now.
  // Skipped mid-flip (same guard as the open effect): the UAC round-trip
  // always passes through the secure desktop, so a focus storm is
  // guaranteed exactly when a stale read would hurt most.
  useEffect(() => {
    if (!active) return;
    const onFocus = () => {
      if (tweaks.isBusy()) return;
      void tweaks.reloadSwitches();
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
    // same as above: reload's identity is not part of the subscription
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [active]);

  // slow backstop poll: an external change while the page sits open
  // (GameLoop client update, another tool, group policy) would otherwise
  // lie until re-entry. 60s of cheap reads (registry plus three native
  // powercfg calls, tens of ms on the blocking pool); skipped mid-flip,
  // off-tab, and while the document is hidden.
  useIntervalTick(
    active,
    BACKSTOP_POLL_MS,
    () => {
      if (tweaks.isBusy()) return;
      void tweaks.reloadSwitches();
    },
  );

  // deep-link: a health card jumps to a row here. The parent opened this
  // page first (the open effect above fired the live read); this effect
  // scrolls once data arrives.
  useEffect(() => {
    if (!linkTarget || linkTarget === "pagefile" || !tweaks.ready) return;
    const target = linkTarget;
    // match by dataset equality, never selector interpolation: linkTarget
    // is a string from the parent and must not reshape the query
    const row = [
      ...(listRef.current?.querySelectorAll<HTMLElement>("[data-tweak]") ?? []),
    ].find((el) => el.dataset.tweak === target);
    if (!row) {
      // the linked row is not rendered on this machine (hidden and not
      // revealed, never disabled): clear the link instead of re-firing
      // on every visit. Revealed rows land and ring like live ones.
      onLinkDone();
      return;
    }
    setLinkedId(target);
    row.scrollIntoView({ behavior: "smooth", block: "center" });
    row
      .querySelector<HTMLButtonElement>("button.switch, button.pf-name-btn")
      ?.focus({ preventScroll: true });
    const timer = window.setTimeout(() => {
      setLinkedId(null);
      onLinkDone();
    }, LINK_HIGHLIGHT_MS);
    return () => window.clearTimeout(timer);
    // one-shot per link arrival, like the Reports openId effect
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [linkTarget, tweaks.ready]);

  if (!tweaks.ready) {
    // details wait for a real read: a dead shell must never show, and a
    // FAILED first read surfaces as an honest error instead of an eternal
    // "Loading..." - Retry (or the window-focus retry) is the rescue.
    // Background refresh failures keep the rows above instead.
    return (
      <div className="check-list">
        <PageIntro
          id="gaming"
          headerTitle={t.toolGamingTweaks}
          headerSub={t.toolGamingTweaksDesc}
          cardTitle={t.introGamingTitle}
          cardBody={t.introGamingBody}
          headerTrail={headerTrail}
        />
        {tweaks.loadError !== null ? (
          <TweaksErrorState
            hint={tweaks.loadError}
            onRetry={() => void tweaks.reloadSwitches()}
          />
        ) : (
          <EmptyState
            icon={<RotateCw size={18} />}
            title={t.loading}
            hint=""
            spin
          />
        )}
      </div>
    );
  }

  /** one row per tweak: the attention section and the remaining-settings
      archive render the SAME SwitchRow below (edit once, both follow). A row
      counts as needing attention only when rendered AND off: hidden
      rows do not exist, disabled rows wait on GameLoop. */
  type TweakRow = { id: string; off: boolean; el: ReactNode };
  const rows: TweakRow[] = [];
  /** rows this Windows cannot run: rendered greyed in the archive only
      (never banner, never featured - attention stays actionable),
      only under the show-unsupported preference, each with the exact
      cause the engine named (an unknown cause stays hidden: a row that
      cannot explain itself must not render). No effect line: a timing
      for something that can never apply would be a guess. */
  const unsupported: { id: string; el: ReactNode }[] = [];
  if (!isHiddenRowState(tweaks.powerState)) {
    rows.push({
      id: "powerplan",
      off: tweaks.powerState === "off",
      el: (
        <SwitchRow
          tweakId="powerplan"
          linked={linkedId === "powerplan"}
          on={tweaks.powerState === "on"}
          func={<Zap size={15} />}
          name={t.tweakPowerTitle}
          effect={t.tweakEffectNow}
          hintTitle={t.tweakPowerTitle}
          hintBody={t.tweakPowerHint}
          onHint={showHint}
          busy={tweaks.tweakBusy}
          onFlip={(next) => void tweaks.flipTweak("powerplan", next)}
        />
      ),
    });
  } else if (showUnsupported && tweaks.powerState !== "hidden") {
    unsupported.push({
      id: "powerplan",
      el: (
        <SwitchRow
          tweakId="powerplan"
          linked={linkedId === "powerplan"}
          on={false}
          func={<Zap size={15} />}
          name={t.tweakPowerTitle}
          hintTitle={t.tweakPowerTitle}
          hintBody={t.tweakPowerHint}
          onHint={showHint}
          busy={tweaks.tweakBusy}
          disabled
          disabledHint={
            tweaks.powerState === "hidden_ultimate" ? t.tweakHiddenUltimate : t.tweakHiddenS0
          }
        />
      ),
    });
  }
  if (tweaks.dvrOn !== null) {
    rows.push({
      id: "dvr",
      off: !tweaks.dvrOn,
      el: (
        <SwitchRow
          tweakId="dvr"
          linked={linkedId === "dvr"}
          on={tweaks.dvrOn}
          func={<Video size={15} />}
          name={t.tweakDvrTitle}
          effect={t.tweakEffectNow}
          hintTitle={t.tweakDvrTitle}
          hintBody={t.tweakDvrHint}
          onHint={showHint}
          busy={tweaks.tweakBusy}
          onFlip={(next) => void tweaks.flipTweak("dvr", next)}
        />
      ),
    });
  }
  if (tweaks.gameModeOn !== null) {
    rows.push({
      id: "gamemode",
      off: !tweaks.gameModeOn,
      el: (
        <SwitchRow
          tweakId="gamemode"
          linked={linkedId === "gamemode"}
          on={tweaks.gameModeOn}
          func={<Gamepad2 size={15} />}
          name={t.tweakGameModeTitle}
          hintTitle={t.tweakGameModeTitle}
          hintBody={t.tweakGameModeHint}
          onHint={showHint}
          busy={tweaks.tweakBusy}
          onFlip={(next) => void tweaks.flipTweak("gamemode", next)}
        />
      ),
    });
  }
  if (!isHiddenRowState(tweaks.fsoState)) {
    rows.push({
      id: "fso",
      off: tweaks.fsoState === "off",
      el: (
        <SwitchRow
          tweakId="fso"
          linked={linkedId === "fso"}
          on={tweaks.fsoState === "on"}
          func={<Expand size={15} />}
          name={t.tweakFsoTitle}
          effect={t.tweakEffectReopen}
          hintTitle={t.tweakFsoTitle}
          hintBody={t.tweakFsoHint}
          onHint={showHint}
          busy={tweaks.tweakBusy}
          disabled={tweaks.fsoState === "disabled_gameloop_not_found"}
          disabledHint={t.tweakNeedsGameloop}
          onFlip={(next) => void tweaks.flipTweak("fso", next)}
        />
      ),
    });
  }
  if (tweaks.wgcOn !== null) {
    rows.push({
      id: "windowedopt",
      off: !tweaks.wgcOn,
      el: (
        <SwitchRow
          tweakId="windowedopt"
          linked={linkedId === "windowedopt"}
          on={tweaks.wgcOn}
          func={<AppWindow size={15} />}
          name={t.tweakWindowedTitle}
          effect={t.tweakEffectReopen}
          hintTitle={t.tweakWindowedTitle}
          hintBody={t.tweakWindowedHint}
          onHint={showHint}
          busy={tweaks.tweakBusy}
          onFlip={(next) => void tweaks.flipTweak("windowedopt", next)}
        />
      ),
    });
  } else if (showUnsupported) {
    // null means exactly one thing (below Win11: the only gate,
    // windowed_opt_supported), so the reason needs no backend switch
    unsupported.push({
      id: "windowedopt",
      el: (
        <SwitchRow
          tweakId="windowedopt"
          linked={linkedId === "windowedopt"}
          on={false}
          func={<AppWindow size={15} />}
          name={t.tweakWindowedTitle}
          hintTitle={t.tweakWindowedTitle}
          hintBody={t.tweakWindowedHint}
          onHint={showHint}
          busy={tweaks.tweakBusy}
          disabled
          disabledHint={t.tweakNeedsWin11}
        />
      ),
    });
  }
  if (!isHiddenRowState(tweaks.gpuState)) {
    rows.push({
      id: "gpupref",
      off: tweaks.gpuState === "off",
      el: (
        <SwitchRow
          tweakId="gpupref"
          linked={linkedId === "gpupref"}
          on={tweaks.gpuState === "on"}
          func={<Monitor size={15} />}
          name={t.tweakGpuTitle}
          effect={t.tweakEffectReopen}
          hintTitle={t.tweakGpuTitle}
          hintBody={t.tweakGpuHint}
          onHint={showHint}
          busy={tweaks.tweakBusy}
          disabled={tweaks.gpuState === "disabled_gameloop_not_found"}
          disabledHint={t.tweakNeedsGameloop}
          onFlip={(next) => void tweaks.flipTweak("gpupref", next)}
        />
      ),
    });
  } else if (showUnsupported && tweaks.gpuState !== "hidden") {
    // below Win10 1803 is the only gate the backend names here
    unsupported.push({
      id: "gpupref",
      el: (
        <SwitchRow
          tweakId="gpupref"
          linked={linkedId === "gpupref"}
          on={false}
          func={<Monitor size={15} />}
          name={t.tweakGpuTitle}
          hintTitle={t.tweakGpuTitle}
          hintBody={t.tweakGpuHint}
          onHint={showHint}
          busy={tweaks.tweakBusy}
          disabled
          disabledHint={t.tweakNeeds1803}
        />
      ),
    });
  }
  if (tweaks.mouseOn !== null) {
    rows.push({
      id: "mouse",
      off: !tweaks.mouseOn,
      el: (
        <SwitchRow
          tweakId="mouse"
          linked={linkedId === "mouse"}
          on={tweaks.mouseOn}
          func={<Mouse size={15} />}
          name={t.tweakMouseTitle}
          effect={t.tweakEffectSignin}
          hintTitle={t.tweakMouseTitle}
          hintBody={t.tweakMouseHint}
          onHint={showHint}
          busy={tweaks.tweakBusy}
          onFlip={(next) => void tweaks.flipTweak("mouse", next)}
        />
      ),
    });
  }
  if (!isHiddenRowState(tweaks.hvciState)) {
    rows.push({
      id: "memoryintegrity",
      off: tweaks.hvciState === "off",
      el: (
        <SwitchRow
          tweakId="memoryintegrity"
          linked={linkedId === "memoryintegrity"}
          on={tweaks.hvciState === "on"}
          func={<ShieldOff size={15} />}
          name={t.tweakHvciTitle}
          effect={t.tweakEffectRestart}
          hintTitle={t.tweakHvciTitle}
          hintBody={t.tweakHvciHint}
          onHint={showHint}
          busy={tweaks.tweakBusy}
          disabled={tweaks.hvciState === "locked_policy"}
          disabledHint={t.tweakHvciLockedReason}
          onFlip={(next) => void tweaks.flipTweak("memoryintegrity", next)}
        />
      ),
    });
  } else if (showUnsupported && tweaks.hvciState === "hidden_old_build") {
    // pre-1803 is the only gate the backend names here (same shape as
    // the GPU row above)
    unsupported.push({
      id: "memoryintegrity",
      el: (
        <SwitchRow
          tweakId="memoryintegrity"
          linked={linkedId === "memoryintegrity"}
          on={false}
          func={<ShieldOff size={15} />}
          name={t.tweakHvciTitle}
          hintTitle={t.tweakHvciTitle}
          hintBody={t.tweakHvciHint}
          onHint={showHint}
          busy={tweaks.tweakBusy}
          disabled
          disabledHint={t.tweakNeeds1803}
        />
      ),
    });
  }
  const offRows = rows.filter((r) => r.off);
  /** hidden rows the preference reveals: counted for the discover
      line below (a hidden row the user can never see needs an
      invitation), never for the banner or featured (attention stays
      actionable). fso never hides (its worst case is a fixable
      disabled), so only the four hiding rows count. */
  const hiddenCount =
    (isHiddenRowState(tweaks.powerState) ? 1 : 0) +
    (isHiddenRowState(tweaks.gpuState) ? 1 : 0) +
    (isHiddenRowState(tweaks.hvciState) ? 1 : 0) +
    (tweaks.wgcOn === null ? 1 : 0);

  return (
    <>
      {/* standing page header plus the one-shot card below it (the
          header keeps the section name; the card keeps its own
          friendly title, never the same words twice) */}
      <PageIntro
        id="gaming"
        headerTitle={t.toolGamingTweaks}
        headerSub={t.toolGamingTweaksDesc}
        cardTitle={t.introGamingTitle}
        cardBody={t.introGamingBody}
        headerTrail={headerTrail}
      />
      {/* one-glance verdict, same pattern as the health tab: derived
          from the rendered rows, zero backend cost */}
      <VerdictBanner
        ok={offRows.length === 0}
        title={offRows.length === 0 ? t.tweakBannerGood : t.tweakBannerNeeds(offRows.length)}
        sub={offRows.length === 0 ? t.tweakBannerGoodSub : t.tweakBannerNeedsSub}
      />

      {/* discover line: hidden rows are invisible by design, so without
          this no one could ever learn the preference exists */}
      {!showUnsupported && hiddenCount > 0 ? (
        <Button
          label={t.showUnsupportedLink}
          icon={<Eye size={14} />}
          variant="ghost"
          onClick={onShowUnsupported}
        />
      ) : null}

      {/* featured off-rows above the remaining ones: each row renders once,
          either as a warning or in the archive below */}
      {/* hidden until read: a feature the Windows build lacks stays
          hidden - a dead switch must never be shown */}
      <SummaryArchive
        warnTitle={t.checkWarnBadge}
        archiveTitle={t.tweakOtherTweaks}
        warn={offRows.map((r) => ({ id: r.id, el: r.el }))}
        all={rows.map((r) => ({ id: r.id, el: r.el }))}
        tail={unsupported.map((r) => (
          <Fragment key={`${r.id}-unsupported`}>{r.el}</Fragment>
        ))}
        listRef={listRef}
      />
    </>
  );
}
