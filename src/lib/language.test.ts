import { describe, expect, it } from "vitest";
import { allLanguages, knows, mismatch, modelFor, systemLanguage } from "./language";
import { mockModels, recommendedModel } from "./mockData";

const models = (language: string, ready = true) => mockModels(ready).map((m) => ({ ...m, recommended: m.id === recommendedModel(language) }));

describe("languages and models", () => {
  it("matches a region to its language", () => {
    expect(knows({ languages: ["en"] }, "en-GB")).toBe(true);
    expect(knows({ languages: ["en"] }, "de")).toBe(false);
    expect(knows({ languages: ["en"] }, "auto")).toBe(true);
  });
  it("starts from the first system language any model knows", () => {
    expect(systemLanguage(models("en"), ["eo", "pt-BR", "en-US"])).toBe("pt");
    expect(systemLanguage(models("en"), ["eo"])).toBeNull();
    expect(systemLanguage(models("en"), [])).toBeNull();
  });
  it("offers the recommended model, and another able one if the flag points at one that is not", () => {
    expect(modelFor(models("de"), "de")!.id).toBe("parakeet-ultra");
    expect(modelFor(models("ja"), "ja")!.id).toBe("whisper-turbo");
    expect(modelFor(models("en"), "ja")!.id).toBe("whisper-turbo");
    expect(modelFor(models("en"), "eo")).toBeNull();
    expect(modelFor([], "en")).toBeNull();
  });
  it("speaks up only when the model in use cannot do the language", () => {
    expect(mismatch(models("en"), "en")).toBeNull();
    expect(mismatch(models("en"), "auto")).toBeNull();
    expect(mismatch(models("en", false), "de")).toBeNull();
    expect(mismatch(null, "de")).toBeNull();
    expect(mismatch(models("de"), "de")!.better!.id).toBe("parakeet-ultra");
    const both = models("de").map((m) => (m.id === "whisper-turbo" ? { ...m, state: "ready" as const } : m));
    expect(mismatch(both, "de")!.better!.id).toBe("whisper-turbo");
  });
  it("lists each language once, by name", () => {
    const list = allLanguages(models("en"));
    expect(new Set(list.map((l) => l.value)).size).toBe(list.length);
    expect(list.find((l) => l.value === "cy")?.label).toBe("Welsh");
  });
});
