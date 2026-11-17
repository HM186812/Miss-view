import { openUrl } from "@tauri-apps/plugin-opener";
import "./brain-help.css";

/** Where to get a key (or the app) and which model to start with, per provider. */
const HOW: Record<string, { get: string; url?: string; model: string }> = {
  gemini: { get: "ເອົາ API key ຟຣີທີ່ Google AI Studio", url: "https://aistudio.google.com/apikey", model: "gemini-3-flash-preview (ຫຼື gemini-3.8-flash ເມື່ອບໍ່ຫຍຸ້ງ). ຢ່າເລືອກໂຕທີ່ມີຄຳວ່າ live" },
  anthropic: { get: "ສ້າງ API key ທີ່ Anthropic Console (ຕ້ອງເຕີມເງິນ)", url: "https://console.anthropic.com/settings/keys", model: "claude-opus-5-5 (ເກັ່ງສຸດ) ຫຼື claude-sonnet-5-5 (ໄວ ແລະ ຖືກກວ່າ)" },
  openai: { get: "ສ້າງ API key ທີ່ OpenAI Platform (ຕ້ອງເຕີມເງິນ)", url: "https://platform.openai.com/api-keys", model: "ເລືອກຈາກລາຍການຫຼັງກົດ ↻" },
  openrouter: { get: "ສ້າງ key ທີ່ OpenRouter: ໃຊ້ໄດ້ຫຼາຍຮ້ອຍ model ດ້ວຍ key ດຽວ (ລວມ Hermes)", url: "https://openrouter.ai/keys", model: "ພິມຄົ້ນຫາ ເຊັ່ນ hermes, gemini, claude" },
  nous: { get: "ສ້າງ key ທີ່ Nous Portal", url: "https://portal.nousresearch.com", model: "ເລືອກ Hermes ຈາກລາຍການຫຼັງກົດ ↻" },
  nvidia: { get: "ສ້າງ key ທີ່ NVIDIA Build", url: "https://build.nvidia.com", model: "ເລືອກຈາກລາຍການຫຼັງກົດ ↻" },
  ollama: { get: "ບໍ່ຕ້ອງມີ key: ຕິດຕັ້ງ Ollama ແລ້ວດາວໂຫຼດ model (ເຊັ່ນ ollama pull qwen3:4b)", url: "https://ollama.com/download", model: "qwen3 ໃຊ້ tool ໄດ້; gemma3 ລົມໄດ້ຢ່າງດຽວ. model ນ້ອຍຂຽນລາວບໍ່ຄ່ອຍຖືກ" },
  lmstudio: { get: "ບໍ່ຕ້ອງມີ key: ເປີດ LM Studio, ໂຫຼດ model, ແລ້ວເປີດ Local Server", url: "https://lmstudio.ai", model: "model ທີ່ໂຫຼດໄວ້ໃນ LM Studio" },
  custom: { get: "ໃສ່ Base URL ຂອງ server ທີ່ເຂົ້າກັນໄດ້ກັບ OpenAI (ລົງທ້າຍດ້ວຍ /v1) ແລະ key ຖ້າມີ", model: "ຊື່ model ຕາມທີ່ server ນັ້ນໃຊ້" },
};

/** Settings → Brain, below the form: how to switch brains, for this provider. */
export function BrainHelp({ provider, needsKey }: { provider: string; needsKey: boolean }) {
  const how = HOW[provider] ?? HOW.custom;
  return (
    <details className="brain-help" open>
      <summary>ວິທີປ່ຽນສະໝອງ</summary>
      <ol>
        <li>ເລືອກ <b>ຜູ້ໃຫ້ບໍລິການ</b> ຂ້າງເທິງ. Base URL ຈະຕື່ມໃຫ້ເອງ.</li>
        <li>
          {how.get}
          {how.url && (
            <>
              {" "}
              <button type="button" className="link" onClick={() => openUrl(how.url!)}>
                ເປີດ ↗
              </button>
            </>
          )}
        </li>
        {needsKey && <li>ວາງ key ໃສ່ຊ່ອງ <b>API key</b>. ມັນເກັບໄວ້ໃນ Windows Credential Manager ບໍ່ແມ່ນໄຟລ໌.</li>}
        <li>ກົດ <b>↻</b> ເພື່ອໂຫຼດລາຍຊື່, ແລ້ວເລືອກ <b>model</b>: {how.model}.</li>
        <li>ກົດ <b>Test</b>. ຖ້າຂຶ້ນ ✓ ແມ່ນໃຊ້ໄດ້.</li>
        <li>ກົດ <b>ບັນທຶກ</b>. ຂໍ້ຄວາມຕໍ່ໄປໃຊ້ສະໝອງໃໝ່ທັນທີ, ບໍ່ຕ້ອງປິດແອັບ. ຄວາມຈຳ ແລະ ບຸກຄະລິກຍັງຢູ່ຄືເກົ່າ.</li>
      </ol>
      <p className="muted">
        ຖ້າຂຶ້ນ ⚠ "ສັ່ງງານບໍ່ໄດ້", model ນັ້ນລົມໄດ້ຢ່າງດຽວ. ຖ້າ Viwe ບອກວ່າ model ຖືກປິດ ຫຼື ບໍ່ຕອບ, ກັບມາເລືອກ model ອື່ນ.
      </p>
    </details>
  );
}
