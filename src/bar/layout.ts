import type { Shown } from "./presenter";

export interface Size {
  w: number;
  h: number;
}

/** Room around the pill inside its window, for the hairline ring and its shadow. */
export const MARGIN = 6;
export const STAGE: Size = { w: 520, h: 320 };
export const REST: Size = { w: 44, h: 10 };
export const LINE: Size = { w: 150, h: 30 };
const HEIGHT = 40;
const BUTTON = 28;
const CHAR = 7.8; // one Plex Mono character at 13px

export interface SessionLook {
  size: Size;
  /** Offsets of each piece from the middle of the pill, and whether it is there at all. */
  cancel: { x: number; on: boolean };
  line: { x: number; on: boolean };
  /** The word that stands in for the line and the clock while a slow microphone opens. */
  starting: { x: number; on: boolean };
  tag: { x: number; on: boolean };
  side: { x: number; on: boolean; w: number };
  finish: { x: number; on: boolean };
}

export type Live = Extract<Shown, { kind: "arming" | "listening" | "transcribing" | "polishing" }>;
export const isLive = (s: Shown): s is Live => s.kind === "arming" || s.kind === "listening" || s.kind === "transcribing" || s.kind === "polishing";

/** Lays the pieces of a session out by arithmetic, so a change of state never measures the page. */
export function sessionLook(state: Live, clock: string): SessionLook {
  const listening = state.kind === "listening" || state.kind === "arming";
  const slow = state.kind === "arming" && Boolean(state.slow);
  const free = state.mode === "handsFree";
  const cancel = !listening || free;
  const finish = listening && free;
  const tag = state.mode === "command" && listening;
  const sideText = listening ? (free ? clock : "") : state.kind === "transcribing" ? "Writing" : "Polishing";
  const sideWidth = sideText ? Math.ceil(sideText.length * CHAR) : 0;
  const tagWidth = tag ? Math.ceil("Command".length * CHAR) : 0;

  const pieces: { key: "cancel" | "tag" | "line" | "side" | "finish"; w: number }[] = [];
  if (cancel) pieces.push({ key: "cancel", w: BUTTON });
  if (tag) pieces.push({ key: "tag", w: tagWidth });
  pieces.push({ key: "line", w: LINE.w });
  if (sideWidth) pieces.push({ key: "side", w: sideWidth });
  if (finish) pieces.push({ key: "finish", w: BUTTON });

  const gap = 9;
  const left = cancel ? 6 : 16;
  const right = finish ? 6 : 16;
  const width = left + right + pieces.reduce((sum, p) => sum + p.w, 0) + gap * (pieces.length - 1);
  const x = new Map<string, number>();
  let at = left - width / 2;
  for (const p of pieces) {
    x.set(p.key, at + p.w / 2);
    at += p.w + gap;
  }
  const lineX = x.get("line")!;
  const edge = lineX + LINE.w / 2;
  const sideX = x.get("side") ?? edge;
  return {
    size: { w: Math.round(width), h: HEIGHT },
    cancel: { x: x.get("cancel") ?? lineX - LINE.w / 2, on: cancel },
    tag: { x: x.get("tag") ?? lineX - LINE.w / 2, on: tag },
    line: { x: lineX, on: !slow },
    // In the middle of the room the line and the clock will take, so the pill keeps its size.
    starting: { x: (lineX - LINE.w / 2 + sideX + sideWidth / 2) / 2, on: slow },
    side: { x: sideX, on: sideWidth > 0 && !slow, w: sideWidth },
    finish: { x: x.get("finish") ?? edge, on: finish },
  };
}

/** The window for a session keeps one size from start to finish, so it is not resized mid-sentence. */
export const SESSION_WINDOW: Size = { w: 340, h: HEIGHT + MARGIN * 2 };

export const windowFor = (pill: Size): Size => ({ w: Math.ceil(pill.w) + MARGIN * 2, h: Math.ceil(pill.h) + MARGIN * 2 });

/**
 * The part of the stage the pill covers, as a clip-path that can glide from any size to any other.
 * `grow` makes it a little larger, for the ring. `bleed` is how far the clipped layer reaches past the stage.
 */
export function clip(size: Size, top: boolean, grow = 0, bleed = 0): string {
  const x = bleed + (STAGE.w - size.w) / 2 - grow;
  const near = bleed - grow;
  const far = bleed + STAGE.h - size.h - grow;
  const radius = Math.min(size.h / 2, 20) + grow;
  return top ? `inset(${near}px ${x}px ${far}px ${x}px round ${radius}px)` : `inset(${far}px ${x}px ${near}px ${x}px round ${radius}px)`;
}

const LIMIT = 20 * 60_000;

/** Time gone by, or time left once the end is near. */
export function clockText(startedAt: number, warn: boolean, now: number): string {
  const gone = Math.max(0, now - startedAt);
  const show = warn ? Math.max(0, LIMIT - gone) : gone;
  const total = warn ? Math.ceil(show / 1000) : Math.floor(show / 1000);
  const text = `${Math.floor(total / 60)}:${String(total % 60).padStart(2, "0")}`;
  return warn ? `${text} left` : text;
}

/** Between the pill for dictation and the one for a meeting. */
const BETWEEN = 6;

/**
 * The mark of a meeting beside the pill for dictation, in the middle of the window together. Gives
 * where each one goes, from the middle, and the window that fits around what is shown and no more.
 * A hidden pill waits at the side of the mark, so it grows out of there and is never under it.
 */
export function together(main: Size, mark: Size, hidden: boolean): { main: number; mark: number; window: Size } {
  const markAt = hidden ? 0 : (main.w + BETWEEN) / 2;
  return {
    main: markAt - mark.w / 2 - BETWEEN - main.w / 2,
    mark: markAt,
    window: windowFor(hidden ? mark : { w: main.w + BETWEEN + mark.w, h: Math.max(main.h, mark.h) }),
  };
}
