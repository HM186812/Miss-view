import { describe, expect, it } from "vitest";
import { badgeOf, folderOf, safeLink, svgSrc } from "./docs";

describe("document window helpers", () => {
  it("only lets web and mail links out", () => {
    expect(safeLink("https://example.com/a")).toBe("https://example.com/a");
    expect(safeLink("mailto:a@b.c")).toBe("mailto:a@b.c");
    expect(safeLink("javascript:alert(1)")).toBeNull();
    expect(safeLink("file:///C:/Windows/win.ini")).toBeNull();
    expect(safeLink("relative/page")).toBeNull();
    expect(safeLink(undefined)).toBeNull();
  });

  it("shows SVG as an encoded image", () => {
    const src = svgSrc('<svg xmlns="http://www.w3.org/2000/svg"><script>x</script></svg>');
    expect(src.startsWith("data:image/svg+xml;charset=utf-8,")).toBe(true);
    expect(src).not.toContain("<");
  });

  it("splits the folder from a Windows path", () => {
    expect(folderOf(String.raw`C:\Users\a\Documents\Miss Viwe\ບັນທຶກ\note.md`)).toBe(String.raw`C:\Users\a\Documents\Miss Viwe\ບັນທຶກ`);
    expect(folderOf("C:/notes/a.md")).toBe("C:/notes");
    expect(folderOf("note.md")).toBe("");
  });
});

describe("badgeOf", () => {
  it("labels a work by its extension", () => {
    expect(badgeOf("ແຜນ.md")).toBe("MD");
    expect(badgeOf("logo.svg")).toBe("SVG");
    expect(badgeOf("noext")).toBe("FILE");
    expect(badgeOf(".hidden")).toBe("FILE");
    expect(badgeOf("a.markdown")).toBe("FILE");
  });
});
