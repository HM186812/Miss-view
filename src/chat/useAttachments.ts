import { useEffect, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { brain } from "../ai/brain";
import { addDocs, attachError, base64Blob, MAX_PICS, type AttachedDoc } from "./attach";
import { loadImage, type Attached } from "./images";

/**
 * Pictures and documents waiting to be sent with the next message: pasted
 * (Ctrl+V), picked with 📎, or dropped on the chat. `say` shows a notice.
 */
export function useAttachments(say: (text: string) => void) {
  const [pics, setPics] = useState<Attached[]>([]);
  const [docs, setDocs] = useState<AttachedDoc[]>([]);
  /** Files are being dragged over the window. */
  const [dragging, setDragging] = useState(false);
  /** The latest pictures and files, for additions that finish after an await
   *  (synced on every render, and updated right away when adding). */
  const now = useRef({ pics, docs });
  now.current = { pics, docs };

  async function addPictures(files: Iterable<Blob>) {
    const list = Array.from(files).filter((f) => f.type.startsWith("image/"));
    if (!list.length) return;
    let loaded: Attached[];
    try {
      loaded = await Promise.all(list.map(loadImage));
    } catch {
      return say("ເປີດຮູບນີ້ບໍ່ໄດ້");
    }
    // Counted against the pictures there are now (others may have come in meanwhile).
    const all = [...now.current.pics, ...loaded];
    now.current.pics = all.slice(0, MAX_PICS);
    setPics(now.current.pics);
    if (all.length > MAX_PICS) say(`ສົ່ງຮູບໄດ້ເທື່ອລະ ${MAX_PICS} ຮູບ`);
    // Say up front if this model can't look at pictures (not knowing isn't an error).
    if ((await brain.canSee().catch(() => true)) === false) say("model ນີ້ເບິ່ງຮູບບໍ່ໄດ້ 🖼️ ປ່ຽນເປັນ model ທີ່ເຫັນຮູບ (ເຊັ່ນ gemma3, Claude) ໃນການຕັ້ງຄ່າ");
  }

  /** Files by path (picked or dropped): check each, then attach what can be used. */
  async function addPaths(paths: string[]) {
    if (!paths.length) return;
    let infos: Awaited<ReturnType<typeof brain.attachInfo>>;
    try {
      infos = await brain.attachInfo(paths);
    } catch (err) {
      return say(`ກວດໄຟລ໌ບໍ່ໄດ້: ${String(err)}`);
    }
    const problems = infos.filter((i) => i.error).map(attachError);
    const blobs: Blob[] = [];
    for (const i of infos.filter((x) => !x.error && x.kind === "image")) {
      try {
        const f = await brain.attachImage(i.path);
        blobs.push(base64Blob(f.base64, f.media_type));
      } catch {
        problems.push(`ເປີດຮູບ ${i.name} ບໍ່ໄດ້`);
      }
    }
    const fresh = infos.filter((x) => !x.error && x.kind === "doc").map(({ path, name }) => ({ path, name }));
    if (fresh.length) {
      // Added to the files there are now, not the ones from before the checks.
      const r = addDocs(now.current.docs, fresh);
      now.current.docs = r.docs;
      setDocs(r.docs);
      if (r.dropped) problems.push(`ແນບໄຟລ໌ໄດ້ເທື່ອລະ ${r.docs.length} ໄຟລ໌`);
    }
    if (problems.length) say(problems.join("\n"));
    if (blobs.length) await addPictures(blobs);
  }

  async function pick() {
    try {
      await addPaths(await brain.attachPick());
    } catch (err) {
      say(String(err));
    }
  }

  // Files dropped on the window (Tauri hands over their paths).
  const latest = useRef(addPaths);
  latest.current = addPaths;
  useEffect(() => {
    const off = getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === "enter" || payload.type === "over") setDragging(true);
      else if (payload.type === "leave") setDragging(false);
      else {
        setDragging(false);
        latest.current(payload.paths);
      }
    });
    return () => {
      off.then((f) => f());
    };
  }, []);

  function clear() {
    setPics([]);
    setDocs([]);
  }

  return { pics, setPics, docs, setDocs, dragging, addPictures, pick, clear };
}
