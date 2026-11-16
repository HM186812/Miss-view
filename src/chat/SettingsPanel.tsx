import { useEffect, useState } from "react";
import {
  PRESETS,
  brain,
  defaultSettings,
  errorText,
  presetOf,
  type Caps,
  type Settings,
} from "../ai/brain";

interface Props {
  /** After saving, with what the saved model can do. */
  onSaved: (caps: Caps) => void;
  /** Omitted when embedded in the settings window. */
  onClose?: () => void;
  /** Hide the memories link (onboarding). */
  compact?: boolean;
  /** Provider to start from when nothing is saved yet. */
  initialProvider?: string;
}

/** Shown when the saved model can chat but not use tools. */
export const NO_TOOLS_WARNING =
  "⚠ model ນີ້ລົມໄດ້ ແຕ່ສັ່ງງານບໍ່ໄດ້ (ເປີດແອັບ, ອ່ານຂ່າວ, ບັນທຶກ). ແນະນຳ Google Gemini (ຟຣີ) ຫຼື qwen3 ໃນ Ollama.";

export function SettingsPanel({ onSaved, onClose, compact, initialProvider }: Props) {
  const [s, setS] = useState<Settings>(defaultSettings());
  const [key, setKey] = useState("");
  const [hasKey, setHasKey] = useState(false);
  const [models, setModels] = useState<string[]>([]);
  const [status, setStatus] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [testing, setTesting] = useState(false);
  const preset = presetOf(s.provider);

  useEffect(() => {
    brain.getSettings().then((v) => {
      if (v.settings) {
        setS(v.settings);
        setHasKey(v.has_key);
      } else if (initialProvider) {
        setS(defaultSettings(initialProvider));
        brain.hasKey(initialProvider).then(setHasKey);
      } else {
        setHasKey(v.has_key);
      }
    });
  }, []);

  function pickProvider(id: string) {
    setS({ ...defaultSettings(id), share_apps: s.share_apps });
    setKey("");
    setModels([]);
    setStatus(null);
    brain.hasKey(id).then(setHasKey);
  }

  async function loadModels() {
    setLoading(true);
    setStatus(null);
    try {
      const list = await brain.listModels(s, key);
      setModels(list);
      setStatus(list.length ? `ພົບ ${list.length} model` : "ບໍ່ພົບ model ເລີຍ");
    } catch (err) {
      setStatus(errorText(err));
    } finally {
      setLoading(false);
    }
  }

  async function test() {
    setTesting(true);
    setStatus("ກຳລັງທົດສອບ…");
    try {
      const hi = await brain.test({ ...s, base_url: s.base_url.trim(), model: s.model.trim() }, key);
      setStatus(`✓ ໃຊ້ໄດ້! ລາວຕອບວ່າ: “${hi}”`);
    } catch (err) {
      setStatus(`✕ ${errorText(err)}`);
    } finally {
      setTesting(false);
    }
  }

  async function save(e: React.FormEvent) {
    e.preventDefault();
    if (!s.base_url.trim() || !s.model.trim()) {
      setStatus("ໃສ່ URL ແລະ model ກ່ອນເດີ້");
      return;
    }
    if (preset.needsKey && !hasKey && !key.trim()) {
      setStatus("provider ນີ້ຕ້ອງມີ API key 🔑");
      return;
    }
    try {
      await brain.saveSettings({ ...s, base_url: s.base_url.trim(), model: s.model.trim() }, key);
      const caps = await brain.caps();
      setStatus(caps.tools === false ? NO_TOOLS_WARNING : "ບັນທຶກແລ້ວ ✓");
      onSaved(caps);
    } catch (err) {
      setStatus(`ບັນທຶກບໍ່ໄດ້: ${String(err)}`);
    }
  }

  async function forget() {
    await brain.forgetKey(s.provider);
    setHasKey(false);
    setStatus("ລຶບ key ອອກຈາກ keychain ແລ້ວ");
  }

  return (
    <form className="settings" data-hit onSubmit={save} onKeyDown={(e) => e.key === "Escape" && onClose?.()}>
      <div className="settings-head">
        <strong>ສະໝອງ (AI)</strong>
        {onClose && (
          <button type="button" className="icon-btn" onClick={onClose} aria-label="Close settings">
            ×
          </button>
        )}
      </div>

      <label>
        ຜູ້ໃຫ້ບໍລິການ
        <select value={s.provider} onChange={(e) => pickProvider(e.target.value)}>
          {PRESETS.map((p) => (
            <option key={p.id} value={p.id}>
              {p.label}
            </option>
          ))}
        </select>
      </label>

      <label>
        Base URL
        <input
          value={s.base_url}
          onChange={(e) => setS({ ...s, base_url: e.target.value })}
          placeholder="https://…/v1"
          spellCheck={false}
        />
      </label>

      <label>
        API key {!preset.needsKey && <span className="muted">(ບໍ່ຈຳເປັນ)</span>}
        <div className="row">
          <input
            type="password"
            value={key}
            onChange={(e) => setKey(e.target.value)}
            placeholder={hasKey ? "•••• ເກັບໃນ keychain ແລ້ວ" : preset.needsKey ? "ວາງ key ໃສ່ນີ້" : ""}
            spellCheck={false}
          />
          {hasKey && (
            <button type="button" className="text-btn" onClick={forget}>
              ລຶບ
            </button>
          )}
        </div>
      </label>

      <label>
        Model
        <div className="row">
          <input
            list="model-list"
            value={s.model}
            onChange={(e) => setS({ ...s, model: e.target.value })}
            placeholder={preset.modelHint}
            spellCheck={false}
          />
          <button type="button" className="icon-btn" onClick={loadModels} disabled={loading} aria-label="Load models">
            {loading ? "…" : "↻"}
          </button>
        </div>
        <datalist id="model-list">
          {models.map((m) => (
            <option key={m} value={m} />
          ))}
        </datalist>
      </label>

      <label className="check">
        <input
          type="checkbox"
          checked={s.share_apps}
          onChange={(e) => setS({ ...s, share_apps: e.target.checked })}
        />
        ບອກ AI ວ່າເປີດແອັບຫຍັງຢູ່ (ສະເພາະຊື່ແອັບ)
      </label>

      {status && <div className="status">{status}</div>}

      <div className="row">
        {compact ? (
          <span />
        ) : (
          <span className="row">
            <button type="button" className="text-btn" onClick={() => brain.openMemories()}>
              ແກ້ memories.md
            </button>
            <button type="button" className="text-btn" onClick={() => brain.openPersonality()}>
              ແກ້ບຸກຄະລິກ
            </button>
          </span>
        )}
        <span className="row">
          <button type="button" className="secondary" onClick={test} disabled={testing || !s.model.trim()}>
            {testing ? "…" : "Test"}
          </button>
          <button type="submit" className="primary">
            ບັນທຶກ
          </button>
        </span>
      </div>
    </form>
  );
}
