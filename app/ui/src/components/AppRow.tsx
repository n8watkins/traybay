// One app's row: Normal (two lines) or Compact (one line, D35), with its one
// action and, in All apps, a Pin or Unpin button after it. Every figure is
// the host's; this only lays them out.
import type { AppView } from "../bindings/AppView";
import { setSetting } from "../api";
import type { Go } from "../main";
import { hasHistory, pinWords, rowAction, rowFigures, rowLine } from "../model";
import { ActionButton } from "./ActionButton";
import { AppIcon } from "./AppIcon";
import { Spark } from "./Charts";

export function AppRow({
  app,
  index,
  go,
  compact,
  pin,
}: {
  app: AppView;
  index: number;
  go: Go;
  compact: boolean;
  /** All apps: the row also has Pin or Unpin. */
  pin?: boolean;
}) {
  const action = rowAction(app);
  const line = rowLine(app);
  const figures = rowFigures(app);
  const history = app.history?.memoryMb;
  const words = pinWords(app);
  const open = () => go({ name: "panel", id: app.id });
  const state = (app.pending ?? app.words) !== line.text && <span class="sr-only">, {app.pending ?? app.words},</span>;
  return (
    <div class={`app${compact ? " compact" : ""}${pin && !compact ? " pinrow" : ""}`}>
      <button class="app-main" data-row={index} data-part="main" title={app.detail ?? undefined} onClick={open}>
        <AppIcon id={app.id} path={app.icon} level={app.level} tiny={compact} />
        {compact ? (
          <span class="text one">
            <span class="name">
              {app.name}
              {state}
            </span>
            <span class={`line ${line.tone}`}>{line.text}</span>
          </span>
        ) : (
          <span class="text">
            <span class="name" style={{ display: "block" }}>
              {app.name}
              {state}
            </span>
            <span class={`line ${line.tone}`} style={{ display: "block" }}>
              {line.text}
            </span>
          </span>
        )}
        <span class="right">
          {/* All apps: Pin or Unpin takes the sparkline's slot while the row is hovered or has the focus (D32). */}
          {!compact && pin && <span class="slot">{app.running && hasHistory(history) && <Spark values={history!} />}</span>}
          {!compact && !pin && app.running && hasHistory(history) && <Spark values={history!} />}
          {figures &&
            (compact ? (
              <b class="fig-one">{figures.memory}</b>
            ) : (
              <span class="fig">
                <b>{figures.memory}</b>
                {figures.sub && (
                  <>
                    <br />
                    {figures.sub}
                  </>
                )}
              </span>
            ))}
          {!figures && pin && !compact && <span class="fig" />}
        </span>
      </button>
      {action ? <ActionButton app={app} action={action} row={index} /> : <span class="act" style={{ width: compact ? "24px" : "26px" }} />}
      {pin && (
        <button
          class="small-btn pin"
          data-row={index}
          data-part="pin"
          data-pin={app.id}
          aria-label={words.label}
          title={words.hint}
          onClick={() => setSetting("pinned", !app.pinned, app.id)}
        >
          {words.text}
        </button>
      )}
    </div>
  );
}
