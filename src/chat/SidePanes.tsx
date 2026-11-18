import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { tools, type Step } from "../tools/tools";
import { badgeOf, docs, type Work } from "../docs/docs";
import { Glyph, StepMark } from "./glyphs";
import { stepsSummary, thinkingText } from "./progress";
import "./panes.css";

/** Left of her, with the chat open: what she is doing (or did) for the last message. */
export function ActivityPane({ steps, busy }: { steps: Step[]; busy: boolean }) {
  const [elapsed, setElapsed] = useState(0);

  useEffect(() => {
    if (!busy) return;
    const start = Date.now();
    setElapsed(0);
    const t = window.setInterval(() => setElapsed(Math.floor((Date.now() - start) / 1000)), 1000);
    return () => window.clearInterval(t);
  }, [busy]);

  const failed = steps.some((s) => s.status === "error" || s.status === "denied");

  return (
    <section className="pane pane-left" data-hit aria-label="ການເຮັດວຽກ" aria-live="polite">
      <header>ການເຮັດວຽກ</header>
      {steps.length > 0 ? (
        <ol className="pane-list steps-list">
          {steps.map((st) => (
            <li key={`${st.step}-${st.call_id}`} className={st.status} title={st.detail}>
              <StepMark status={st.status} />
              <span>{st.summary}</span>
            </li>
          ))}
        </ol>
      ) : busy ? (
        <p className="pane-now">
          <StepMark status="running" />
          {thinkingText(elapsed, steps)}
        </p>
      ) : (
        <p className="pane-empty">ຍັງບໍ່ມີວຽກ. ສັ່ງໃຫ້ນາງເຮັດຫຍັງ ແລ້ວແຕ່ລະຂັ້ນຈະຂຶ້ນຢູ່ນີ້.</p>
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

/** Right of her, with the chat open: notes, files and pictures she made this session. */
export function WorksPane() {
  const [works, setWorks] = useState<Work[]>([]);

  useEffect(() => {
    const load = () => docs.works().then(setWorks).catch(() => {});
    load();
    const off = listen<string>("doc-written", load);
    return () => {
      off.then((f) => f());
    };
  }, []);

  return (
    <section className="pane pane-right" data-hit aria-label="ຜົນງານ">
      <header>
        ຜົນງານ {works.length > 0 && <span className="pane-count">{works.length}</span>}
      </header>
      {works.length > 0 ? (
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
      ) : (
        <p className="pane-empty">ຍັງບໍ່ມີ. ໂນດ, ໄຟລ໌ ແລະ ຮູບທີ່ນາງສ້າງ ຈະມາຢູ່ນີ້.</p>
      )}
    </section>
  );
}
