// All apps (D32): every app the hub keeps, in two groups, "In the main view"
// and "Not in the main view". Each row is the hub's with its Start or Stop and
// a Pin or Unpin. Pinning only changes what is seen, never what runs.
import { useLayoutEffect, useRef } from "preact/hooks";
import type { HostSnapshot } from "../bindings/HostSnapshot";
import { AppRow } from "../components/AppRow";
import { allAppsGroups } from "../model";
import type { Go } from "../main";

export function Apps({ snapshot, go }: { snapshot: HostSnapshot; go: Go }) {
  const groups = allAppsGroups(snapshot);
  // A panel opened from here goes Back here.
  const open: Go = (view) => go(view.name === "panel" ? { ...view, from: "apps" } : view);
  let row = 0;
  // A pin moves its row to the other group, which makes the row anew: the
  // keyboard focus then goes back to that app's button (D32).
  const kept = useRef<string | null>(null);
  const root = useRef<HTMLDivElement>(null);
  const track = (e: FocusEvent) => {
    kept.current = (e.target as HTMLElement).dataset?.pin ?? null;
  };
  useLayoutEffect(() => {
    const id = kept.current;
    if (!id) return;
    const button = root.current?.querySelector<HTMLElement>(`[data-pin="${CSS.escape(id)}"]`);
    if (button && document.activeElement !== button) button.focus();
  });
  return (
    <div class="flyout-inner" ref={root} onFocusIn={track}>
      <div class="list" role="group" aria-label="All apps">
        {groups.length === 0 && <p class="empty">No apps yet. An app appears here once it installs its manifest.</p>}
        {groups.map((g) => (
          <div key={g.heading}>
            <div class="group" role="heading" aria-level={2}>
              {g.heading}
            </div>
            {g.apps.map((app) => (
              <AppRow key={app.id} app={app} index={row++} go={open} compact={snapshot.settings.compact} pin />
            ))}
          </div>
        ))}
      </div>
    </div>
  );
}
