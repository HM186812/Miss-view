import { invoke } from "@tauri-apps/api/core";

/** Mirrors settings::CharacterSettings. */
export interface CharacterSettings {
  scale: number;
  speed: number;
  no_perch: string[];
  sunglasses: boolean;
}

export interface Appearance {
  character: CharacterSettings;
  quiet: boolean;
}

export interface GeneralSettings {
  quiet: boolean;
  onboarded: boolean;
}

export type Section = "onboarding" | "brain" | "voice" | "character" | "memory" | "tools" | "news" | "usage" | "skills" | "general";

export const appSettings = {
  appearance: () => invoke<Appearance>("appearance_get"),
  saveCharacter: (settings: CharacterSettings) => invoke<void>("character_save", { settings }),
  general: () => invoke<GeneralSettings>("general_get"),
  setQuiet: (quiet: boolean) => invoke<void>("set_quiet", { quiet }),
  finishOnboarding: () => invoke<void>("finish_onboarding"),
  autostart: () => invoke<boolean>("autostart_get"),
  setAutostart: (enabled: boolean) => invoke<void>("autostart_set", { enabled }),
  open: (section?: Section) => invoke<void>("open_settings", { section: section ?? null }),
  openApps: () => invoke<string[]>("open_apps"),
};

/** Which window this page is running in. */
export const isSettingsWindow = new URLSearchParams(window.location.search).get("window") === "settings";
