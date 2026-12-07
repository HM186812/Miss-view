import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { appSettings, type CustomAgent } from "./api";
import { Group, Row } from "./Group";

const BUILTINS = [
  { id: "dev", label: "ທີມ dev", role: "ຂຽນໂຄ້ດ, ເວັບໄຊ, ສະຖາປັດຕະຍະກຳລະບົບ" },
  { id: "design", label: "ທີມອອກແບບ", role: "UI/UX, ແຜນວາດ SVG (ວາງໃນ Figma ໄດ້)" },
  { id: "creative", label: "ທີມສ້າງສັນ", role: "ບົດລະຄອນ, ນິຍາຍ, ເພງ, ເນື້ອຫາສ້າງສັນ" },
  { id: "research", label: "ທີມຄົ້ນຄວ້າ", role: "ຄົ້ນຂໍ້ມູນຂ່າວ, ເວັບໄຊ, ບັນທຶກຄວາມຮູ້" },
  { id: "test", label: "ທີມທົດສອບ", role: "QA ກວດໂຄ້ດ, ລັນ test, ກວດ API" },
];

const EMPTY: CustomAgent = {
  id: "",
  label: "",
  role: "",
  craft: "",
  default_section: "documents",
};

/** Manage Miss Viwe's built-in and custom specialist sub-agents. */
export function TeamPanel() {
  const [agents, setAgents] = useState<CustomAgent[]>([]);
  const [form, setForm] = useState<CustomAgent>(EMPTY);
  const [editing, setEditing] = useState(false);
  const [status, setStatus] = useState<string | null>(null);

  useEffect(() => {
    appSettings.customAgentsList().then(setAgents).catch(() => {});
    const off = listen<CustomAgent[]>("custom-agents-changed", (e) => setAgents(e.payload));
    return () => {
      off.then((f) => f());
    };
  }, []);

  async function save(e: React.FormEvent) {
    e.preventDefault();
    setStatus(null);
    try {
      const next = await appSettings.customAgentSave(form);
      setAgents(next);
      setForm(EMPTY);
      setEditing(false);
      setStatus("ບັນທຶກທີມເອເຈັ້ນແລ້ວ ✓");
    } catch (err) {
      setStatus(String(err));
    }
  }

  async function remove(id: string) {
    setStatus(null);
    try {
      setAgents(await appSettings.customAgentDelete(id));
      if (form.id === id) {
        setForm(EMPTY);
        setEditing(false);
      }
      setStatus(`ລຶບທີມ ${id} ແລ້ວ`);
    } catch (err) {
      setStatus(String(err));
    }
  }

  return (
    <div className="settings">
      <div className="settings-head">
        <strong>ທີມ AI ສະເພາະທາງ</strong>
      </div>

      <Group title="ທີມຫຼັກຂອງລະບົບ (5 ບົດບາດ)">
        {BUILTINS.map((b, i) => (
          <Row key={b.id} div={i > 0} label={`${b.label} (${b.id})`} hint={b.role} />
        ))}
      </Group>

      <Group title={`ທີມທີ່ສ້າງເອງ (${agents.length})`}>
        {agents.length === 0 && (
          <Row label="ຍັງບໍ່ມີທີມທີ່ສ້າງເອງ" hint="ສ້າງໄດ້ດ້ານລຸ່ມ ຫຼື ບອກ Viwe ໃນແຊັດໃຫ້ສ້າງທີມໃໝ່ໃຫ້ໄດ້ເລີຍ." />
        )}
        {agents.map((a, i) => (
          <Row key={a.id} div={i > 0} label={`${a.label} (${a.id})`} hint={`${a.role} · ໝວດ: ${a.default_section}`}>
            <span className="row">
              <button
                type="button"
                className="text-btn"
                onClick={() => {
                  setForm(a);
                  setEditing(true);
                  setStatus(null);
                }}
              >
                ແກ້ໄຂ
              </button>
              <button type="button" className="text-btn" onClick={() => remove(a.id)}>
                ລຶບ
              </button>
            </span>
          </Row>
        ))}
      </Group>

      <form onSubmit={save}>
        <Group title={editing ? `ແກ້ໄຂທີມ: ${form.id}` : "ເພີ່ມທີມເອເຈັ້ນໃໝ່"}>
          <Row stack label="ລະຫັດທີມ (ID)" hint="ພາສາອັງກິດສັ້ນໆ ເຊັ່ນ marketing, translator, finance">
            <input
              value={form.id}
              disabled={editing}
              onChange={(e) => setForm({ ...form, id: e.target.value })}
              placeholder="marketing"
              spellCheck={false}
            />
          </Row>
          <Row div stack label="ຊື່ສະແດງ (Label)">
            <input
              value={form.label}
              onChange={(e) => setForm({ ...form, label: e.target.value })}
              placeholder="ທີມການຕະຫຼາດ"
            />
          </Row>
          <Row div stack label="ບົດບາດ (Role)">
            <input
              value={form.role}
              onChange={(e) => setForm({ ...form, role: e.target.value })}
              placeholder="ຜູ້ຊ່ຽວຊານການຕະຫຼາດ ແລະ ຂຽນຄອນເທັນ"
            />
          </Row>
          <Row div stack label="ຄຳສັ່ງ ແລະ ມາດຕະຖານການເຮັດວຽກ (Craft)">
            <textarea
              rows={3}
              value={form.craft}
              onChange={(e) => setForm({ ...form, craft: e.target.value })}
              placeholder="ຂຽນແຜນການຕະຫຼາດເປັນພາສາລາວ ຊັດເຈນ, ມີຕົວເລກ KPI ແລະ ຂັ້ນຕອນລົງມື…"
            />
          </Row>
          <Row div label="ໝວດບັນທຶກເລີ່ມຕົ້ນ">
            <select
              value={form.default_section}
              onChange={(e) => setForm({ ...form, default_section: e.target.value as CustomAgent["default_section"] })}
            >
              <option value="documents">ເອກະສານ (documents)</option>
              <option value="notes">ບັນທຶກ (notes)</option>
              <option value="creative">ງານສ້າງສັນ (creative)</option>
              <option value="cars">ລົດຍົນ (cars)</option>
            </select>
          </Row>
        </Group>

        {status && <div className="status">{status}</div>}

        <div className="row">
          {editing ? (
            <button
              type="button"
              className="text-btn"
              onClick={() => {
                setForm(EMPTY);
                setEditing(false);
                setStatus(null);
              }}
            >
              ຍົກເລີກການແກ້ໄຂ
            </button>
          ) : (
            <span />
          )}
          <button type="submit" className="primary">
            {editing ? "ບັນທຶກການແກ້ໄຂ" : "ສ້າງທີມໃໝ່"}
          </button>
        </div>
      </form>
    </div>
  );
}
