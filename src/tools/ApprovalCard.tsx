import { useEffect, useRef } from "react";
import { tools, type Ask } from "./tools";
import "../chat/chat.css";

/** Allow / Deny for one tool call. Enter = Allow is deliberately not bound. */
export function ApprovalCard({ ask }: { ask: Ask }) {
  const denyRef = useRef<HTMLButtonElement>(null);
  const danger = ask.level === "danger";

  // Focus Deny so a stray Enter/Space never approves.
  useEffect(() => denyRef.current?.focus(), [ask.id]);

  return (
    <div className={`approval ${danger ? "danger" : ""}`} data-hit role="alertdialog" aria-labelledby={`ask-${ask.id}`}>
      <div id={`ask-${ask.id}`} className="approval-title">
        {danger ? "Miss Viwe ຂໍເຮັດສິ່ງທີ່ມີຄວາມສ່ຽງ" : "Miss Viwe ຂໍອະນຸຍາດ"}
      </div>
      <div className="approval-what">{ask.summary}</div>
      {danger && <div className="approval-warn">ກວດໃຫ້ແນ່ໃຈກ່ອນກົດອະນຸຍາດ — ອັນນີ້ອາດຍົກເລີກບໍ່ໄດ້</div>}
      <div className="approval-actions">
        <button ref={denyRef} type="button" className="text-btn" onClick={() => tools.answer(ask.id, false)}>
          ບໍ່ອະນຸຍາດ
        </button>
        {ask.session_ok && (
          <button
            type="button"
            className="text-btn"
            onClick={() => tools.answer(ask.id, true, true)}
            title="ອ່ານໄດ້ໂດຍບໍ່ຖາມອີກ ຈົນກວ່າຈະປິດແອັບ ຫຼື ກົດ Ctrl+Alt+P"
          >
            ອະນຸຍາດຈົນປິດແອັບ
          </button>
        )}
        <button type="button" className="primary" onClick={() => tools.answer(ask.id, true)}>
          ອະນຸຍາດ
        </button>
      </div>
    </div>
  );
}
