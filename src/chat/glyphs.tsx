import type { Step } from "../tools/tools";

const GLYPHS = {
  mic: (
    <>
      <rect x="9" y="3" width="6" height="11" rx="3" />
      <path d="M5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21" />
    </>
  ),
  gear: (
    <>
      <path d="M4 7h10M18 7h2M4 17h4M12 17h8" />
      <circle cx="16" cy="7" r="2" />
      <circle cx="10" cy="17" r="2" />
    </>
  ),
  close: <path d="M7 7l10 10M17 7L7 17" />,
  image: (
    <>
      <rect x="3.5" y="5" width="17" height="14" rx="2" />
      <circle cx="9" cy="10" r="1.6" />
      <path d="M20.5 16l-5-5-8.5 8" />
    </>
  ),
  send: <path d="M12 19V6M6.5 11.5L12 6l5.5 5.5" />,
  check: <path d="M5 12.5l4.5 4.5L19 7.5" />,
  ask: <path d="M9.5 9a2.5 2.5 0 1 1 3.6 2.3c-.7.3-1.1.9-1.1 1.7M12 17h.01" />,
  panes: (
    <>
      <rect x="3.5" y="5" width="17" height="14" rx="2" />
      <path d="M8.5 5v14M15.5 5v14" />
    </>
  ),
  shield:<path d="M12 3.5l7 2.8v5.2c0 4.3-2.9 7.6-7 9-4.1-1.4-7-4.7-7-9V6.3l7-2.8z" />,
  warn: <path d="M12 4l9 15.5H3L12 4zM12 10v4.5M12 17h.01" />,
  stop: <rect x="7" y="7" width="10" height="10" rx="1.5" fill="currentColor" stroke="none" />,
};

export function Glyph({ name, size = 16 }: { name: keyof typeof GLYPHS; size?: number }) {
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" strokeWidth={1.9} strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      {GLYPHS[name]}
    </svg>
  );
}

export function StepMark({ status }: { status: Step["status"] }) {
  if (status === "running") return <span className="step-mark spin" aria-label="ກຳລັງເຮັດ" />;
  const name = status === "done" ? "check" : status === "asking" ? "ask" : "close";
  return (
    <span className="step-mark">
      <Glyph name={name} size={14} />
    </span>
  );
}
