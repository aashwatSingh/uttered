import type { DeepPartial } from "./types";

/** Lays a partial change over a full object without touching the original. */
export function overlay<T>(base: T, patch: DeepPartial<T>): T {
  if (patch === null || typeof patch !== "object" || Array.isArray(patch) || base === null || typeof base !== "object") return patch as T;
  const out = { ...base } as Record<string, unknown>;
  for (const [key, value] of Object.entries(patch as object)) {
    if (value !== undefined) out[key] = overlay(out[key], value as never);
  }
  return out as T;
}
