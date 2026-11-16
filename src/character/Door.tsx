import "./door.css";

/**
 * Her door, drawn in the colours of the original door art. Shown while she
 * steps out (enter) or walks back in (exit): the panel swings open, she
 * passes through, it swings shut and the door fades away. Purely visual: it
 * never catches the mouse.
 */
export function Door({ kind }: { kind: "enter" | "exit" }) {
  return (
    <div className={`door door-${kind}`} aria-hidden>
      <div className="door-hole" />
      <div className="door-panel">
        <span className="door-knob" />
      </div>
    </div>
  );
}
