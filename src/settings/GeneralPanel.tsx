import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { appSettings, type Appearance } from "./api";

export function GeneralPanel({ onRestartOnboarding }: { onRestartOnboarding: () => void }) {
  const [autostart, setAutostart] = useState(false);
  const [quiet, setQuiet] = useState(false);
  const [status, setStatus] = useState<string | null>(null);

  useEffect(() => {
    appSettings.autostart().then(setAutostart).catch(() => {});
    appSettings.general().then((g) => setQuiet(g.quiet));
    // The tray can switch quiet mode too.
    const off = listen<Appearance>("appearance-changed", (e) => setQuiet(e.payload.quiet));
    return () => {
      off.then((f) => f());
    };
  }, []);

  async function toggleAutostart(on: boolean) {
    try {
      await appSettings.setAutostart(on);
      setAutostart(on);
      setStatus(on ? "ລາວຈະມາພ້ອມ Windows ✓" : "ປິດການເລີ່ມພ້ອມ Windows ແລ້ວ");
    } catch (err) {
      setStatus(`ປ່ຽນບໍ່ໄດ້: ${String(err)}`);
    }
  }

  async function toggleQuiet(on: boolean) {
    await appSettings.setQuiet(on);
    setQuiet(on);
  }

  return (
    <div className="settings">
      <div className="settings-head">
        <strong>ທົ່ວໄປ</strong>
      </div>
      <label className="check">
        <input type="checkbox" checked={autostart} onChange={(e) => toggleAutostart(e.target.checked)} />
        ເປີດ Miss Viwe ພ້ອມ Windows
      </label>
      <label className="check">
        <input type="checkbox" checked={quiet} onChange={(e) => toggleQuiet(e.target.checked)} />
        ໂໝດງຽບ — ບໍ່ອ່ານອອກສຽງ ແລະ ນັ່ງຢູ່ບ່ອນດຽວ
      </label>
      <div className="muted">ຂໍ້ມູນທັງໝົດເກັບໃນເຄື່ອງນີ້. API key ເກັບໃນ Windows Credential Manager, ບໍ່ຢູ່ໃນໄຟລ໌ຕັ້ງຄ່າ.</div>
      {status && <div className="status">{status}</div>}
      <div className="row">
        <button type="button" className="text-btn" onClick={onRestartOnboarding}>
          ເລີ່ມຕັ້ງຄ່າຄັ້ງທຳອິດໃໝ່
        </button>
        <span />
      </div>
    </div>
  );
}
