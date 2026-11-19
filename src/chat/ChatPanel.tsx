import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  brain,
  errorText,
  formatCost,
  isOverBudget,
  isPose,
  localTimeString,
  needsSettings,
  type OpenChat,
  type Pose,
  type SavedWork,
} from "../ai/brain";
import { voice, type ListenPhase } from "../voice/voice";
import { tools, type Step } from "../tools/tools";
import { Glyph } from "./glyphs";
import "@fontsource/noto-sans-lao/400.css";
import "@fontsource/noto-sans-lao/600.css";
import "./chat.css";
import "./log.css";
import { ChatList } from "./ChatList";
import { ReplyBubble, SentList } from "./ChatLog";
import { loadImage, type Attached } from "./images";
import { ModeButton, OverBudget } from "./ModeButton";
import { baseName, newTurn, nextQueued, patchTurn, takeQueued, turnsFrom, type Turn } from "./turns";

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
  /** Files she wrote while answering the current message (shown under her answer). */
  const [liveWorks, setLiveWorks] = useState<SavedWork[]>([]);
  /** The open chat (0 = a new one, saved with its first message). */
  const [chatId, setChatId] = useState(0);
  /** What the user sent in this chat and her answers, plus messages waiting their turn. */
  const [turns, setTurns] = useState<Turn[]>([]);
  /** The message whose answer is shown. */
  const [openKey, setOpenKey] = useState<number | null>(null);
  /** The saved chats side menu is open (remembered across restarts). */
  const [showChats, setShowChats] = useState(() => {
    try {
      return localStorage.getItem("viwe.chatsOpen") === "1";
    } catch {
      return false;
    }
  });
  const [streaming, setStreaming] = useState("");
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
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
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const busyRef = useRef(false);
  /** Keys for new turns (saved ones are numbered from 1 when a chat loads). */
  const keyRef = useRef(1_000_000);
  /** Pictures of queued messages, by turn key. */
  const queuedPics = useRef(new Map<number, Attached[]>());
  /** Seconds since the message was sent, while waiting for her. */
  const [elapsed, setElapsed] = useState(0);
  /** Latest turns and typed text, for the stop listener. */
  const live = useRef({ turns, input, steps });
  live.current = { turns, input, steps };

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

  function showChat(chat: OpenChat) {
    const loaded = turnsFrom(chat.lines);
    setChatId(chat.id);
    setTurns(loaded);
    setOpenKey(loaded.length ? loaded[loaded.length - 1].key : null);
    setSuggest(null);
    setOverBudget(null);
  }

  // A file she wrote: show it under the answer being written.
  useEffect(() => {
    const off = listen<string>("doc-written", ({ payload }) => {
      if (!busyRef.current) return;
      setLiveWorks((w) => (w.some((x) => x.path === payload) ? w : [...w, { path: payload, name: baseName(payload) }]));
    });
    return () => {
      off.then((f) => f());
    };
  }, []);

  useEffect(() => {
    if (!busy) return;
    const start = Date.now();
    setElapsed(0);
    const t = window.setInterval(() => setElapsed(Math.floor((Date.now() - start) / 1000)), 1000);
    return () => window.clearInterval(t);
  }, [busy]);

  useEffect(() => {
    brain.chatCurrent().then(showChat).catch(() => {});
    inputRef.current?.focus();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  /** The sent-messages side menu is open (on unless the user closed it). */
  const [showSent, setShowSent] = useState(() => {
    try {
      return localStorage.getItem("viwe.sentOpen") !== "0";
    } catch {
      return true;
    }
  });

  useEffect(() => {
    try {
      localStorage.setItem("viwe.chatsOpen", showChats ? "1" : "0");
      localStorage.setItem("viwe.sentOpen", showSent ? "1" : "0");
    } catch {
      // Private storage off: it just won't be remembered.
    }
  }, [showChats, showSent]);

  useEffect(() => {
    if (voiceNotice) setNotice(voiceNotice.text);
  }, [voiceNotice]);

  useEffect(() => {
    if (voiceInput) enqueue(voiceInput.text);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [voiceInput]);

  // Any stop (the stop button, Esc, Ctrl+Alt+P) also holds the waiting
  // messages: they go back to the input box instead of being sent.
  useEffect(() => {
    const off = listen("tool-stopped", () => {
      const r = takeQueued(live.current.turns, live.current.input);
      if (r.turns === live.current.turns) return;
      const waitingPics = live.current.turns.flatMap((t) => (t.status === "queued" ? (queuedPics.current.get(t.key) ?? []) : []));
      queuedPics.current.clear();
      setTurns(r.turns);
      setInput(r.input);
      if (waitingPics.length) setPics((p) => [...p, ...waitingPics].slice(0, 4));
    });
    return () => {
      off.then((f) => f());
    };
  }, []);

  // She is free and a message is waiting: send it.
  useEffect(() => {
    if (busy) return;
    const next = nextQueued(turns);
    if (next) answer(next);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [busy, turns]);

  /** Add a message to the chat; it is sent as soon as she is free. */
  function enqueue(text: string, images: Attached[] = []) {
    const key = ++keyRef.current;
    if (images.length) queuedPics.current.set(key, images);
    setTurns((t) => [...t, newTurn(key, text, images.length)]);
  }

  async function answer(turn: Turn) {
    if (busyRef.current) return;
    busyRef.current = true;
    const images = queuedPics.current.get(turn.key) ?? [];
    queuedPics.current.delete(turn.key);
    onSendStart();
    setNotice(null);
    setSuggest(null);
    setStreaming("");
    setLiveWorks([]);
    setBusy(true);
    setTurns((t) => patchTurn(t, turn.key, { status: "answering" }));
    setOpenKey(turn.key);
    let talking = false;
    const unlisten = await listen<string>("reply-chunk", ({ payload }) => {
      if (!talking) {
        talking = true;
        onTalk();
      }
      setStreaming((s) => s + payload);
    });
    try {
      const reply = await brain.send(turn.user, localTimeString(), images.map(({ media_type, base64 }) => ({ media_type, base64 })));
      const text = [reply.text, reply.notice, reply.error ? errorText(reply.error) : null].filter(Boolean).join("\n") || "…";
      const { steps: done, works, secs } = reply.extra;
      setTurns((t) => patchTurn(t, turn.key, { status: "done", reply: text, steps: done, works, secs }));
      setChatId(reply.chat);
      if (reply.suggest_high !== null) setSuggest(turn.user);
      onReplyDone(isPose(reply.pose) ? reply.pose : null, reply.spoken);
    } catch (err) {
      onReplyDone(null, false);
      // Not saved: show why, and put the message back in the box to try again.
      const tried = live.current.steps.map(({ summary, status }) => ({ summary, status }));
      setTurns((t) => patchTurn(t, turn.key, { status: "failed", reply: errorText(err), steps: tried }));
      setInput((i) => i || turn.user);
      if (images.length) setPics((p) => (p.length ? p : images));
      if (needsSettings(err)) window.setTimeout(onOpenSettings, 1800);
    } finally {
      unlisten();
      setStreaming("");
      setBusy(false);
      busyRef.current = false;
      setReplies((n) => n + 1);
    }
  }

  function unqueue(key: number) {
    queuedPics.current.delete(key);
    setTurns((t) => t.filter((x) => x.key !== key || x.status !== "queued"));
  }

  async function openChat(id: number) {
    if (busy) return;
    try {
      showChat(await brain.chatOpen(id));
      setNotice(null);
      inputRef.current?.focus();
    } catch (err) {
      setNotice(String(err));
    }
  }

  async function deleteChat(id: number) {
    try {
      const now = await brain.chatDelete(id);
      if (now.id !== chatId) showChat(now);
    } catch (err) {
      setNotice(String(err));
    }
  }

  async function switchAndRetry(text: string, pastBudget = false) {
    try {
      await brain.setMode("high", pastBudget);
      setOverBudget(null);
      enqueue(text);
    } catch (err) {
      if (!isOverBudget(err)) return setNotice(String(err));
      const v = await brain.mode().catch(() => null);
      setOverBudget({ text, spent: v ? formatCost(v.month) : "?", limit: v?.budget.monthly ?? 0 });
    }
  }

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    const typed = input.trim();
    if (!typed && !pics.length) return;
    // A picture alone still needs words for the model.
    const text = typed || "ເບິ່ງຮູບນີ້ແດ່";
    const images = pics;

    switch (text) {
      case "/settings":
      case "/key":
        setInput("");
        onOpenSettings();
        return;
      case "/memories":
        setInput("");
        brain.openMemories().catch((err) => setNotice(String(err)));
        return;
      case "/personality":
        setInput("");
        brain.openPersonality().catch((err) => setNotice(String(err)));
        return;
      case "/reset":
        if (busy) return setNotice("ລໍໃຫ້ນາງຕອບແລ້ວກ່ອນ ຈຶ່ງລືມການລົມໄດ້");
        setInput("");
        await brain.resetMemory();
        showChat({ id: 0, lines: [] });
        setNotice("ລືມການລົມໝົດແລ້ວ ເລີ່ມໃໝ່ເດີ້ ✨ (memories.md ຍັງຢູ່)");
        return;
    }
    setInput("");
    setPics([]);
    enqueue(text, images);
  }

  const listening =
    phase === "listening" ? "🎙️ ກຳລັງຟັງ… (ປ່ອຍປຸ່ມເມື່ອເວົ້າແລ້ວ)" : phase === "transcribing" ? "✍️ ກຳລັງແປງສຽງ…" : null;
  const bubble = listening ?? notice;
  const waiting = turns.filter((t) => t.status === "queued").length;
  return (
    <div className="chat" data-hit>
      {showChats && (
        <ChatList
          current={chatId}
          busy={busy}
          refresh={replies}
          onOpen={openChat}
          onDelete={deleteChat}
          onClose={() => setShowChats(false)}
        />
      )}
      {showSent && (
        <SentList turns={turns} openKey={openKey} onPick={setOpenKey} onUnqueue={unqueue} onClose={() => setShowSent(false)} />
      )}
      <ReplyBubble
        turn={turns.find((t) => t.key === openKey)}
        liveSteps={steps.map(({ summary, status, detail }) => ({ summary, status, detail }))}
        liveWorks={liveWorks}
        elapsed={elapsed}
        streaming={streaming}
        onError={setNotice}
      />
      {bubble && <div className={`bubble note ${listening ? "listening" : ""}`}>{bubble}</div>}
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
        <textarea
          ref={inputRef}
          rows={1}
          value={input}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape") return onClose();
            // Enter sends, Shift+Enter starts a new line (not while an IME is composing).
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault();
              e.currentTarget.form?.requestSubmit();
            }
          }}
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
          placeholder={pics.length ? "ຖາມກ່ຽວກັບຮູບ…" : busy ? "ພິມຕໍ່ໄດ້ເລີຍ, ສົ່ງເອງເມື່ອນາງຕອບແລ້ວ…" : "ລົມກັບ Miss Viwe…"}
        />
        <div className="chat-tools">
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
            disabled={pics.length >= 4}
            onClick={() => fileRef.current?.click()}
            aria-label="ແນບຮູບ"
            title="ແນບຮູບ (ຫຼື ວາງຮູບດ້ວຍ Ctrl+V)"
          >
            <Glyph name="image" />
          </button>
          <button
            type="button"
            className={`chat-btn ${showChats ? "pinned" : ""}`}
            onClick={() => setShowChats((s) => !s)}
            aria-pressed={showChats}
            aria-label="ລາຍການບົດສົນທະນາ"
            title={showChats ? "ເຊື່ອງລາຍການບົດສົນທະນາ" : "ເປີດລາຍການບົດສົນທະນາ: ເປີດ, ລົບ, ແຊັດໃໝ່"}
          >
            <Glyph name="chats" />
          </button>
          <button
            type="button"
            className={`chat-btn ${showSent ? "pinned" : ""}`}
            onClick={() => setShowSent((s) => !s)}
            aria-pressed={showSent}
            aria-label="ລາຍການຂໍ້ຄວາມທີ່ສົ່ງ"
            title={showSent ? "ເຊື່ອງລາຍການຂໍ້ຄວາມທີ່ສົ່ງ" : "ເປີດລາຍການຂໍ້ຄວາມທີ່ສົ່ງ: ກົດຂໍ້ຄວາມເພື່ອເບິ່ງຄຳຕອບ"}
          >
            <Glyph name="list" />
          </button>
          <span className="chat-tools-gap">{waiting > 0 && <span className="chat-waiting">ລໍສົ່ງ {waiting}</span>}</span>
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
          {busy && (
            <button type="button" className="chat-btn stop" onClick={() => tools.stop()} aria-label="ຢຸດ" title="ຢຸດການເຮັດວຽກ (Esc)">
              <Glyph name="stop" />
            </button>
          )}
          <button
            type="submit"
            className={input.trim() || pics.length ? "chat-btn send ready" : "chat-btn send"}
            disabled={!input.trim() && !pics.length}
            aria-label="ສົ່ງ"
            title={busy ? "ສົ່ງ (ລໍຄິວ: ສົ່ງເອງເມື່ອນາງຕອບແລ້ວ)" : "ສົ່ງ (Enter) · ແຖວໃໝ່: Shift+Enter"}
          >
            <Glyph name="send" />
          </button>
          <button type="button" className="chat-btn" onClick={onClose} aria-label="ປິດກ່ອງລົມ" title="ປິດ">
            <Glyph name="close" />
          </button>
        </div>
      </form>
    </div>
  );
}
