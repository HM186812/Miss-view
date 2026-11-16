import { useEffect, useRef } from "react";
import { tools, type Ask } from "./tools";
import "../chat/chat.css";

/** Allow / Deny for one tool call, or for a whole screen task (plan_task).
 *  Enter = Allow is deliberately not bound. */
export function ApprovalCard({ ask }: { ask: Ask }) {
  const denyRef = useRef<HTMLButtonElement>(null);
  const danger = ask.level === "danger" || !!ask.warning;
  const plan = ask.tool === "plan_task";

  // Focus Deny so a stray Enter/Space never approves.
  useEffect(() => denyRef.current?.focus(), [ask.id]);

  const title = plan ? "Miss Viwe ຂໍເຮັດວຽກນີ້" : danger ? "Miss Viwe ຂໍເຮັດສິ່ງທີ່ມີຄວາມສ່ຽງ" : "Miss Viwe ຂໍອະນຸຍາດ";

  return (
    <div className={`approval ${danger ? "danger" : ""}`} data-hit role="alertdialog" aria-labelledby={`ask-${ask.id}`}>
      <div id={`ask-${ask.id}`} className="approval-title">
        {title}
      </div>
      <div className="approval-what">{plan ? String(ask.args.goal ?? ask.summary) : ask.summary}</div>
      {plan && ask.steps.length > 0 && (
        <ol className="approval-steps">
          {ask.steps.map((s, i) => (
            <li key={i}>{s}</li>
          ))}
        </ol>
      )}
      {plan && <div className="approval-note">ລາວຈະເຮັດຕາມແຜນນີ້ໂດຍບໍ່ຖາມອີກ, ຍົກເວັ້ນປຸ່ມສົ່ງ, ຈ່າຍ, ລຶບ. ກົດ Esc ເພື່ອຢຸດໄດ້ທຸກເວລາ.</div>}
      {ask.warning && <div className="approval-warn">{ask.warning}</div>}
      {ask.level === "danger" && <div className="approval-warn">ກວດໃຫ້ແນ່ໃຈກ່ອນກົດອະນຸຍາດ — ອັນນີ້ອາດຍົກເລີກບໍ່ໄດ້</div>}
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
          {plan ? "ອະນຸຍາດວຽກນີ້" : "ອະນຸຍາດ"}
        </button>
      </div>
    </div>
  );
}
