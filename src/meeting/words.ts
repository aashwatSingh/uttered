// Every sentence a meeting can say about itself, in one place.
import { clock, clockTime, dayHeading, hoursAndMinutes, plural, spokenDuration } from "../lib/format";
import type { Line, MarkKind, Meeting, MeetingEnd, MeetingWarning, Side } from "../lib/types";

export const SIDES: Record<Side, string> = { you: "You", them: "Them" };

/** For the chat of the call. */
export const NOTICE = "I am recording this call on my own computer to take notes. Nothing is uploaded. Tell me if you would rather not be recorded.";

interface Say {
  /** In the note, where there is room. */
  note: string;
  /** In the bar. Null if it can wait until the person looks at the note. */
  bar: string | null;
  /** The bar asks, and the recording ends by itself if nobody answers. */
  question?: string;
}

export const WARNINGS: Record<MeetingWarning, Say> = {
  youSilent: {
    note: "No sound at all comes from your microphone. Check that it is plugged in and not switched off.",
    bar: "No sound comes from your microphone. Check that it is on.",
  },
  themSilent: {
    note: "No sound at all comes from the other side. Check that the call plays through this computer.",
    bar: "No sound comes from the other side. Check that the call plays here.",
  },
  youLost: {
    note: "The microphone is gone, so your side is not recorded. Plug it in again, or pick another one in Settings.",
    bar: "The microphone is gone. Your side is not recorded.",
  },
  themLost: {
    note: "The loudspeaker or headphones are gone, so the other side is not recorded. Connect them again.",
    bar: "The headphones are gone. The other side is not recorded.",
  },
  diskLow: {
    note: "Less than 30 minutes of recording fit on this disk. The recording stops when it is full.",
    bar: "The disk has room for less than 30 minutes.",
  },
  nobodyTalking: { question: "Still recording?", note: "Nobody has spoken for 10 minutes.", bar: "Nobody has spoken for 10 minutes." },
  callOver: { question: "Call over?", note: "Your call seems to have ended.", bar: "Your call seems to have ended." },
  nearLimit: { note: "This is almost the longest recording allowed.", bar: "Almost the longest recording allowed." },
  behind: { note: "The words are a few minutes behind. Nothing is lost, and they will catch up.", bar: null },
};

/** Why it ended, if that was not the person's own doing. */
export const ENDS: Record<MeetingEnd, string | null> = {
  stopped: null,
  limit: "The recording stopped at the longest recording allowed. You can change that in Settings.",
  quiet: "The recording stopped because nobody spoke for 15 minutes.",
  callOver: "The recording stopped because the call had ended.",
  asleep: "The recording stopped when the computer went to sleep.",
  diskFull: "The recording stopped because the disk was full. Everything up to then is here.",
  cutOff: "Uttered was closed during this recording. Everything up to then is here.",
};

const MARKS: Record<MarkKind, (long: string) => string> = {
  paused: () => "Paused here",
  dictated: () => "You dictated something here. It is not part of the meeting.",
  asleep: (long) => `The computer was asleep${long}`,
  device: (long) => `A device changed, and nothing was recorded${long}`,
};

export function markText(line: Line): string {
  const ms = line.endMs - line.startMs;
  return MARKS[line.text as MarkKind]?.(ms >= 1000 ? ` for ${spokenDuration(ms)}` : "") ?? line.text;
}

/** "The other side was not recorded from 3:10 to 6:52." */
export function missingText(m: Meeting): string[] {
  return m.missing.map(({ side, fromMs, toMs, unwritten }) => {
    const who = side === "you" ? "Your side" : "The other side";
    const all = fromMs <= 1000 && toMs >= m.durationMs - 1000;
    return `${who} was ${unwritten ? "recorded but not written down" : "not recorded"}${all ? "" : ` from ${clockTime(fromMs)} to ${clockTime(toMs)}`}.`;
  });
}

const dayOf = (at: number) => new Date(at).toLocaleDateString("en-US", { weekday: "long", month: "long", day: "numeric" });

/** What a transcript that was not finished lacks, and how long that can still be put right. */
export function unfinishedText(m: Meeting, words: boolean): { what: string; until: string } {
  const from = m.unwrittenFromMs ?? 0;
  return {
    what: words ? `The rest of the transcript is missing. The recording is only written down up to ${clockTime(from)}.` : "The transcript is missing.",
    until: !m.hasAudio ? "" : m.audioUntil ? `The sound is kept until ${dayOf(m.audioUntil)}.` : "The sound is kept.",
  };
}

export const lengthOf = (ms: number): string => (ms < 60_000 ? "under a minute" : hoursAndMinutes(ms / 60_000));

/** "Yesterday, 10:02 AM, 42 min" */
export const factsOf = (m: Meeting): string => `${dayHeading(m.startedAt)}, ${clock(m.startedAt)}${m.durationMs ? `, ${lengthOf(m.durationMs)}` : ""}`;

/** For the list of notes: how long it was, or how far it is. */
export function stageOf(m: Meeting): string {
  switch (m.status) {
    case "recording":
      return "recording";
    case "transcribing":
      return "last words";
    case "waiting":
    case "writing":
      return "writing";
    default:
      return lengthOf(m.durationMs);
  }
}

export const hiddenText = (n: number): string => `${plural(n, "line")} hidden, heard from the loudspeakers.`;
