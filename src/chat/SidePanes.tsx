import { useEffect, useState, type ReactNode } from "react";
import { listen } from "@tauri-apps/api/event";
import { tools, type Step } from "../tools/tools";
import { badgeOf, docs, type Work } from "../docs/docs";
import { Glyph, StepMark } from "./glyphs";
import { stepsSummary } from "./progress";
import "./panes.css";

/** A pane's title row with its close button. */
function PaneHead({ children, onClose }: { children: ReactNode; onClose: () => void }) {
  return (
    <header>
      <span className="pane-title">{children}</span>
      <button type="button" className="pane-close" onClick={onClose} aria-label="ປິດ" title="ປິດ">
        <Glyph name="close" size={12} />
      </button>
    </header>
  );
}

/** Left of her, with the chat open: the steps of the last message's work.
 *  Shown only once she uses a tool (plain thinking stays in the bubble).
 *  Closing hides it until the next message brings new steps. */
export function ActivityPane({ steps, busy }: { steps: Step[]; busy: boolean }) {
  const [elapsed, setElapsed] = useState(0);
  const [closed, setClosed] = useState(false);

  // Each new message clears the steps: its work shows the pane again.
  useEffect(() => {
    if (steps.length === 0) setClosed(false);
  }, [steps.length]);

  useEffect(() => {
    if (!busy) return;
    const start = Date.now();
    setElapsed(0);
    const t = window.setInterval(() => setElapsed(Math.floor((Date.now() - start) / 1000)), 1000);
    return () => window.clearInterval(t);
  }, [busy]);

  if (steps.length === 0 || closed) return null;
  const failed = steps.some((s) => s.status === "error" || s.status === "denied");

  return (
    <section className="pane pane-left" data-hit aria-label="ການເຮັດວຽກ" aria-live="polite">
      <PaneHead onClose={() => setClosed(true)}>ການເຮັດວຽກ</PaneHead>
      <ol className="pane-list steps-list">
        {steps.map((st) => (
          <li key={`${st.step}-${st.call_id}`} className={st.status} title={st.detail}>
            <StepMark status={st.status} />
            <span>{st.summary}</span>
          </li>
        ))}
      </ol>
      {busy ? (
        <footer>
          <span className="pane-time">{elapsed} ວິ</span>
          <button type="button" className="stop-btn" onClick={() => tools.stop()}>
            <Glyph name="stop" size={12} /> ຢຸດ <kbd>Esc</kbd>
          </button>
        </footer>
      ) : (
        <footer className={failed ? "pane-sum bad" : "pane-sum"}>
          <StepMark status={failed ? "error" : "done"} />
          {stepsSummary(steps)}
        </footer>
      )}
    </section>
  );
}

/** Right of her, with the chat open: notes, files and pictures she made this session.
 *  Shown only when there is something; closing hides it until she makes the next one. */
export function WorksPane() {
  const [works, setWorks] = useState<Work[]>([]);
  const [closed, setClosed] = useState(false);

  useEffect(() => {
    const load = () => docs.works().then(setWorks).catch(() => {});
    load();
    const off = listen<string>("doc-written", () => {
      setClosed(false);
      load();
    });
    return () => {
      off.then((f) => f());
    };
  }, []);

  if (works.length === 0 || closed) return null;

  return (
    <section className="pane pane-right" data-hit aria-label="ຜົນງານ">
      <PaneHead onClose={() => setClosed(true)}>
        ຜົນງານ <span className="pane-count">{works.length}</span>
      </PaneHead>
      <ul className="pane-list works-list">
        {works.map((w) => (
          <li key={w.path}>
            <button type="button" onClick={() => docs.focus(w.path).catch(() => {})} title={w.path}>
              <span className="work-badge">{badgeOf(w.name)}</span>
              <span className="work-name">{w.name}</span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}
