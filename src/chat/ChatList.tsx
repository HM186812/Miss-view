import { useEffect, useState } from "react";
import { brain, type ChatInfo } from "../ai/brain";
import { Glyph } from "./glyphs";
import { chatWhen } from "./turns";

interface Props {
  /** The open chat (0 = a new one). */
  current: number;
  /** She is answering: switching waits until she's done. */
  busy: boolean;
  /** Changes after each reply, so the list picks up new and renamed chats. */
  refresh: number;
  onOpen: (id: number) => void;
  onDelete: (id: number) => void;
  onClose: () => void;
}

/** Side menu left of the chat: saved chats, open one, start a new one, delete (asks first). */
export function ChatList({ current, busy, refresh, onOpen, onDelete, onClose }: Props) {
  const [chats, setChats] = useState<ChatInfo[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  /** The chat whose delete button was pressed (waiting for "yes"). */
  const [confirm, setConfirm] = useState<number | null>(null);

  useEffect(() => {
    brain
      .chatList()
      .then((list) => {
        setChats(list);
        setError(null);
      })
      .catch((e) => setError(String(e)));
  }, [refresh, current]);

  function remove(id: number) {
    setConfirm(null);
    setChats((all) => all?.filter((c) => c.id !== id) ?? null);
    onDelete(id);
  }

  const wait = busy ? "ລໍໃຫ້ນາງຕອບແລ້ວກ່ອນ" : undefined;
  return (
    <section className="chat-list chat-side" data-hit aria-label="ບົດສົນທະນາ">
      <header>
        <h2>ບົດສົນທະນາ</h2>
        <button type="button" className="chat-side-x" onClick={onClose} aria-label="ປິດລາຍການບົດສົນທະນາ" title="ປິດ">
          <Glyph name="close" size={12} />
        </button>
      </header>
      <button type="button" className="chat-new" onClick={() => onOpen(0)} disabled={busy || current === 0} title={wait}>
        <Glyph name="plus" size={14} /> ແຊັດໃໝ່
      </button>
      {error && <p className="chat-list-empty">ເປີດລາຍການບໍ່ໄດ້: {error}</p>}
      {chats && !chats.length && <p className="chat-list-empty">ຍັງບໍ່ມີບົດສົນທະນາທີ່ບັນທຶກໄວ້</p>}
      {chats && chats.length > 0 && (
        <ul>
          {chats.map((c) =>
            confirm === c.id ? (
              <li key={c.id} className="chat-item confirm">
                <span className="chat-item-ask">ລົບ “{c.title}”?</span>
                <span className="chat-item-btns">
                  <button type="button" className="chat-item-no" onClick={() => setConfirm(null)} autoFocus>
                    ບໍ່
                  </button>
                  <button type="button" className="chat-item-yes" onClick={() => remove(c.id)}>
                    ລົບ
                  </button>
                </span>
              </li>
            ) : (
              <li key={c.id} className={`chat-item ${c.id === current ? "current" : ""}`}>
                <button
                  type="button"
                  className="chat-item-open"
                  onClick={() => c.id !== current && onOpen(c.id)}
                  disabled={busy && c.id !== current}
                  aria-current={c.id === current}
                  title={wait ?? c.title}
                >
                  <span className="chat-item-title">{c.title}</span>
                  <span className="chat-item-when">{chatWhen(c.updated_at)}</span>
                </button>
                <button
                  type="button"
                  className="chat-item-del"
                  onClick={() => setConfirm(c.id)}
                  disabled={busy && c.id === current}
                  aria-label={`ລົບ ${c.title}`}
                  title="ລົບ"
                >
                  <Glyph name="trash" size={14} />
                </button>
              </li>
            ),
          )}
        </ul>
      )}
    </section>
  );
}
