import type { CopiedReason, NoticeAction, Platform } from "../lib/types";
import { plural } from "../lib/format";
import type { Shown } from "./presenter";

const paste = (platform: Platform) => (platform === "macos" ? "⌘V" : "Ctrl+V");

/**
 * Why the text is on the clipboard and not where the cursor was. One short line each. It is `empty`
 * when only "press enter" was said and there was nowhere to press it: then there is nothing to paste.
 */
export function copiedLine(reason: CopiedReason, platform: Platform, empty = false): string {
  const how = empty ? "" : ` Paste it with ${paste(platform)}.`;
  const lines: Record<CopiedReason, string> = {
    noTextField: `No text box was selected.${how}`,
    insertFailed: `This app did not take the text.${how}`,
    passwordField: "That is a password box, so nothing was written or kept.",
    elevatedWindow: "That window runs as administrator, so Uttered cannot type in it.",
    focusChanged: "You moved to another window, so nothing there was changed.",
    selectionChanged: "The selected text changed, so it was left alone.",
    micLost: "The microphone was unplugged. This is what it heard.",
    noPasteTool: "Install wtype or ydotool so Uttered can type for you.",
  };
  return lines[reason] ?? lines.insertFailed;
}

export const ACTIONS: Record<NoticeAction, { label: string; page: string | null }> = {
  openSettings: { label: "Settings", page: "settings/microphone" },
  openPolish: { label: "AI settings", page: "settings/polish" },
  openModels: { label: "Models", page: "settings/models" },
  openPermissions: { label: "Show me", page: "settings/microphone" },
  openMeetings: { label: "Settings", page: "settings/meetings" },
  retry: { label: "Try again", page: null },
};

/** What a screen reader says for each state. */
export function spoken(state: Shown, platform: Platform): string {
  switch (state.kind) {
    case "idle":
      return "";
    case "arming":
      return state.slow ? "Starting" : "";
    case "listening":
      return state.warnLimit ? "One minute left" : state.mode === "command" ? "Listening for a command" : "Listening";
    case "transcribing":
      return "Writing";
    case "polishing":
      return "Polishing";
    case "inserted":
      return `${plural(state.words, "word")} written`;
    case "copied":
      return copiedLine(state.reason, platform, !state.text);
    case "cancelled":
      return "Cancelled";
    case "notice":
      return state.message;
  }
}
