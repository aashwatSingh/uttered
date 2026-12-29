import type { Permissions } from "../lib/types";

export const ALL_STEPS = ["welcome", "microphone", "accessibility", "model", "shortcut", "try", "done"] as const;
export type Step = (typeof ALL_STEPS)[number];

const KEY = "uttered.setup";

/** Only macOS has to be asked before an app may type. */
export function stepsFor(permissions: Permissions): Step[] {
  return ALL_STEPS.filter((s) => s !== "accessibility" || permissions.accessibility !== "notNeeded");
}

export function savedStep(steps: Step[]): Step {
  try {
    const saved = localStorage.getItem(KEY) as Step | null;
    if (saved && steps.includes(saved)) return saved;
  } catch {
    // Start from the beginning.
  }
  return "welcome";
}

export function saveStep(step: Step | null): void {
  try {
    if (step) localStorage.setItem(KEY, step);
    else localStorage.removeItem(KEY);
  } catch {
    // Not being able to resume is no reason to stop.
  }
}
