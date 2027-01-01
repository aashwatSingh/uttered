import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { api, errorMessage } from "../lib/api";
import { clockTime } from "../lib/format";
import { useResource } from "../lib/store";
import type { Line, Meeting, MeetingSettings, MeetingState, Settings } from "../lib/types";

/** Settings written by an older version have no part for meetings yet. */
export const meetingSettings = (settings: Settings | null): MeetingSettings => settings?.meetings ?? { told: false, keepAudioDays: 0, maxHours: 2, writer: "auto" };

// What is being recorded. One copy for the whole window, because several parts of it show the same clock.
let current: MeetingState = { kind: "idle" };
let heardAt = 0;
let listening = false;
const watchers = new Set<() => void>();

function hear(state: MeetingState) {
  current = state;
  heardAt = performance.now();
  watchers.forEach((fn) => fn());
}

function listen() {
  if (listening) return;
  listening = true;
  let heard = false;
  api.on("meeting", (state) => {
    heard = true;
    hear(state);
  });
  // Anything that happened before this window was listening.
  api.getMeetingState().then(
    (state) => !heard && hear(state),
    () => undefined,
  );
}

const subscribe = (fn: () => void) => {
  listen();
  watchers.add(fn);
  return () => void watchers.delete(fn);
};

/** One fact about the recording. The part that asks is only drawn again when that fact changes, not every second. */
export function useMeetingState<T>(pick: (state: MeetingState) => T): T {
  return useSyncExternalStore(subscribe, () => pick(current));
}
const whole = (state: MeetingState) => state;
export const useWholeMeetingState = () => useMeetingState(whole);

/** The note that is being recorded into, while its microphone is on or about to be. */
export const liveNote = (s: MeetingState): string | null => (s.kind === "starting" || s.kind === "recording" ? s.noteId : null);

export function recordedNow(): number {
  if (current.kind !== "recording") return 0;
  return current.recordedMs + (current.paused ? 0 : performance.now() - heardAt);
}

/** The time on the clock of the recording. It is told once a second, and runs on by itself in between. */
export function useRecordedClock(): string {
  const running = useMeetingState((s) => s.kind === "recording");
  const [text, setText] = useState(() => clockTime(recordedNow()));
  useEffect(() => {
    const tick = () => setText(clockTime(recordedNow()));
    tick();
    if (!running) return;
    const timer = setInterval(tick, 200);
    return () => clearInterval(timer);
  }, [running]);
  return text;
}

/** How long until something happens, as a clock. Empty without a time. */
export function useTimeLeft(endsAt: number | null): string {
  const left = (at: number | null) => (at === null ? "" : clockTime(Math.max(0, at - Date.now())));
  const [text, setText] = useState(() => left(endsAt));
  useEffect(() => {
    setText(left(endsAt));
    if (endsAt === null) return;
    const timer = setInterval(() => setText(left(endsAt)), 250);
    return () => clearInterval(timer);
  }, [endsAt]);
  return text;
}

export const useMeetings = () => useResource("meetings", api.listMeetings, "meetingsChanged");

/** One meeting with its summary. `undefined` until it has been read. */
export function useMeeting(noteId: string): { meeting: Meeting | null | undefined; set: (meeting: Meeting) => void } {
  const [found, setFound] = useState<{ id: string; meeting: Meeting | null }>();
  const turn = useRef(0);
  useEffect(() => {
    if (!noteId) return;
    const read = () => {
      const mine = ++turn.current;
      api.getMeeting(noteId).then(
        (meeting) => mine === turn.current && setFound({ id: noteId, meeting }),
        (error) => console.warn("This meeting could not be read", errorMessage(error)),
      );
    };
    read();
    const off = api.on("meetingsChanged", read);
    return () => {
      turn.current++;
      off();
    };
  }, [noteId]);
  const set = useCallback((meeting: Meeting) => {
    turn.current++;
    setFound({ id: meeting.noteId, meeting });
  }, []);
  return { meeting: !noteId ? null : found?.id === noteId ? found.meeting : undefined, set };
}

/** On screen lines go by when they were said. A short one can be ready before a long one that began earlier. */
export const byTime = (a: Line, b: Line) => a.startMs - b.startMs || a.n - b.n;

/**
 * The lines of one meeting. Only what is new is asked for, one question at a time, so answers
 * cannot overtake each other. After a deletion, everything behind it is read again.
 */
export class LineFeed {
  lines: readonly Line[] | null = null;
  error: string | null = null;
  private last = 0;
  private want: number | null = null;
  private running = false;
  private over = false;

  constructor(
    private readonly load: (after: number) => Promise<Line[]>,
    private readonly onChange: () => void,
  ) {}

  /** Everything after this line may be new, changed or gone. */
  ask(after: number) {
    this.want = Math.min(this.want ?? Infinity, after, this.last);
    void this.run();
  }

  stop() {
    this.over = true;
  }

  private async run() {
    if (this.running) return;
    this.running = true;
    while (this.want !== null && !this.over) {
      const after = this.want;
      this.want = null;
      try {
        const fresh = await this.load(after);
        if (this.over) break;
        this.lines = [...(this.lines ?? []).filter((l) => l.n <= after), ...fresh].sort(byTime);
        this.last = this.lines.reduce((top, l) => Math.max(top, l.n), 0);
        this.error = null;
      } catch (reason) {
        // Ask for the same again the next time.
        this.want = Math.min(this.want ?? Infinity, after);
        this.error = errorMessage(reason);
        this.onChange();
        break;
      }
      this.onChange();
    }
    this.running = false;
  }
}

export interface Lines {
  lines: readonly Line[] | null;
  error: string | null;
  reload: () => void;
}

export function useLines(noteId: string): Lines {
  const [seen, setSeen] = useState<Omit<Lines, "reload"> & { id: string }>({ id: noteId, lines: null, error: null });
  const feed = useRef<LineFeed>(undefined);
  useEffect(() => {
    if (!noteId) return;
    const mine = new LineFeed(
      (after) => api.getMeetingLines(noteId, after),
      () => setSeen({ id: noteId, lines: mine.lines, error: mine.error }),
    );
    feed.current = mine;
    mine.ask(0);
    const off = api.on("meetingLines", (news) => news.noteId === noteId && mine.ask(news.after));
    return () => {
      off();
      mine.stop();
    };
  }, [noteId]);
  const reload = useCallback(() => feed.current?.ask(0), []);
  const here = seen.id === noteId;
  return { lines: here ? seen.lines : null, error: here ? seen.error : null, reload };
}
