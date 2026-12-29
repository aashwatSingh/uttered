import type { ModelInfo } from "./types";
import { languageName } from "./format";

/** "en-GB" and "en_US" are both "en". */
export const baseLanguage = (code: string): string => code.split(/[-_]/)[0]!.toLowerCase();

export function knows(model: Pick<ModelInfo, "languages">, language: string): boolean {
  return language === "auto" || model.languages.some((l) => baseLanguage(l) === baseLanguage(language));
}

/** Every language at least one model knows, by name. */
export function allLanguages(models: ModelInfo[]): { value: string; label: string }[] {
  const codes = new Set(models.flatMap((m) => m.languages));
  return [...codes].map((value) => ({ value, label: languageName(value) })).sort((a, b) => a.label.localeCompare(b.label));
}

/** The language of the computer, if some model knows it. */
export function systemLanguage(models: ModelInfo[], preferred: readonly string[] = navigator.languages ?? [navigator.language]): string | null {
  const codes = new Set(models.flatMap((m) => m.languages.map(baseLanguage)));
  for (const p of preferred) if (codes.has(baseLanguage(p))) return baseLanguage(p);
  return null;
}

/** The model to offer for a language: the recommended one, or whichever already here or listed knows it. */
export function modelFor(models: ModelInfo[], language: string): ModelInfo | null {
  const able = models.filter((m) => knows(m, language));
  return able.find((m) => m.recommended) ?? able.find((m) => m.state === "ready") ?? able[0] ?? null;
}

/** The model in use cannot do the chosen language. Says which one can. */
export function mismatch(models: ModelInfo[] | null, language: string): { active: ModelInfo; better: ModelInfo | null } | null {
  const active = models?.find((m) => m.active && m.state === "ready");
  if (!models || !active || knows(active, language)) return null;
  // One that is already on disk beats a download.
  const ready = models.find((m) => m.state === "ready" && knows(m, language));
  return { active, better: ready ?? modelFor(models, language) };
}
