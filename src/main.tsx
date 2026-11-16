import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { isSettingsWindow } from "./settings/api";
import { SettingsApp } from "./settings/SettingsApp";
import { PlayerApp } from "./media/PlayerApp";

const isPlayerWindow = new URLSearchParams(window.location.search).get("window") === "player";

// One bundle, three windows: the character (main), settings and the music player.
ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>{isSettingsWindow ? <SettingsApp /> : isPlayerWindow ? <PlayerApp /> : <App />}</React.StrictMode>,
);
