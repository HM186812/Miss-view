import { invoke } from "@tauri-apps/api/core";

/** Mirrors docs::DocView in Rust. */
export interface DocView {
  path: string;
  name: string;
  kind: "markdown" | "svg" | "text";
  content: string;
}

/** Mirrors docs::Work: one thing she made this session. */
export interface Work {
  path: string;
  name: string;
  /** null: not a document (opens in its own app). */
  kind: DocView["kind"] | null;
}

/** Short label for a work's type, from its file name: "MD", "SVG", "PNG"… */
export function badgeOf(name: string): string {
  const i = name.lastIndexOf(".");
  const ext = i > 0 ? name.slice(i + 1).toUpperCase() : "";
  return ext && ext.length <= 4 ? ext : "FILE";
}

export const docs = {
  /** Everything she wrote this session, newest first. */
  works: () => invoke<Work[]>("doc_works"),
  /** Open one: documents in the document window, other files in their app. */
  focus: (path: string) => invoke<void>("doc_focus", { path }),
  /** A document she wrote (by path), or the newest one. */
  get: (path?: string) => invoke<DocView | null>("doc_get", { path: path ?? null }),
  recent: () => invoke<[string, string][]>("doc_recent"),
  openExternal: (path: string) => invoke<void>("doc_open_external", { path }),
  reveal: (path: string) => invoke<void>("doc_reveal", { path }),
  show: () => invoke<void>("doc_show"),
};

/** Only web and mail links leave the window (opened in the browser); others do nothing. */
export function safeLink(href: string | undefined): string | null {
  if (!href) return null;
  try {
    const u = new URL(href);
    return u.protocol === "https:" || u.protocol === "http:" || u.protocol === "mailto:" ? u.href : null;
  } catch {
    return null;
  }
}

/** An SVG shown as an image: scripts and outside files inside it never load. */
export function svgSrc(svg: string): string {
  return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

/** The folder part of a path, for the header. */
export function folderOf(path: string): string {
  const i = Math.max(path.lastIndexOf("\\"), path.lastIndexOf("/"));
  return i > 0 ? path.slice(0, i) : "";
}
