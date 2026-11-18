import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import "@fontsource/noto-sans-lao/400.css";
import "@fontsource/noto-sans-lao/600.css";
import "@fontsource/noto-sans-lao/700.css";
import { docs, folderOf, safeLink, svgSrc, type DocView } from "./docs";
import "./doc.css";

/** Markdown is data: links open in the browser, pictures from the web never load. */
const MD: Components = {
  a: ({ href, children }) => {
    const url = safeLink(href);
    return (
      <a
        href={url ?? undefined}
        onClick={(e) => {
          e.preventDefault();
          if (url) openUrl(url).catch(() => {});
        }}
        title={url ?? undefined}
      >
        {children}
      </a>
    );
  },
  img: ({ alt }) => <span className="doc-img-alt">[ຮູບ: {alt || "ບໍ່ມີຊື່"}]</span>,
};

/**
 * The document window: shows the note or file she just wrote, with buttons
 * to open it in its own app, show it in File Explorer, or copy it.
 */
export function DocApp() {
  const [doc, setDoc] = useState<DocView | null>(null);
  const [recent, setRecent] = useState<[string, string][]>([]);
  const [status, setStatus] = useState<string | null>(null);

  async function load(path?: string) {
    try {
      setDoc(await docs.get(path));
      setRecent(await docs.recent());
      setStatus(null);
    } catch (err) {
      setStatus(String(err));
    }
  }

  useEffect(() => {
    document.documentElement.classList.add("doc-window");
    load();
    const off = listen<string>("doc-open", ({ payload }) => load(payload));
    return () => {
      off.then((f) => f());
    };
  }, []);

  async function act(f: () => Promise<void>, done?: string) {
    try {
      await f();
      if (done) setStatus(done);
    } catch (err) {
      setStatus(String(err));
    }
  }

  if (!doc) {
    return (
      <main className="doc-empty">
        <p>ຍັງບໍ່ມີເອກະສານ</p>
        <p className="muted">ເມື່ອ Viwe ຂຽນບັນທຶກ ຫຼື ໄຟລ໌ໃຫ້, ມັນຈະສະແດງຢູ່ນີ້.</p>
        {status && <p className="muted">{status}</p>}
      </main>
    );
  }

  return (
    <main className="doc">
      <header className="doc-head">
        <div className="doc-title">
          <h1 title={doc.name}>{doc.name}</h1>
          <span className="muted" title={doc.path}>
            {folderOf(doc.path)}
          </span>
        </div>
        <div className="doc-actions">
          {recent.length > 1 && (
            <select value={doc.path} onChange={(e) => load(e.target.value)} aria-label="ເອກະສານອື່ນທີ່ຂຽນມື້ນີ້">
              {recent.map(([path, name]) => (
                <option key={path} value={path}>
                  {name}
                </option>
              ))}
            </select>
          )}
          <button type="button" className="secondary" onClick={() => act(() => navigator.clipboard.writeText(doc.content), "ສຳເນົາແລ້ວ ✓")}>
            ສຳເນົາ
          </button>
          <button type="button" className="secondary" onClick={() => act(() => docs.reveal(doc.path))}>
            ເປີດໂຟນເດີ
          </button>
          <button type="button" className="primary" onClick={() => act(() => docs.openExternal(doc.path))}>
            ເປີດໃນແອັບ
          </button>
        </div>
      </header>
      {status && (
        <div className="doc-status" role="status">
          {status}
        </div>
      )}
      <article className={`doc-body ${doc.kind}`}>
        {doc.kind === "markdown" ? (
          <ReactMarkdown remarkPlugins={[remarkGfm]} components={MD}>
            {doc.content}
          </ReactMarkdown>
        ) : doc.kind === "svg" ? (
          <img className="doc-svg" src={svgSrc(doc.content)} alt={doc.name} />
        ) : (
          <pre>{doc.content}</pre>
        )}
      </article>
    </main>
  );
}
