import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef, useState } from "react";

/** Mirrors voice::VoiceSettings in Rust. */
export interface VoiceSettings {
  speak: boolean;
  asr_model: string;
  tts_voice: string;
  speaker: number;
  speed: number;
  language: string;
  shortcut: string;
  eleven_voice_id: string;
  /** Microphone name ("" = Windows default). */
  mic: string;
  /** Speaking volume 0..1. */
  volume: number;
}

export interface ModelView {
  id: string;
  label: string;
  langs: string[];
  size: number;
  license: string;
  installed: boolean;
}

export interface VoiceView {
  settings: VoiceSettings;
  asr: ModelView[];
  tts: ModelView[];
  has_eleven_key: boolean;
  downloading: string[];
  speaking: boolean;
}

export interface MicCheck {
  peak: number;
  heard: boolean;
  text: string | null;
}

export interface DownloadProgress {
  id: string;
  done: number;
  total: number;
}

export interface VoiceErrorPayload {
  kind: "asr_missing" | "mic" | "asr" | "tts" | "heard_nothing";
  detail: string;
}

export type ListenPhase = "idle" | "listening" | "transcribing";

export const voice = {
  get: () => invoke<VoiceView>("voice_get"),
  save: (settings: VoiceSettings, elevenKey?: string) =>
    invoke<void>("voice_save", { settings, elevenKey: elevenKey || null }),
  forgetElevenKey: () => invoke<void>("voice_forget_eleven_key"),
  download: (id: string) => invoke<void>("voice_download", { id }),
  mics: () => invoke<string[]>("voice_mics"),
  micCheck: (mic: string, seconds = 3) => invoke<MicCheck>("voice_mic_check", { mic, seconds }),
  pttStart: () => invoke<void>("voice_ptt_start"),
  pttStop: () => invoke<void>("voice_ptt_stop"),
  stop: () => invoke<void>("voice_stop"),
  test: (text: string) => invoke<void>("voice_test", { text }),
  callStart: () => invoke<void>("call_start"),
  callStop: () => invoke<void>("call_stop"),
};

export function voiceErrorText(e: VoiceErrorPayload): string {
  switch (e.kind) {
    case "asr_missing":
      return "ຍັງບໍ່ມີໂມເດວຟັງສຽງ 🎧 ດາວໂຫຼດໃນ ຕັ້ງຄ່າສຽງ ກ່ອນເດີ້";
    case "mic":
      return `ເປີດໄມໂຄຣໂຟນບໍ່ໄດ້ 🎙️ (${e.detail})`;
    case "heard_nothing":
      return "ບໍ່ໄດ້ຍິນຫຍັງເລີຍ ລອງເວົ້າໃໝ່ອີກເທື່ອເດີ້";
    case "asr":
      return `ແປງສຽງເປັນຂໍ້ຄວາມບໍ່ໄດ້: ${e.detail}`;
    case "tts":
      return `ເວົ້າອອກສຽງບໍ່ໄດ້: ${e.detail}`;
  }
}

export function formatMB(bytes: number): string {
  return `${Math.round(bytes / 1_048_576)} MB`;
}

/** Live voice status for the companion: listening phase, speaking, mouth level. */
export function useVoice(handlers: {
  onTranscript: (text: string) => void;
  onError: (e: VoiceErrorPayload) => void;
  onUnsupported: () => void;
}) {
  const [phase, setPhase] = useState<ListenPhase>("idle");
  const [speaking, setSpeaking] = useState(false);
  const [level, setLevel] = useState(0);
  const h = useRef(handlers);
  h.current = handlers;

  useEffect(() => {
    const offs = [
      listen<ListenPhase>("voice-state", (e) => setPhase(e.payload)),
      listen<string>("voice-transcript", (e) => h.current.onTranscript(e.payload)),
      listen<VoiceErrorPayload>("voice-error", (e) => h.current.onError(e.payload)),
      listen<string>("voice-unsupported", () => h.current.onUnsupported()),
      listen<boolean>("voice-speaking", (e) => {
        setSpeaking(e.payload);
        if (!e.payload) setLevel(0);
      }),
      listen<number>("voice-level", (e) => setLevel(e.payload)),
    ];
    return () => {
      offs.forEach((p) => p.then((f) => f()));
    };
  }, []);

  return { phase, speaking, level };
}

export type CallState = "off" | "listening" | "hearing" | "busy";

/** Hands-free call status, from the Rust call loop. */
export function useCallState(): CallState {
  const [s, setS] = useState<CallState>("off");
  useEffect(() => {
    const off = listen<CallState>("call-state", (e) => setS(e.payload));
    return () => {
      off.then((f) => f());
    };
  }, []);
  return s;
}
