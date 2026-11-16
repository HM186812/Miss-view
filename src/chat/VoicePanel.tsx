import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  formatMB,
  voice,
  type DownloadProgress,
  type ModelView,
  type VoiceSettings,
  type VoiceView,
} from "../voice/voice";
import { MicTest } from "../settings/MicTest";

interface Props {
  /** Omitted when embedded in the settings window. */
  onClose?: () => void;
}

const TEST_LINE = "Hi! I'm Miss Viwe. Nice to meet you.";

export function VoicePanel({ onClose }: Props) {
  const [view, setView] = useState<VoiceView | null>(null);
  const [s, setS] = useState<VoiceSettings | null>(null);
  const [elevenKey, setElevenKey] = useState("");
  const [progress, setProgress] = useState<Record<string, DownloadProgress>>({});
  const [status, setStatus] = useState<string | null>(null);

  const refresh = () =>
    voice.get().then((v) => {
      setView(v);
      setS((cur) => cur ?? v.settings);
    });

  useEffect(() => {
    refresh();
    const off = listen<DownloadProgress>("voice-download", ({ payload }) =>
      setProgress((p) => ({ ...p, [payload.id]: payload })),
    );
    return () => {
      off.then((f) => f());
    };
  }, []);

  if (!view || !s) return null;

  async function download(m: ModelView) {
    setStatus(null);
    setProgress((p) => ({ ...p, [m.id]: { id: m.id, done: 0, total: m.size } }));
    try {
      await voice.download(m.id);
      setStatus(`ດາວໂຫຼດ ${m.label} ແລ້ວ ✓`);
    } catch (err) {
      setStatus(`ດາວໂຫຼດບໍ່ສຳເລັດ: ${String(err)}`);
    } finally {
      setProgress((p) => {
        const { [m.id]: _, ...rest } = p;
        return rest;
      });
      refresh();
    }
  }

  async function save(e: React.FormEvent) {
    e.preventDefault();
    if (!s) return;
    try {
      await voice.save({ ...s, shortcut: s.shortcut.trim() }, elevenKey.trim());
      setElevenKey("");
      setStatus("ບັນທຶກແລ້ວ ✓");
      refresh();
    } catch (err) {
      setStatus(`ບັນທຶກບໍ່ໄດ້: ${String(err)}`);
    }
  }

  async function test() {
    try {
      await voice.test(TEST_LINE);
      setStatus(null);
    } catch {
      setStatus("ບັນທຶກ ແລະ ດາວໂຫຼດສຽງກ່ອນ ຈຶ່ງລອງໄດ້");
    }
  }

  const asr = view.asr.find((m) => m.id === s.asr_model);
  const tts = view.tts.find((m) => m.id === s.tts_voice);

  return (
    <form className="settings" data-hit onSubmit={save} onKeyDown={(e) => e.key === "Escape" && onClose?.()}>
      <div className="settings-head">
        <strong>ສຽງ</strong>
        {onClose && (
          <button type="button" className="icon-btn" onClick={onClose} aria-label="Close voice settings">
            ×
          </button>
        )}
      </div>

      <MicTest mic={s.mic} onMic={(mic) => setS({ ...s, mic })} />

      <label>
        ປຸ່ມກົດຄ້າງເພື່ອເວົ້າ
        <input
          value={s.shortcut}
          onChange={(e) => setS({ ...s, shortcut: e.target.value })}
          placeholder="Ctrl+Alt+Space"
          spellCheck={false}
        />
      </label>

      <label>
        ຟັງສຽງ (ສຽງ → ຂໍ້ຄວາມ)
        <select value={s.asr_model} onChange={(e) => setS({ ...s, asr_model: e.target.value })}>
          {view.asr.map((m) => (
            <option key={m.id} value={m.id}>
              {m.label}
            </option>
          ))}
        </select>
      </label>
      {asr && <ModelStatus m={asr} progress={progress[asr.id]} onDownload={download} />}

      <label className="check">
        <input type="checkbox" checked={s.speak} onChange={(e) => setS({ ...s, speak: e.target.checked })} />
        ອ່ານຄຳຕອບອອກສຽງ
      </label>

      <label>
        ສຽງເວົ້າ
        <select value={s.tts_voice} onChange={(e) => setS({ ...s, tts_voice: e.target.value })}>
          {view.tts.map((m) => (
            <option key={m.id} value={m.id}>
              {m.label}
            </option>
          ))}
          <option value="elevenlabs">ElevenLabs (cloud, ຕ້ອງມີ key)</option>
          <option value="">ບໍ່ເວົ້າ</option>
        </select>
      </label>
      {tts && <ModelStatus m={tts} progress={progress[tts.id]} onDownload={download} />}
      {tts && !tts.langs.includes("lo") && !tts.langs.includes("*") && (
        <div className="muted">ສຽງນີ້ອ່ານພາສາລາວບໍ່ໄດ້ — ປະໂຫຍກລາວຈະສະແດງເປັນຂໍ້ຄວາມຢ່າງດຽວ</div>
      )}

      {tts && (
        <div className="row">
          <label style={{ flex: 1 }}>
            ສຽງທີ
            <input
              type="number"
              min={0}
              value={s.speaker}
              onChange={(e) => setS({ ...s, speaker: Number(e.target.value) || 0 })}
            />
          </label>
          <label style={{ flex: 1 }}>
            ຄວາມໄວ
            <input
              type="number"
              min={0.5}
              max={2}
              step={0.1}
              value={s.speed}
              onChange={(e) => setS({ ...s, speed: Number(e.target.value) || 1 })}
            />
          </label>
        </div>
      )}

      <label>
        ຄວາມດັງຂອງສຽງລາວ: {Math.round(s.volume * 100)}%
        <input
          type="range"
          min={0}
          max={1}
          step={0.05}
          value={s.volume}
          onChange={(e) => setS({ ...s, volume: Number(e.target.value) })}
        />
      </label>

      {s.tts_voice === "elevenlabs" && (
        <>
          <label>
            ElevenLabs API key
            <div className="row">
              <input
                type="password"
                value={elevenKey}
                onChange={(e) => setElevenKey(e.target.value)}
                placeholder={view.has_eleven_key ? "•••• ເກັບໃນ keychain ແລ້ວ" : "ວາງ key ໃສ່ນີ້"}
                spellCheck={false}
              />
              {view.has_eleven_key && (
                <button
                  type="button"
                  className="text-btn"
                  onClick={() => voice.forgetElevenKey().then(refresh)}
                >
                  ລຶບ
                </button>
              )}
            </div>
          </label>
          <label>
            Voice ID
            <input
              value={s.eleven_voice_id}
              onChange={(e) => setS({ ...s, eleven_voice_id: e.target.value })}
              spellCheck={false}
            />
          </label>
        </>
      )}

      {status && <div className="status">{status}</div>}

      <div className="row">
        <button type="button" className="text-btn" onClick={test}>
          🔊 ລອງຟັງ
        </button>
        <button type="submit" className="primary">
          ບັນທຶກ
        </button>
      </div>
    </form>
  );
}

function ModelStatus({
  m,
  progress,
  onDownload,
}: {
  m: ModelView;
  progress?: DownloadProgress;
  onDownload: (m: ModelView) => void;
}) {
  if (m.installed) return <div className="muted">✓ ຢູ່ໃນເຄື່ອງແລ້ວ</div>;
  if (progress) {
    const pct = progress.total ? Math.floor((progress.done / progress.total) * 100) : 0;
    return (
      <div className="progress" role="progressbar" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100}>
        <div style={{ width: `${pct}%` }} />
        <span>
          {formatMB(progress.done)} / {formatMB(progress.total)}
        </span>
      </div>
    );
  }
  return (
    <button type="button" className="text-btn" style={{ alignSelf: "flex-start" }} onClick={() => onDownload(m)}>
      ⬇ ດາວໂຫຼດ ({formatMB(m.size)}, ຄັ້ງດຽວ)
    </button>
  );
}
