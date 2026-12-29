// sections.tsx - shared page-section shapes: the one-glance verdict
// banner and the featured-plus-archive list shared by Checks, Gaming,
// and Storage, plus the one-shot page intro (standing header row with
// an optional back control, one-shot card below it at full width).
// Every view shared one copy of each; edit once here and all follow.
// Class names stay identical, so no test or style changes ride along.

import { Fragment, type ReactNode, type RefObject } from "react";
import { AlertTriangle, CheckCircle2 } from "lucide-react";
import { IntroCard } from "./components";
import { useLang } from "../i18n";
import { useIntroCard } from "../useIntroCard";

/** one-glance verdict: icon plus title plus sub, tone by the count. */
export function VerdictBanner(props: { ok: boolean; title: string; sub: string }) {
  const { ok, title, sub } = props;
  return (
    <div className={`health-banner ${ok ? "ok" : "warn"}`}>
      {ok ? <CheckCircle2 size={20} /> : <AlertTriangle size={20} />}
      <div>
        <div className="hb-title">{title}</div>
        <div className="hb-sub">{sub}</div>
      </div>
    </div>
  );
}

/** one attention row: the caller owns the element, this owns the keys. */
export interface AttentionRow {
  id: string;
  el: ReactNode;
}

/** warnings needing attention above the remaining rows: every row renders
    once, either featured (matching a warn id) or in the archive below.
    An empty warn list hides the featured section; an empty remaining list
    with no tail hides the archive section. Visibility of the whole block
    stays with the caller (Storage hides it while unread). */
export function SummaryArchive(props: {
  warnTitle: string;
  archiveTitle: string;
  warn: AttentionRow[];
  all: AttentionRow[];
  /** extra archive tail (revealed-unsupported rows): caller-keyed */
  tail?: ReactNode;
  /** the whole block (featured + archive) for deep-link row lookups */
  listRef?: RefObject<HTMLDivElement | null>;
}) {
  const { warnTitle, archiveTitle, warn, all, tail, listRef } = props;
  const warnIds = new Set(warn.map((r) => r.id));
  const rest = all.filter((r) => !warnIds.has(r.id));
  const hasTail = Array.isArray(tail) ? tail.length > 0 : Boolean(tail);
  const showArchive = rest.length > 0 || hasTail;
  return (
    <div className="summary-archive" ref={listRef}>
      {warn.length > 0 ? (
        <section>
          <h3 className="health-section-title">{warnTitle}</h3>
          <div className="check-list">
            {warn.map((r) => (
              <Fragment key={`${r.id}-featured`}>{r.el}</Fragment>
            ))}
          </div>
        </section>
      ) : null}
      {showArchive ? (
        <section>
          <h3 className="health-section-title">{archiveTitle}</h3>
          <div className="check-list">
            {rest.map((r) => (
              <Fragment key={`${r.id}-archive`}>{r.el}</Fragment>
            ))}
            {tail}
          </div>
        </section>
      ) : null}
    </div>
  );
}

/** deep-link highlight lifetime: the ringed row settles back after one
    beat in Gaming and Pagefile alike (a single constant, not two
    literals counting the same seconds). */
export const LINK_HIGHLIGHT_MS = 2200;

/** standing page header plus the one-shot guidance card below it: the
    header names the place on every visit (loading, error, and empty
    states included), the card explains it once until dismissed.
    Replaces the identical header-plus-conditional in every view.
    The header sub is always the short scope line, never the card body
    (both visible at once must never read the same sentence twice).
    The card always rides BELOW the header row at full width (never
    beside the back control: a squeezed card reads broken next to a
    full-width verdict banner). Callers with a back control pass it as
    headerTrail; the row keeps the header, the card keeps the width.
    Mount-timing contract: use only where no early return precedes it
    (the hook must fire on mount, not one tick after the data lands, or
    the card pops in late - ChecksView keeps its own top-level call for
    this reason). Title plus body, no icon: headers went plain text
    everywhere. */
export function PageIntro(props: {
  id: string;
  headerTitle: string;
  headerSub: string;
  cardTitle: string;
  cardBody: string;
  /** back control: rides the header row at the inline end (Tools
      sections only - pages without one render the header alone) */
  headerTrail?: ReactNode;
}) {
  const { id, headerTitle, headerSub, cardTitle, cardBody, headerTrail } = props;
  const { t } = useLang();
  const intro = useIntroCard(id);
  return (
    <div className="page-intro">
      <div className="section-top">
        <div className="page-head">
          <span className="page-head-text">
            <span className="page-head-title">{headerTitle}</span>
            <span className="page-head-sub">{headerSub}</span>
          </span>
        </div>
        {headerTrail}
      </div>
      {intro.show ? (
        <IntroCard
          title={cardTitle}
          body={cardBody}
          dismissLabel={t.dialog.dismiss}
          onDismiss={intro.dismiss}
        />
      ) : null}
    </div>
  );
}
