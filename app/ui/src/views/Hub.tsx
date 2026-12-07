// The hub: status card, one row per app with its one action, and N8 Tray
// itself. Every figure is the host's; this only lays them out.
import type { HostSnapshot } from "../bindings/HostSnapshot";
import { hideWindow, openHost, setSetting } from "../api";
import { UpdateBanner } from "../components/UpdateBanner";
import { AppIcon, GenericIcon } from "../components/AppIcon";
import { AppRow } from "../components/AppRow";
import { Spark } from "../components/Charts";
import { Glyph } from "../components/Glyph";
import { memory } from "../format";
import { hasHistory, levelWords, mainViewApps, sections, statusCard } from "../model";
import type { Go } from "../main";

export function HubHead({ snapshot, go }: { snapshot: HostSnapshot; go: Go }) {
  return (
    <header class="head">
      <AppIcon id="n8tray" path={null} small />
      <h1 class="title" id="title">
        N8 Tray
      </h1>
      <span class={`pill ${snapshot.level}`}>{levelWords(snapshot.level)}</span>
      <span class="grow" />
      <button class="iconbtn" aria-label="Settings" title="Settings" onClick={() => go({ name: "settings" })}>
        <Glyph name="gear" />
      </button>
      <CloseButton />
    </header>
  );
}

export function CloseButton() {
  return (
    <button class="iconbtn" aria-label="Hide N8 Tray" title="Hide" onClick={() => hideWindow()}>
      <Glyph name="close" size={12} />
    </button>
  );
}

export function Hub({ snapshot, go }: { snapshot: HostSnapshot; go: Go }) {
  const apps = mainViewApps(snapshot);
  const compact = snapshot.settings.compact;
  const card = statusCard(snapshot);
  let row = 0;
  return (
    <div class="flyout-inner">
      <UpdateBanner update={snapshot.update} />
      <button class="status" onClick={() => go({ name: "details" })}>
        <span>
          <span class="big" style={{ display: "block" }}>
            {card.big}
          </span>
          <span class="small" style={{ display: "block" }}>
            {card.small}
          </span>
        </span>
        <span class="more">Details</span>
      </button>
      <div class="list" role="group" aria-label="Apps">
        {apps.length === 0 && !snapshot.more && <p class="empty">No apps yet. An app appears here once it installs its manifest.</p>}
        {sections(apps).map((g) => (
          <div key={g.name ?? "-"}>
            {g.name && (
              <div class="group" aria-hidden="true">
                {g.name}
              </div>
            )}
            {g.apps.map((app) => (
              <AppRow key={app.id} app={app} index={row++} go={go} compact={compact} />
            ))}
          </div>
        ))}
        {snapshot.problems.map((p) => (
          <div class="app" key={p.file}>
            <div class="app-main static" role="note">
              <span class="appicon" aria-hidden="true">
                <GenericIcon />
                <span class="dot problem" />
              </span>
              <span class="text">
                <span class="name" style={{ display: "block" }}>
                  {p.id ?? p.file}
                </span>
                <span class="line problem wrap" style={{ display: "block" }}>
                  {p.message}
                </span>
              </span>
              <span />
            </div>
          </div>
        ))}
        {snapshot.more && (
          <button class={`more-line${compact ? " compact" : ""}`} data-row={row++} data-part="main" aria-description="Opens All apps" onClick={() => go({ name: "apps" })}>
            <span class="grow">{snapshot.more.text}</span>
            <Glyph name="chevron" size={11} />
          </button>
        )}
        <div class="divider" aria-hidden="true" />
        <TrayRow snapshot={snapshot} index={row++} go={go} compact={compact} />
      </div>
    </div>
  );
}

function TrayRow({ snapshot, index, go, compact }: { snapshot: HostSnapshot; index: number; go: Go; compact: boolean }) {
  const t = snapshot.tray;
  const figure = memory(t.privateMb ?? t.rssMb);
  return (
    <div class={`app${compact ? " compact" : ""}`}>
      <button class="app-main" data-row={index} data-part="main" onClick={() => go({ name: "details" })}>
        <AppIcon id="n8tray" path={null} level="ok" tiny={compact} />
        {compact ? (
          <span class="text one">
            <span class="name">N8 Tray</span>
            <span class="line">This app</span>
          </span>
        ) : (
          <span class="text">
            <span class="name" style={{ display: "block" }}>
              N8 Tray
            </span>
            <span class="line" style={{ display: "block" }}>
              This app
            </span>
          </span>
        )}
        <span class="right">
          {!compact && hasHistory(t.history?.memoryMb) && <Spark values={t.history!.memoryMb} />}
          {compact ? (
            <b class="fig-one">{figure}</b>
          ) : (
            <span class="fig">
              <b>{figure}</b>
              {t.windowMb > 0 && (
                <>
                  <br />
                  window {memory(t.windowPrivateMb ?? t.windowMb)}
                </>
              )}
            </span>
          )}
        </span>
      </button>
      <span class="act" style={{ width: compact ? "24px" : "26px" }} />
    </div>
  );
}

export function HubFoot({ snapshot, go }: { snapshot: HostSnapshot; go: Go }) {
  const s = snapshot.settings;
  const locked = s.signInForeign || s.error !== null;
  return (
    <footer class="foot">
      <button
        class="link"
        role="switch"
        aria-checked={s.launchAtSignIn}
        disabled={locked}
        title={s.signInForeign ? "Another program made the sign-in entry; N8 Tray leaves it alone" : undefined}
        onClick={() => setSetting("launchAtSignIn", !s.launchAtSignIn)}
      >
        <Glyph name={s.launchAtSignIn ? "check" : "box"} /> Start at sign-in
      </button>
      <span class="grow" />
      <button class="link" onClick={() => go({ name: "history" })}>
        <Glyph name="history" /> History
      </button>
      <button class="link" onClick={() => openHost("log")}>
        <Glyph name="file" /> Log
      </button>
    </footer>
  );
}
