import type { Area } from "./ledges";

/** Her window with the chat open, in logical px: room for the two side panes. */
export const CHAT_W = 720;
/** Tallest the chat window gets (logical px); the bubble grows into it. */
export const CHAT_H = 820;

export interface Size {
  w: number;
  h: number;
}

/**
 * Window size (physical px) with the chat open: wide enough for the panes
 * (never wider than the screen), tall up to CHAT_H but not past the top of
 * the screen above her feet, and never smaller than her normal window.
 */
export function chatSize(base: Size, feetY: number, area: Area, scale: number): Size {
  const w = Math.max(base.w, Math.min(Math.round(CHAT_W * scale), area.w));
  const room = feetY - area.y;
  const h = Math.max(base.h, Math.min(Math.round(CHAT_H * scale), room));
  return { w, h };
}

/** New window position for a new size: her feet stay put, centred. */
export function regrow(x: number, y: number, from: Size, to: Size): { x: number; y: number } {
  return { x: Math.round(x + (from.w - to.w) / 2), y: y + from.h - to.h };
}
