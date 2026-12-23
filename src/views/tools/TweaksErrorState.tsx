// TweaksErrorState.tsx - the one honest error surface for a details page
// whose first live read failed: the translated reason plus a Retry that
// re-reads the switches. Never wipes already-loaded rows (background
// refresh failures keep the last known truth, see useTweaks).

import { RotateCw, SlidersHorizontal } from "lucide-react";
import { Button, EmptyState } from "../../components/components";
import { useLang } from "../../i18n";

export function TweaksErrorState(props: {
  hint: string;
  onRetry: () => void;
}) {
  const { hint, onRetry } = props;
  const { t } = useLang();
  return (
    <>
      <div className="procs-retry">
        <Button
          label={t.refresh}
          icon={<RotateCw size={14} />}
          variant="ghost"
          onClick={onRetry}
        />
      </div>
      <EmptyState
        icon={<SlidersHorizontal size={18} />}
        title={t.dialog.somethingWrong}
        hint={hint}
      />
    </>
  );
}
