import { describe, expect, it } from "vitest";
import { baseName, chatWhen, newTurn, nextQueued, patchTurn, splitUserLine, takeQueued, turnsFrom, type Turn } from "./turns";

const t = (key: number, status: Turn["status"]): Turn => ({ ...newTurn(key, `m${key}`), status });

describe("turnsFrom", () => {
  it("pairs each message with the replies after it", () => {
    const turns = turnsFrom([
      { role: "assistant", text: "orphan" },
      { role: "user", text: "ສະບາຍດີ" },
      { role: "assistant", text: "ສະບາຍດີ 😊" },
      { role: "user", text: "ເປີດ youtube" },
      { role: "user", text: "ຂອບໃຈ" },
      { role: "assistant", text: "" },
      { role: "assistant", text: "ຍິນດີ" },
    ]);
    expect(turns.map((t) => [t.user, t.reply])).toEqual([
      ["ສະບາຍດີ", "ສະບາຍດີ 😊"],
      ["ເປີດ youtube", ""],
      ["ຂອບໃຈ", "ຍິນດີ"],
    ]);
    expect(turns.every((t) => t.status === "done")).toBe(true);
    expect(new Set(turns.map((t) => t.key)).size).toBe(3);
  });

  it("keeps the steps and files saved with a reply", () => {
    const [x] = turnsFrom([
      { role: "user", text: "ຂຽນໂນດ" },
      {
        role: "assistant",
        text: "ແລ້ວ",
        extra: { steps: [{ summary: "ຂຽນໂນດ", status: "done" }], works: [{ path: "C:\\n\\a.md", name: "a.md" }], secs: 9 },
      },
    ]);
    expect(x.steps).toHaveLength(1);
    expect(x.works[0].name).toBe("a.md");
    expect(x.secs).toBe(9);
    expect(baseName("C:\\n\\ລົດ.md")).toBe("ລົດ.md");
    expect(baseName("/tmp/x.svg")).toBe("x.svg");
  });

  it("turns the saved picture note into a count", () => {
    const [t] = turnsFrom([{ role: "user", text: "ນີ້ແມ່ນຫຍັງ\n\n(sent 2 picture(s))" }]);
    expect(t.user).toBe("ນີ້ແມ່ນຫຍັງ");
    expect(t.pics).toBe(2);
    expect(t.files).toEqual([]);
  });

  it("turns the saved file note into file names (with pictures after it)", () => {
    const [t] = turnsFrom([
      { role: "user", text: "ສະຫຼຸບໃຫ້ແດ່\n\n(attached file(s): C:\\Docs\\ລາຄາ.xlsx; D:\\a b\\report.pdf)\n\n(sent 1 picture(s))" },
    ]);
    expect(t.user).toBe("ສະຫຼຸບໃຫ້ແດ່");
    expect(t.files).toEqual(["ລາຄາ.xlsx", "report.pdf"]);
    expect(t.pics).toBe(1);
    expect(splitUserLine("(attached file(s) is just words")).toEqual({ user: "(attached file(s) is just words", pics: 0, files: [] });
  });
});

describe("queue", () => {
  it("sends queued messages in order", () => {
    const before = [t(1, "done"), t(2, "answering"), t(3, "queued"), t(4, "queued")];
    expect(nextQueued(before)?.key).toBe(3);
    const turns = patchTurn(before, 3, { status: "answering" });
    expect(nextQueued(turns)?.key).toBe(4);
    expect(turns[0]).toBe(before[0]);
    expect(before[2].status).toBe("queued");
    expect(nextQueued([t(1, "done")])).toBeUndefined();
  });
});

describe("takeQueued", () => {
  it("moves waiting messages back to the input box after a stop", () => {
    const turns = [t(1, "done"), t(2, "answering"), t(3, "queued"), t(4, "queued")];
    const r = takeQueued(turns, " half typed ");
    expect(r.turns.map((x) => x.key)).toEqual([1, 2]);
    expect(r.input).toBe("half typed\n\nm3\n\nm4");
    expect(takeQueued(turns, "").input).toBe("m3\n\nm4");
  });

  it("changes nothing when none are waiting", () => {
    const turns = [t(1, "done")];
    const r = takeQueued(turns, "abc");
    expect(r.turns).toBe(turns);
    expect(r.input).toBe("abc");
  });
});

describe("chatWhen", () => {
  const now = new Date(2026, 10, 19, 18, 30);
  const secs = (d: Date) => d.getTime() / 1000;
  it("shows the time today, the day otherwise", () => {
    expect(chatWhen(secs(new Date(2026, 10, 19, 9, 5)), now)).toBe("09:05");
    expect(chatWhen(secs(new Date(2026, 10, 18, 23, 0)), now)).toBe("18/11");
    expect(chatWhen(secs(new Date(2025, 0, 2)), now)).toBe("2/1/2025");
  });
});
