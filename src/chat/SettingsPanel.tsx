import { useEffect, useState } from "react";
import {
  PRESETS,
  SUBSCRIPTION_PRESETS,
  brain,
  defaultSettings,
  errorKind,
  errorText,
  presetOf,
  type Caps,
  type Settings,
  type Tier,
} from "../ai/brain";
import { baseUrlProblem } from "./baseUrl";
import "./base-url.css";
import "./mode.css";
import { BudgetField } from "./BudgetField";
import { PlanAccount } from "./PlanAccount";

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

/** The provider list, in three groups. */
const PROVIDER_GROUPS = [
  { label: "ແພັກເກັດລາຍເດືອນ (CLI)", presets: SUBSCRIPTION_PRESETS },
  { label: "Cloud API", presets: PRESETS.filter((p) => (p.group ?? "api") === "api") },
  { label: "AI ໃນເຄື່ອງ", presets: PRESETS.filter((p) => p.group === "local") },
];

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
  const [filter, setFilter] = useState("");
  /** Which mode's brain is being edited (onboarding sets up High only). */
  const [tier, setTier] = useState<Tier>("high");
  const preset = presetOf(s.provider);
  /** A monthly plan through its CLI: no URL, no key. */
  const plan = preset.group === "subscription";
  const urlProblem = plan ? null : baseUrlProblem(s.base_url, preset.baseUrl, preset.label);

  /** Fill the model list by itself when it can: local servers, or a stored key. */
  function autoLoad(next: Settings, keyStored: boolean) {
    if (next.base_url && (!presetOf(next.provider).needsKey || keyStored)) loadModels(next, true);
  }

  useEffect(() => {
    setKey("");
    setModels([]);
    setFilter("");
    setStatus(null);
    brain.getSettings(tier).then((v) => {
      if (v.settings) {
        setS(v.settings);
        setHasKey(v.has_key);
        autoLoad(v.settings, v.has_key);
      } else if (initialProvider) {
        const d = defaultSettings(initialProvider);
        setS(d);
        brain.hasKey(initialProvider).then((k) => {
          setHasKey(k);
          autoLoad(d, k);
        });
      } else {
        setHasKey(v.has_key);
      }
    });
  }, [tier]);

  function pickProvider(id: string) {
    const next = { ...defaultSettings(id), share_apps: s.share_apps };
    setS(next);
    setKey("");
    setModels([]);
    setFilter("");
    setStatus(null);
    brain.hasKey(id).then((k) => {
      setHasKey(k);
      autoLoad(next, k);
    });
  }

  /** `quiet`: an automatic load that says nothing when it can't list models,
   *  except that a local server (Ollama, LM Studio) isn't running: an empty list
   *  with no word looks like a bug. */
  async function loadModels(from: Settings = s, quiet = false) {
    setLoading(true);
    if (!quiet) setStatus(null);
    try {
      const list = await brain.listModels(from, key);
      setModels(list);
      setFilter("");
      if (!quiet) setStatus(list.length ? `ພົບ ${list.length} model` : "ບໍ່ພົບ model ເລີຍ");
    } catch (err) {
      setModels([]);
      if (!quiet || errorKind(err) === "local_server_down") setStatus(errorText(err));
    } finally {
      setLoading(false);
    }
  }

  const shown = filter.trim() ? models.filter((m) => m.toLowerCase().includes(filter.trim().toLowerCase())) : models;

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
      await brain.saveSettings({ ...s, base_url: s.base_url.trim(), model: s.model.trim() }, key, tier);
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

      {!compact && plan && (
        <span className="muted url-hint">
          ແພັກເກັດລາຍເດືອນບໍ່ມີໂມດ 🟢/🔴: ໃຊ້ສະໝອງດຽວນີ້ສະເໝີ, tool ທຸກຢ່າງ, ບໍ່ນັບງົບ.
        </span>
      )}
      {!compact && !plan && (
        <>
          <div className="tabs tier-pick" role="tablist" aria-label="ຕັ້ງ model ຂອງໂມດໃດ">
            {(["normal", "high"] as const).map((t) => (
              <button key={t} type="button" role="tab" aria-selected={tier === t} onClick={() => setTier(t)}>
                <span className={`mode-dot ${t}`} aria-hidden /> {t === "normal" ? "ໂມດປົກກະຕິ" : "ໂມດລະດັບສູງ"}
              </button>
            ))}
          </div>
          <span className="muted url-hint">
            {tier === "normal"
              ? "ໃຊ້ປະຈຳ: ເລືອກ model ຖືກ ຫຼື ຟຣີ. ໂມດນີ້ສົ່ງ tool ພື້ນຖານ ແລະ ປະຫວັດ 10 ຂໍ້ຄວາມ, ບໍ່ຄວບຄຸມໜ້າຈໍ."
              : "ສຳລັບງານຍາກ: model ເກັ່ງ, tool ທຸກຢ່າງ (ຄວບຄຸມໜ້າຈໍ, ໄຟລ໌). ຈ່າຍຫຼາຍກວ່າ."}{" "}
            ສະຫຼັບໂມດດ້ວຍປຸ່ມ 🟢/🔴 ໃນກ່ອງລົມ ຫຼື ເມນູ tray.
          </span>
          {tier === "high" && <BudgetField />}
        </>
      )}

      <label>
        ຜູ້ໃຫ້ບໍລິການ
        <select value={s.provider} onChange={(e) => pickProvider(e.target.value)}>
          {PROVIDER_GROUPS.map((g) => (
            <optgroup key={g.label} label={g.label}>
              {g.presets.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.label}
                </option>
              ))}
            </optgroup>
          ))}
        </select>
        {plan && (
          <span className="muted url-hint">
            ໃຊ້ແພັກເກັດລາຍເດືອນທີ່ເຈົ້າມີ, ບໍ່ຕ້ອງໃຊ້ API key ແລະ ບໍ່ເສຍຄ່າ API. ສາມາດລົມ ແລະ ສັ່ງງານເຄື່ອງມືຂອງ Miss Viwe ໄດ້ຄົບ (ຕອບຊ້າກວ່າ API ປະມານ 5–10 ວິ).
          </span>
        )}
      </label>

      {plan && <PlanAccount provider={s.provider} />}

      {!plan && (
      <>
      <label>
        Base URL
        <input
          value={s.base_url}
          onChange={(e) => setS({ ...s, base_url: e.target.value })}
          placeholder="https://…/v1"
          spellCheck={false}
        />
        <span className="muted url-hint">
          ທີ່ຢູ່ຂອງ server AI. ເລືອກຜູ້ໃຫ້ບໍລິການແລ້ວມັນຕື່ມໃຫ້ເອງ: ປົກກະຕິບໍ່ຕ້ອງແກ້.
        </span>
        {urlProblem && (
          <span className="url-problem" role="status">
            ⚠ {urlProblem.text}
            {urlProblem.fix && (
              <>
                {" "}
                <button type="button" className="link" onClick={() => setS({ ...s, base_url: urlProblem.fix! })}>
                  ໃຊ້ {urlProblem.fix}
                </button>
              </>
            )}
          </span>
        )}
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
      </>
      )}

      <label>
        Model
        {models.length > 0 && (
          <div className="row">
            {models.length > 15 && (
              <input
                className="model-filter"
                style={{ flex: "0 0 38%" }}
                value={filter}
                onChange={(e) => setFilter(e.target.value)}
                placeholder={`ຄົ້ນຫາໃນ ${models.length} model`}
                spellCheck={false}
                aria-label="ຄົ້ນຫາ model"
              />
            )}
            {/* Every model, not only those matching the typed name (a datalist hides the rest). */}
            <select value={shown.includes(s.model) ? s.model : ""} onChange={(e) => e.target.value && setS({ ...s, model: e.target.value })} aria-label="ເລືອກ model">
              <option value="">{shown.includes(s.model) ? "" : `— ເລືອກ (${shown.length}) —`}</option>
              {shown.map((m) => (
                <option key={m} value={m}>
                  {m}
                </option>
              ))}
            </select>
          </div>
        )}
        <div className="row">
          <input
            value={s.model}
            onChange={(e) => setS({ ...s, model: e.target.value })}
            placeholder={preset.modelHint}
            spellCheck={false}
            aria-label="ຊື່ model (ພິມເອງໄດ້)"
          />
          <button type="button" className="icon-btn" onClick={() => loadModels()} disabled={loading} aria-label="ໂຫຼດລາຍຊື່ model" title="ໂຫຼດລາຍຊື່ model">
            {loading ? "…" : "↻"}
          </button>
        </div>
      </label>

      <label className="check">
        <input
          type="checkbox"
          checked={s.share_apps}
          onChange={(e) => setS({ ...s, share_apps: e.target.checked })}
        />
        ບອກ AI ວ່າເປີດແອັບຫຍັງຢູ່ (ສະເພາະຊື່ແອັບ)
      </label>

      {/* Above the Save row: that row must stay the last child to stay pinned. */}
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
