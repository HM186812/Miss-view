import { useState } from "react";
import { Glyph } from "../chat/glyphs";
import { docs } from "../docs/docs";
import { finished, jobs, stageText, useJobs, visibleJobs } from "./jobs";
import "./jobs.css";

/** Above the input box: what her team is doing in the background. Open jobs
 *  can be cancelled; finished ones open their file or are dismissed. */
export function JobsBar({ onError }: { onError: (message: string) => void }) {
  const all = useJobs();
  const [dismissed, setDismissed] = useState<Set<number>>(() => new Set());
  const shown = visibleJobs(all, dismissed);
  if (!shown.length) return null;

  const dismiss = (id: number) => setDismissed((d) => new Set(d).add(id));
  return (
    <ul className="jobs" aria-label="ວຽກຂອງທີມ">
      {shown.map((j) => {
        const done = finished(j.stage);
        const path = j.stage.kind === "done" ? j.stage.path : null;
        const bad = j.stage.kind === "failed";
        return (
          <li key={j.id} className={`job ${done ? "finished" : "open"} ${bad ? "bad" : ""}`}>
            <span className="job-mark" aria-hidden>
              {done ? <Glyph name={bad ? "warn" : "check"} size={12} /> : <span className="job-spin" />}
            </span>
            <span className="job-text" title={`${j.label} · ${j.title}\n${stageText(j.stage)}`}>
              <span className="job-title">
                {j.label} · {j.title}
              </span>
              <span className="job-stage">{stageText(j.stage)}</span>
            </span>
            {path && (
              <button type="button" className="job-btn" onClick={() => docs.focus(path).catch((e) => onError(String(e)))} title={path}>
                ເປີດ
              </button>
            )}
            {done ? (
              <button type="button" className="job-x" onClick={() => dismiss(j.id)} aria-label="ເຊື່ອງ" title="ເຊື່ອງ">
                <Glyph name="close" size={11} />
              </button>
            ) : (
              <button
                type="button"
                className="job-x"
                onClick={() => jobs.cancel(j.id).catch((e) => onError(String(e)))}
                aria-label={`ຍົກເລີກ ${j.title}`}
                title="ຍົກເລີກວຽກນີ້"
              >
                <Glyph name="stop" size={11} />
              </button>
            )}
          </li>
        );
      })}
    </ul>
  );
}
