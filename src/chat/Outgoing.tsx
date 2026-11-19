import { docBadge, type AttachedDoc } from "./attach";
import { Glyph } from "./glyphs";
import type { Attached } from "./images";
import { quoteLine } from "./turns";

interface Props {
  /** The earlier message the next one replies to. */
  replyTo: { user: string } | null;
  onUnreply: () => void;
  pics: Attached[];
  onRemovePic: (id: number) => void;
  docs: AttachedDoc[];
  onRemoveDoc: (path: string) => void;
  /** Files are being dragged over the window. */
  dragging: boolean;
}

/** What goes with the next message, above the input box: the message it
 *  replies to, pictures, files, and where to drop more. */
export function Outgoing({ replyTo, onUnreply, pics, onRemovePic, docs, onRemoveDoc, dragging }: Props) {
  return (
    <>
      {replyTo && (
        <div className="chat-replying" title={replyTo.user}>
          <Glyph name="reply" size={13} />
          <span className="chat-replying-text">
            ຕອບກັບ: <span>{quoteLine(replyTo.user)}</span>
          </span>
          <button type="button" onClick={onUnreply} aria-label="ບໍ່ຕອບກັບ" title="ບໍ່ຕອບກັບ">
            <Glyph name="close" size={12} />
          </button>
        </div>
      )}
      {pics.length > 0 && (
        <ul className="chat-pics" aria-label="ຮູບທີ່ຈະສົ່ງ">
          {pics.map((p) => (
            <li key={p.id}>
              <img src={p.url} alt="" />
              <button type="button" onClick={() => onRemovePic(p.id)} aria-label="ເອົາຮູບອອກ">
                <Glyph name="close" size={12} />
              </button>
            </li>
          ))}
        </ul>
      )}
      {docs.length > 0 && (
        <ul className="chat-docs" aria-label="ໄຟລ໌ທີ່ຈະສົ່ງ">
          {docs.map((d) => (
            <li key={d.path} title={d.path}>
              <span className="chat-doc-badge">{docBadge(d.name)}</span>
              <span className="chat-doc-name">{d.name}</span>
              <button type="button" onClick={() => onRemoveDoc(d.path)} aria-label={`ເອົາ ${d.name} ອອກ`}>
                <Glyph name="close" size={12} />
              </button>
            </li>
          ))}
        </ul>
      )}
      {dragging && <div className="chat-drop">ປ່ອຍໄຟລ໌ ຫຼື ຮູບໃສ່ນີ້ ເພື່ອສົ່ງໃຫ້ Viwe</div>}
    </>
  );
}
