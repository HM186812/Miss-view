import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { brain, formatCost, type ModeView, type Tier } from "../ai/brain";
import "./mode.css";

/** 🟢 Normal / 🔴 High switch in the chat row, with what today and this month cost. */
export function ModeButton({ refresh, disabled }: { refresh: number; disabled?: boolean }) {
  const [view, setView] = useState<ModeView | null>(null);

  const load = () => brain.mode().then(setView).catch(() => {});

  useEffect(() => {
    load();
    const off = listen<Tier>("brain-mode", load);
    return () => {
      off.then((f) => f());
    };
  }, []);

  useEffect(() => {
    if (refresh) load();
  }, [refresh]);

  if (!view) return null;
  const high = view.mode === "high";
  const model = (high ? view.high : view.normal)?.model ?? "?";
  const title = [
    high ? "🔴 ໂມດລະດັບສູງ: ເກັ່ງ, ໃຊ້ tool ໄດ້ທຸກຢ່າງ (ຄວບຄຸມໜ້າຈໍ, ໄຟລ໌)" : "🟢 ໂມດປົກກະຕິ: ປະຢັດ, ໃຊ້ tool ພື້ນຖານ",
    `model: ${model}`,
    `ມື້ນີ້ ${formatCost(view.today)} · ເດືອນນີ້ ${formatCost(view.month)} (ປະມານ, ລາຄາແບບຈ່າຍເງິນ)`,
    `ກົດເພື່ອສະຫຼັບເປັນ${high ? "ໂມດປົກກະຕິ" : "ໂມດລະດັບສູງ"}`,
  ].join("\n");

  return (
    <button
      type="button"
      className={`chat-btn mode-btn ${view.mode}`}
      disabled={disabled}
      onClick={() => brain.setMode(high ? "normal" : "high").then(load)}
      aria-label={high ? "ໂມດລະດັບສູງ, ກົດເພື່ອສະຫຼັບເປັນໂມດປົກກະຕິ" : "ໂມດປົກກະຕິ, ກົດເພື່ອສະຫຼັບເປັນໂມດລະດັບສູງ"}
      title={title}
    >
      <span className="mode-dot" aria-hidden />
      {high && <span className="mode-cost">{formatCost(view.today)}</span>}
    </button>
  );
}
