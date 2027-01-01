import { useCallback, useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { api, errorMessage } from "../lib/api";
import { useApp } from "../lib/store";
import { toast } from "../lib/toast";
import type { Meeting } from "../lib/types";
import { useWay } from "../ui/Glide";
import { writeMeeting } from "./actions";
import { meetingSettings, useLines, useMeeting, useMeetingState, type Lines } from "./data";
import { useWriters, writerInUse } from "./Writers";

export const PARTS = [
  { value: "summary", label: "Summary" },
  { value: "notes", label: "My notes" },
  { value: "transcript", label: "Transcript" },
] as const;
export type Part = (typeof PARTS)[number]["value"];

export const isWorking = (m: Meeting) => m.status === "transcribing" || m.status === "waiting" || m.status === "writing";
/** Speech recognition failed before the end, so there is more in the sound than in the transcript. */
export const isUnfinished = (m: Meeting) => m.status === "failed" && m.unwrittenFromMs !== null && m.unwrittenFromMs !== undefined;
/** Some of it was never written down, and cannot be any more. */
export const hasLostWords = (m: Meeting) => m.missing.some((x) => x.unwritten);
export const anyWords = (said: Lines) => Boolean(said.lines?.some((l) => l.side !== "mark" && !l.echo));

export interface NoteMeeting {
  /** This note has a meeting. */
  any: boolean;
  /** All of it, once it has been read. */
  now: Meeting | null | undefined;
  said: Lines;
  /** `able`: a model is there to write with. `never`: this computer cannot run any. `little`: too little was said the last time. */
  writing: ReturnType<typeof useWriters> & { able: boolean | null; never: boolean; little: boolean; stop: () => void };
  /** The part that is open. Null for the moment it takes to read the meeting. */
  part: Part | null;
  way: number;
  choose: (part: Part) => void;
  /** Lines that a line of the summary came from. */
  marked: ReadonlySet<number> | null;
  open: (from: number[]) => void;
  set: (meeting: Meeting) => void;
}

/** The meeting behind a note, and which part of the note is open. Never touches what the person typed. */
export function useNoteMeeting(noteId: string, listed: Meeting | undefined, recording: boolean, typing: RefObject<HTMLTextAreaElement | null>): NoteMeeting {
  const { settings } = useApp();
  const finishing = useMeetingState((s) => s.kind === "finishing" && Boolean(noteId) && s.noteId === noteId);
  const any = Boolean(noteId) && (recording || finishing || Boolean(listed));
  const { meeting: now, set } = useMeeting(any ? noteId : "");
  const said = useLines(any ? noteId : "");
  const writers = useWriters();
  const able = writers.writers ? Boolean(writerInUse(writers.writers, meetingSettings(settings))) : null;

  const [part, setPart] = useState<Part | null>(null);
  const [marked, setMarked] = useState<ReadonlySet<number> | null>(null);
  const choose = useCallback((next: Part) => {
    setMarked(null);
    setPart(next);
  }, []);
  const open = useCallback((from: number[]) => {
    setMarked(new Set(from));
    setPart("transcript");
  }, []);

  const before = useRef(recording);
  useLayoutEffect(() => {
    const stopped = before.current && !recording;
    before.current = recording;
    // It was stopped just now. Whoever is still typing goes on typing.
    if (stopped) choose(document.activeElement === typing.current ? "notes" : able === false ? "transcript" : "summary");
    // An older one opens at the best part it has.
    else if (!recording && part === null && now) setPart(now.written || (now.status === "failed" && !isUnfinished(now)) || isWorking(now) ? "summary" : "transcript");
  }, [recording, part, now, able, choose, typing]);

  // The summary came while another part is open. Say so, and leave the person where they are.
  const last = useRef<Meeting>(undefined);
  const stopped = useRef(false);
  const [little, setLittle] = useState(false);
  const stop = useCallback(() => {
    stopped.current = true;
    api.cancelWriting(noteId).catch((error) => toast({ text: errorMessage(error), tone: "problem" }));
  }, [noteId]);
  useEffect(() => {
    const old = last.current;
    last.current = now ?? undefined;
    if (!old || !now || old.noteId !== now.noteId || !isWorking(old) || isWorking(now)) return;
    // It tried and wrote nothing, and nobody stopped it.
    setLittle((old.status === "writing" || old.status === "waiting") && now.status === "ready" && !now.written && !stopped.current);
    stopped.current = false;
    if (isUnfinished(now)) {
      if (part !== "transcript") toast({ text: "The transcript could not be finished.", tone: "problem", action: { label: "Show", run: () => choose("transcript") } });
      return;
    }
    if (part === "summary") return;
    if (now.status === "failed") toast({ text: "The summary was not written.", tone: "problem", action: { label: "Show", run: () => choose("summary") } });
    else if (now.written) toast({ text: "The summary is ready.", action: { label: "Show", run: () => choose("summary") } });
  }, [now, part, choose]);

  // The model this note was waiting for is here.
  const couldWrite = useRef(able);
  const words = anyWords(said);
  useEffect(() => {
    const was = couldWrite.current;
    couldWrite.current = able;
    if (was !== false || !able || !now || now.written || now.status !== "ready" || !words) return;
    void writeMeeting(noteId);
  }, [able, now, words, noteId]);

  const way = useWay(part, PARTS.findIndex((p) => p.value === part));
  return { any, now, said, writing: { ...writers, able, never: writers.writers?.length === 0, little, stop }, part, way, choose, marked, open, set };
}
