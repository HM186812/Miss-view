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

/** Which side panes the user closed with ✕ (each on its own). */
export interface ClosedPanes {
  activity: boolean;
  works: boolean;
}
export const NONE_CLOSED: ClosedPanes = { activity: false, works: false };

interface PaneProps {
  /** The chat's panes button is on: show even when empty. */
  pinned: boolean;
  /** ✕ was pressed on this pane: it stays hidden until reopened. */
  closed: boolean;
  onClose: () => void;
}

/** Left of her, with the chat open: the steps of the last message's work.
 *  On its own it shows only once she uses a tool (plain thinking stays in the
 *  bubble); the panes button keeps it open. ✕ hides only this pane, until the
 *  next message or the panes button opens it again. */
export function ActivityPane({ steps, busy, pinned, closed, onClose }: { steps: Step[]; busy: boolean } & PaneProps) {
  const [elapsed, setElapsed] = useState(0);

  useEffect(() => {
    if (!busy) return;
    const start = Date.now();
    setElapsed(0);
    const t = window.setInterval(() => setElapsed(Math.floor((Date.now() - start) / 1000)), 1000);
    return () => window.clearInterval(t);
  }, [busy]);

  if (closed || (!pinned && steps.length === 0)) return null;
  const failed = steps.some((s) => s.status === "error" || s.status === "denied");

  return (
    <section className="pane pane-left" data-hit aria-label="ການເຮັດວຽກ" aria-live="polite">
      <PaneHead onClose={onClose}>ການເຮັດວຽກ</PaneHead>
      {steps.length > 0 ? (
        <ol className="pane-list steps-list">
          {steps.map((st) => (
            <li key={`${st.step}-${st.call_id}`} className={st.status} title={st.detail}>
              <StepMark status={st.status} />
              <span>{st.summary}</span>
            </li>
          ))}
        </ol>
      ) : (
        <p className="pane-empty">
          {busy ? "ກຳລັງຄິດ, ຍັງບໍ່ໄດ້ໃຊ້ tool." : "ຍັງບໍ່ມີວຽກ. ເມື່ອນາງໃຊ້ tool, ແຕ່ລະຂັ້ນຈະຂຶ້ນຢູ່ນີ້."}
        </p>
      )}
      {busy ? (
        <footer>
          <span className="pane-time">{elapsed} ວິ</span>
          <button type="button" className="stop-btn" onClick={() => tools.stop()}>
            <Glyph name="stop" size={12} /> ຢຸດ <kbd>Esc</kbd>
          </button>
        </footer>
      ) : (
        steps.length > 0 && (
          <footer className={failed ? "pane-sum bad" : "pane-sum"}>
            <StepMark status={failed ? "error" : "done"} />
            {stepsSummary(steps)}
          </footer>
        )
      )}
    </section>
  );
}

/** Right of her, with the chat open: notes, files and pictures she made this session.
 *  On its own it shows only when there is something; the panes button keeps it
 *  open. ✕ hides only this pane, until she makes something new (`onNew`) or the
 *  panes button opens it again. */
export function WorksPane({ pinned, closed, onClose, onNew }: PaneProps & { onNew: () => void }) {
  const [works, setWorks] = useState<Work[]>([]);

  useEffect(() => {
    const load = () => docs.works().then(setWorks).catch(() => {});
    load();
    const off = listen<string>("doc-written", () => {
      onNew();
      load();
    });
    return () => {
      off.then((f) => f());
    };
    // onNew only clears a flag in App; subscribing once is enough.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  if (closed || (!pinned && works.length === 0)) return null;

  return (
    <section className="pane pane-right" data-hit aria-label="ຜົນງານ">
      <PaneHead onClose={onClose}>
        ຜົນງານ {works.length > 0 && <span className="pane-count">{works.length}</span>}
      </PaneHead>
      {works.length === 0 ? (
        <p className="pane-empty">ຍັງບໍ່ມີ. ໂນດ, ໄຟລ໌ ແລະ ຮູບທີ່ນາງສ້າງໃນຮອບນີ້ ຈະມາຢູ່ນີ້.</p>
      ) : (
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
      )}
    </section>
  );
}
