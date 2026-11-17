import { describe, expect, it } from "vitest";
import { errorText } from "./brain";

describe("errorText for quota and rate limits", () => {
  it("out of credit says switching model won't help", () => {
    const t = errorText({ kind: "quota", detail: "credit|gpt-5|You exceeded your current quota" });
    expect(t).toContain("ປ່ຽນ model ບໍ່ຊ່ວຍ");
    expect(t).toContain('"You exceeded your current quota"');
  });

  it("daily cap names the model and suggests another", () => {
    const t = errorText({ kind: "quota", detail: "daily|gemini-3-flash-preview|" });
    expect(t).toContain("gemini-3-flash-preview");
    expect(t).not.toContain("ຂໍ້ຄວາມຈາກຜູ້ໃຫ້ບໍລິການ");
  });

  it("keeps a provider message that holds '|'", () => {
    expect(errorText({ kind: "quota", detail: "unknown|m|a|b" })).toContain('"a|b"');
  });

  it("rate limit is not called out of money and gives the wait", () => {
    expect(errorText({ kind: "rate_limited", detail: 37 })).toContain("37 ວິນາທີ");
    expect(errorText({ kind: "rate_limited", detail: 432 })).toContain("8 ນາທີ");
    expect(errorText({ kind: "rate_limited", detail: 0 })).toContain("ບໍ່ແມ່ນເງິນໝົດ");
  });
});
