import { useEffect, useState } from "react";
import { brain, formatCost, type ModeView } from "../ai/brain";

/** Settings → Brain (High tab): monthly High-mode limit, saved when it changes. */
export function BudgetField() {
  const [view, setView] = useState<ModeView | null>(null);
  const [value, setValue] = useState("");
  const [saved, setSaved] = useState(false);

  useEffect(() => {
    brain
      .mode()
      .then((v) => {
        setView(v);
        setValue(String(v.budget.monthly));
      })
      .catch(() => {});
  }, []);

  if (!view) return null;

  async function save() {
    const n = Number(value.replace(",", "."));
    if (!Number.isFinite(n) || n < 0 || n === view!.budget.monthly) return;
    await brain.setBudget(n);
    setView({ ...view!, budget: { monthly: n } });
    setSaved(true);
    window.setTimeout(() => setSaved(false), 1500);
  }

  return (
    <label>
      ງົບໂມດລະດັບສູງຕໍ່ເດືອນ (USD) {saved && <span className="muted">✓</span>}
      <input
        type="number"
        min={0}
        step={0.5}
        inputMode="decimal"
        value={value}
        onChange={(e) => setValue(e.target.value)}
        onBlur={save}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            save();
          }
        }}
      />
      <span className="muted url-hint">
        ເດືອນນີ້ໃຊ້ໄປປະມານ {formatCost(view.month)}. ຮອດ 80% ນາງເຕືອນ; ຮອດງົບ ນາງກັບໄປໂມດປົກກະຕິເອງ (ຢືນຢັນເພື່ອໃຊ້ຕໍ່ໄດ້).
        0 = ບໍ່ຈຳກັດ. ລາຄາເປັນການປະມານຈາກ token, ບໍ່ແມ່ນບິນແທ້.
      </span>
    </label>
  );
}
