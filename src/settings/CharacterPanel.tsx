import { useEffect, useState } from "react";
import { appSettings, type CharacterSettings } from "./api";

export function CharacterPanel() {
  const [s, setS] = useState<CharacterSettings | null>(null);
  const [apps, setApps] = useState<string[]>([]);
  const [typed, setTyped] = useState("");
  const [status, setStatus] = useState<string | null>(null);

  useEffect(() => {
    appSettings.appearance().then((a) => setS(a.character));
    appSettings.openApps().then(setApps).catch(() => {});
  }, []);

  if (!s) return null;

  const add = (name: string) => {
    const n = name.trim().replace(/\.exe$/i, "");
    if (n && !s.no_perch.some((x) => x.toLowerCase() === n.toLowerCase())) setS({ ...s, no_perch: [...s.no_perch, n] });
    setTyped("");
  };

  async function save(e: React.FormEvent) {
    e.preventDefault();
    if (!s) return;
    try {
      await appSettings.saveCharacter(s);
      setStatus("ບັນທຶກແລ້ວ ✓");
    } catch (err) {
      setStatus(`ບັນທຶກບໍ່ໄດ້: ${String(err)}`);
    }
  }

  const suggestions = apps.filter((a) => !s.no_perch.some((x) => x.toLowerCase() === a.toLowerCase()));

  return (
    <form className="settings" onSubmit={save}>
      <div className="settings-head">
        <strong>ຕົວລະຄອນ</strong>
      </div>

      <label>
        ຂະໜາດ: {Math.round(s.scale * 100)}%
        <input type="range" min={0.6} max={1.6} step={0.05} value={s.scale} onChange={(e) => setS({ ...s, scale: Number(e.target.value) })} />
      </label>

      <label>
        ຄວາມໄວຍ່າງ: {s.speed.toFixed(1)}×
        <input type="range" min={0.5} max={2} step={0.1} value={s.speed} onChange={(e) => setS({ ...s, speed: Number(e.target.value) })} />
      </label>

      <label className="check">
        <input type="checkbox" checked={s.sunglasses} onChange={(e) => setS({ ...s, sunglasses: e.target.checked })} />
        ໃສ່ແວ່ນຕາດຳ 😎
      </label>

      <fieldset className="tool-group">
        <legend>ຫ້າມນັ່ງເທິງໜ້າຕ່າງຂອງແອັບເຫຼົ່ານີ້</legend>
        {s.no_perch.length === 0 && <div className="muted">ຍັງບໍ່ມີ — ລາວນັ່ງໄດ້ທຸກແອັບ</div>}
        <ul className="chips">
          {s.no_perch.map((a) => (
            <li key={a}>
              {a}
              <button
                type="button"
                aria-label={`ເອົາ ${a} ອອກ`}
                onClick={() => setS({ ...s, no_perch: s.no_perch.filter((x) => x !== a) })}
              >
                ×
              </button>
            </li>
          ))}
        </ul>
        <div className="row">
          <input
            list="open-apps"
            value={typed}
            onChange={(e) => setTyped(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                add(typed);
              }
            }}
            placeholder="ຊື່ແອັບ ເຊັ່ນ chrome, Code"
            spellCheck={false}
          />
          <button type="button" className="secondary" onClick={() => add(typed)}>
            ເພີ່ມ
          </button>
        </div>
        <datalist id="open-apps">
          {suggestions.map((a) => (
            <option key={a} value={a} />
          ))}
        </datalist>
        {suggestions.length > 0 && (
          <div className="muted">
            ເປີດຢູ່ຕອນນີ້:{" "}
            {suggestions.map((a) => (
              <button key={a} type="button" className="text-btn" onClick={() => add(a)}>
                +{a}
              </button>
            ))}
          </div>
        )}
      </fieldset>

      {status && <div className="status">{status}</div>}
      <div className="row">
        <span />
        <button type="submit" className="primary">
          ບັນທຶກ
        </button>
      </div>
    </form>
  );
}
