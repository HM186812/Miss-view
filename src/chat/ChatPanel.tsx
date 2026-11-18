import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { brain, errorText, formatCost, isOverBudget, isPose, localTimeString, needsSettings, type Pose } from "../ai/brain";
import { voice, type ListenPhase } from "../voice/voice";
import { tools, type Step } from "../tools/tools";
import "@fontsource/noto-sans-lao/400.css";
import "@fontsource/noto-sans-lao/600.css";
import "./chat.css";
import { loadImage, type Attached } from "./images";
import { ModeButton, OverBudget } from "./ModeButton";
import { stepsSummary, thinkingText } from "./progress";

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
  stop: <rect x="7" y="7" width="10" height="10" rx="1.5" fill="currentColor" stroke="none" />,
};

function Glyph({ name, size = 16 }: { name: keyof typeof GLYPHS; size?: number }) {
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" strokeWidth={1.9} strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      {GLYPHS[name]}
    </svg>
  );
}

function StepMark({ status }: { status: Step["status"] }) {
  if (status === "running") return <span className="step-mark spin" aria-label="ກຳລັງເຮັດ" />;
  const name = status === "done" ? "check" : status === "asking" ? "ask" : "close";
  return (
    <span className="step-mark">
      <Glyph name={name} size={14} />
    </span>
  );
}

/** Text from the voice side (a transcript or a notice). `n` makes repeats distinct. */
export interface VoiceInput {
  text: string;
  n: number;
}

interface Props {
  /** Reply text started streaming in. */
  onTalk: () => void;
  /** Reply finished. `spoken`: it is still being read aloud. */
  onReplyDone: (pose: Pose | null, spoken: boolean) => void;
  onOpenSettings: () => void;
  onClose: () => void;
  voiceInput: VoiceInput | null;
  /** A voice message to show in the bubble (errors, hints). */
  voiceNotice: VoiceInput | null;
  phase: ListenPhase;
  /** Tool steps of the message being answered. */
  steps: Step[];
  /** A new message is about to be sent (clear old steps). */
  onSendStart: () => void;
}

export function ChatPanel(props: Props) {
  const { onTalk, onReplyDone, onOpenSettings, onClose, voiceInput, voiceNotice, phase, steps, onSendStart } = props;
  const [lastReply, setLastReply] = useState<string | null>(null);
  const [streaming, setStreaming] = useState("");
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [heard, setHeard] = useState<string | null>(null);
  const [input, setInput] = useState("");
  /** Pictures waiting to be sent with the next message. */
  const [pics, setPics] = useState<Attached[]>([]);
  /** She said High mode is needed for this message (the text to send again). */
  const [suggest, setSuggest] = useState<string | null>(null);
  /** Bumped after each reply so the mode button's spending is current. */
  const [replies, setReplies] = useState(0);
  /** Switching to High mode for `text` hit the monthly limit: ask first. */
  const [overBudget, setOverBudget] = useState<{ text: string; spent: string; limit: number } | null>(null);
  const fileRef = useRef<HTMLInputElement>(null);

  async function addPictures(files: Iterable<Blob>) {
    const list = Array.from(files).filter((f) => f.type.startsWith("image/"));
    if (!list.length) return;
    try {
      const loaded = await Promise.all(list.map(loadImage));
      setPics((p) => [...p, ...loaded].slice(0, 4));
      // Say up front if this model can't look at pictures.
      if ((await brain.canSee()) === false) setNotice("model ນີ້ເບິ່ງຮູບບໍ່ໄດ້ 🖼️ ປ່ຽນເປັນ model ທີ່ເຫັນຮູບ (ເຊັ່ນ gemma3, Claude) ໃນການຕັ້ງຄ່າ");
    } catch {
      setNotice("ເປີດຮູບນີ້ບໍ່ໄດ້");
    }
  }
  const inputRef = useRef<HTMLInputElement>(null);
  const bubbleRef = useRef<HTMLDivElement>(null);
  const busyRef = useRef(false);
  /** Seconds since the message was sent, while waiting for her. */
  const [elapsed, setElapsed] = useState(0);

  useEffect(() => {
    if (!busy) return;
    const start = Date.now();
    setElapsed(0);
    const t = window.setInterval(() => setElapsed(Math.floor((Date.now() - start) / 1000)), 1000);
    return () => window.clearInterval(t);
  }, [busy]);

  useEffect(() => {
    brain.lastReply().then(setLastReply).catch(() => {});
  }, []);

  useEffect(() => {
    if (!busy) inputRef.current?.focus();
  }, [busy]);

  useEffect(() => {
    if (voiceNotice) setNotice(voiceNotice.text);
  }, [voiceNotice]);

  // Keep the newest streamed text in view.
  useEffect(() => {
    const el = bubbleRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [streaming]);

  useEffect(() => {
    if (voiceInput) {
      setHeard(voiceInput.text);
      send(voiceInput.text);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [voiceInput]);

  async function send(text: string, images: Attached[] = []) {
    if (busyRef.current) return;
    busyRef.current = true;
    onSendStart();
    setNotice(null);
    setSuggest(null);
    setStreaming("");
    setBusy(true);
    let talking = false;
    const unlisten = await listen<string>("reply-chunk", ({ payload }) => {
      if (!talking) {
        talking = true;
        onTalk();
      }
      setStreaming((s) => s + payload);
    });
    try {
      const reply = await brain.send(text, localTimeString(), images.map(({ media_type, base64 }) => ({ media_type, base64 })));
      setLastReply([reply.text, reply.notice, reply.error ? errorText(reply.error) : null].filter(Boolean).join("\n") || "…");
      if (reply.suggest_high !== null) setSuggest(text);
      onReplyDone(isPose(reply.pose) ? reply.pose : null, reply.spoken);
    } catch (err) {
      onReplyDone(null, false);
      setInput(text);
      if (images.length) setPics(images);
      setNotice(errorText(err));
      if (needsSettings(err)) window.setTimeout(onOpenSettings, 1800);
    } finally {
      unlisten();
      setStreaming("");
      setBusy(false);
      setHeard(null);
      busyRef.current = false;
      setReplies((n) => n + 1);
    }
  }

  async function switchAndRetry(text: string, pastBudget = false) {
    try {
      await brain.setMode("high", pastBudget);
      setOverBudget(null);
      send(text);
    } catch (err) {
      if (!isOverBudget(err)) return setNotice(String(err));
      const v = await brain.mode().catch(() => null);
      setOverBudget({ text, spent: v ? formatCost(v.month) : "?", limit: v?.budget.monthly ?? 0 });
    }
  }

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    const typed = input.trim();
    if ((!typed && !pics.length) || busy) return;
    // A picture alone still needs words for the model.
    const text = typed || "ເບິ່ງຮູບນີ້ແດ່";
    const images = pics;
    setInput("");
    setPics([]);

    switch (text) {
      case "/settings":
      case "/key":
        onOpenSettings();
        return;
      case "/memories":
        brain.openMemories().catch((err) => setNotice(String(err)));
        return;
      case "/personality":
        brain.openPersonality().catch((err) => setNotice(String(err)));
        return;
      case "/reset":
        await brain.resetMemory();
        setLastReply(null);
        setNotice("ລືມການລົມໝົດແລ້ວ ເລີ່ມໃໝ່ເດີ້ ✨ (memories.md ຍັງຢູ່)");
        return;
    }
    send(text, images);
  }

  const listening =
    phase === "listening" ? "🎙️ ກຳລັງຟັງ… (ປ່ອຍປຸ່ມເມື່ອເວົ້າແລ້ວ)" : phase === "transcribing" ? "✍️ ກຳລັງແປງສຽງ…" : null;
  const thinking = thinkingText(elapsed, steps);
  const bubble =
    listening ?? (busy ? streaming || (heard ? `🗣️ “${heard}”\n${thinking}` : thinking) : (notice ?? lastReply));
  const stepList = (
    <ol>
      {steps.map((st) => (
        <li key={`${st.step}-${st.call_id}`} className={st.status} title={st.detail}>
          <StepMark status={st.status} />
          <span>{st.summary}</span>
        </li>
      ))}
    </ol>
  );

  return (
    <div className="chat" data-hit>
      {busy && steps.length > 0 && (
        <div className="steps" aria-live="polite">
          {stepList}
          <button type="button" className="stop-btn" onClick={() => tools.stop()}>
            <Glyph name="stop" size={14} /> ຢຸດ <kbd>Esc</kbd>
          </button>
        </div>
      )}
      {!busy && steps.length > 0 && (
        <details className="steps steps-done">
          <summary>
            <StepMark status={steps.some((s) => s.status === "error" || s.status === "denied") ? "error" : "done"} />
            {stepsSummary(steps)}
          </summary>
          {stepList}
        </details>
      )}
      {bubble && (
        <div className={`bubble ${listening ? "listening" : ""} ${busy && !streaming ? "thinking" : ""}`} ref={bubbleRef}>
          {bubble}
        </div>
      )}
      {overBudget && !busy && (
        <OverBudget
          inline
          spent={overBudget.spent}
          limit={overBudget.limit}
          onYes={() => switchAndRetry(overBudget.text, true)}
          onNo={() => setOverBudget(null)}
        />
      )}
      {suggest && !busy && !overBudget && (
        <button type="button" className="mode-suggest" onClick={() => switchAndRetry(suggest)}>
          <span className="mode-dot high" aria-hidden /> ສະຫຼັບເປັນໂມດລະດັບສູງ ແລ້ວເຮັດຕໍ່
        </button>
      )}
      {pics.length > 0 && (
        <ul className="chat-pics" aria-label="ຮູບທີ່ຈະສົ່ງ">
          {pics.map((p) => (
            <li key={p.id}>
              <img src={p.url} alt="" />
              <button type="button" onClick={() => setPics((all) => all.filter((x) => x.id !== p.id))} aria-label="ເອົາຮູບອອກ">
                <Glyph name="close" size={12} />
              </button>
            </li>
          ))}
        </ul>
      )}
      <form className="chat-row" onSubmit={submit}>
        <ModeButton refresh={replies} disabled={busy} />
        <input
          ref={fileRef}
          type="file"
          accept="image/*"
          multiple
          hidden
          onChange={(e) => {
            if (e.target.files) addPictures(e.target.files);
            e.target.value = "";
          }}
        />
        <button
          type="button"
          className="chat-btn"
          disabled={busy || pics.length >= 4}
          onClick={() => fileRef.current?.click()}
          aria-label="ແນບຮູບ"
          title="ແນບຮູບ (ຫຼື ວາງຮູບດ້ວຍ Ctrl+V)"
        >
          <Glyph name="image" />
        </button>
        <input
          ref={inputRef}
          value={input}
          disabled={busy}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={(e) => e.key === "Escape" && onClose()}
          onPaste={(e) => {
            const files = Array.from(e.clipboardData.items)
              .filter((i) => i.type.startsWith("image/"))
              .map((i) => i.getAsFile())
              .filter((f): f is File => !!f);
            if (files.length) {
              e.preventDefault();
              addPictures(files);
            }
          }}
          placeholder={pics.length ? "ຖາມກ່ຽວກັບຮູບ…" : "ລົມກັບ Miss Viwe…"}
        />
        <button
          type="button"
          className={`chat-btn ${phase === "listening" ? "on" : ""}`}
          disabled={busy}
          onPointerDown={(e) => {
            e.currentTarget.setPointerCapture(e.pointerId);
            voice.pttStart();
          }}
          onPointerUp={() => voice.pttStop()}
          onPointerCancel={() => voice.pttStop()}
          aria-label="Hold to talk"
          title="ກົດຄ້າງໄວ້ເພື່ອເວົ້າ"
        >
          <Glyph name="mic" />
        </button>
        <button
          type="submit"
          className={(input.trim() || pics.length) && !busy ? "chat-btn send ready" : "chat-btn send"}
          disabled={(!input.trim() && !pics.length) || busy}
          aria-label="ສົ່ງ"
          title="ສົ່ງ (Enter)"
        >
          <Glyph name="send" />
        </button>
        <button type="button" className="chat-btn" onClick={onClose} aria-label="ປິດກ່ອງລົມ" title="ປິດ">
          <Glyph name="close" />
        </button>
      </form>
    </div>
  );
}

