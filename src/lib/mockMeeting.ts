// A pretend meeting for the browser preview. Everyone and everything named here is made up.
import type { AppError, EventName, Events, Line, MarkKind, Meeting, MeetingEnd, MeetingPart, MeetingSettings, MeetingState, MeetingWarning, Recording, SessionState, Side, Writer, Written } from "./types";

const MINUTE = 60_000;
const DAY = 86_400_000;

const SCRIPT: [Side, string][] = [
  ["them", "Hi, can you hear me all right?"],
  ["you", "Yes, loud and clear. Thanks for making the time."],
  ["them", "No problem. Shall we go through the open day first, and then the map?"],
  ["you", "Yes. The open day is the one with the deadline."],
  ["them", "Right. So the harbour office wrote back. They are fine with Saturday the sixteenth, but not the ninth, because the ferry is being serviced that week."],
  ["you", "That settles it then. Saturday the sixteenth."],
  ["them", "Good. I will tell the crew today so nobody books anything else."],
  ["you", "What about the tide? Last year the lower path was under water by three."],
  ["them", "High tide is at ten past four. So if we close the lower path at half past two we have plenty of room."],
  ["you", "Let's do that. The lower path closes at half past two, and we put someone at the gate."],
  ["them", "Anneliese said she would do the gate again."],
  ["you", "She was good at it. Can you ask her to bring the radio this time?"],
  ["them", "I will ask her."],
  ["them", "Then the budget. We have eleven hundred left, and the tent alone is six hundred and forty."],
  ["you", "Do we need the big one?"],
  ["them", "Not if the forecast holds. The small one is two hundred and ninety, but it seats thirty."],
  ["you", "Thirty is enough if we give the talk twice."],
  ["them", "Twice is better anyway. People came late last year and missed it."],
  ["you", "Then take the small tent, and two talks, at eleven and at one."],
  ["them", "Done. I will book it this afternoon."],
  ["them", "Do you want me to order the food as well, or is that still with you?"],
  ["you", "Still with me. I will call the bakery before Thursday."],
  ["them", "They asked how many people. I said between eighty and a hundred and twenty."],
  ["you", "Say a hundred. We can give the rest to the crew."],
  ["them", "Okay. Now the map."],
  ["you", "I printed the draft. The colours look good, but the names on the north side are too small to read."],
  ["them", "I thought so too. I can go up two sizes if we drop the contour lines."],
  ["you", "Nobody will miss the contour lines."],
  ["them", "Then they are gone. Do you want the old footpath on it? It is closed until spring."],
  ["you", "Leave it off. If it is on the map, somebody will walk it."],
  ["them", "True."],
  ["you", "When does the printer need it?"],
  ["them", "By the end of Tuesday, or we lose the slot and it costs the express price."],
  ["you", "Then send me the new version on Monday, and I will read it the same evening."],
  ["them", "Monday at noon. I will put a note on the things that changed."],
  ["you", "How many copies are we doing?"],
  ["them", "I have five hundred in the quote. A thousand is only forty more."],
  ["you", "Hm. I do not know how many we still have in the shed."],
  ["them", "Nor do I. Somebody should count them before we decide."],
  ["you", "Let's leave it open until then."],
  ["them", "Fine by me. One more thing. The school asked whether they could bring a class on the Friday."],
  ["you", "The day before? We will be setting up."],
  ["them", "That is what I said, but they only want an hour, in the morning."],
  ["you", "I would like to say yes. Is anyone free to walk them round?"],
  ["them", "I do not know yet. I can ask the crew."],
  ["you", "Ask, and we decide on Monday."],
  ["them", "All right."],
  ["them", "And the sign at the car park is still broken. People drove past it all summer."],
  ["you", "I have the new one in the van. I will put it up this weekend."],
  ["them", "Lovely. That is everything on my list."],
  ["you", "Mine too. So the sixteenth, the small tent, two talks, and the map on Monday."],
  ["them", "That is it. I will write to the harbour office."],
  ["you", "Thanks. Talk to you on Monday."],
  ["them", "Bye."],
];

const WRITTEN: Written = {
  summary: [
    "The open day is on Saturday the sixteenth, with the small tent and two talks. The map goes to the printer by the end of Tuesday.",
    "How many maps to print is still open, and so is whether a school class can come the day before.",
  ],
  decisions: [
    { text: "The open day is on Saturday the sixteenth.", owner: null, due: null, from: [5, 6] },
    { text: "The lower path closes at half past two, with someone at the gate.", owner: null, due: null, from: [9, 10] },
    { text: "Take the small tent and give the talk twice, at eleven and at one.", owner: null, due: null, from: [16, 17, 19] },
    { text: "The map loses its contour lines and the closed footpath.", owner: null, due: null, from: [27, 28, 29, 30] },
  ],
  actions: [
    { text: "Call the bakery and order for a hundred people", owner: "You", due: "before Thursday", from: [22, 24] },
    { text: "Put up the new sign at the car park", owner: "You", due: "this weekend", from: [49] },
    { text: "Book the small tent", owner: "Them", due: "this afternoon", from: [19, 20] },
    { text: "Ask Anneliese to do the gate and to bring the radio", owner: "Them", due: null, from: [11, 12, 13] },
    { text: "Send the new version of the map", owner: "Them", due: "Monday at noon", from: [34, 35] },
    { text: "Count the maps that are left in the shed", owner: null, due: null, from: [38, 39] },
  ],
  questions: [
    { text: "Print five hundred maps, or a thousand?", owner: null, due: null, from: [37, 38, 40] },
    { text: "Can a school class come on the Friday morning?", owner: null, due: null, from: [41, 42, 43, 44, 45, 46] },
  ],
};

export const MEETING_FLAGS = [
  "meeting", // one is being recorded when the page opens
  "longMeeting", // with 2,000 lines so far
  "meetingStates", // one note for each way a meeting can end
  "told", // the person has read that the others must be told
  "echo", // the microphone hears the loudspeakers
  "onlyWhisper", // the speech model in use cannot do meetings
  "noWriter", // no model to write the summary
  "cannotWrite", // and no way to run one
  "tooLittle", // it finds nothing to write
  "writeFails", // it stops half way
  "wordsFail", // the speech model stops before everything is written down
  "settingsLost", // nobody knows any more how long sound is to be kept
  "nobodySpoke", // a meeting with no words
  "noSpace", // recording cannot start
  "noSound",
  "warn.youSilent",
  "warn.themSilent",
  "warn.youLost",
  "warn.themLost",
  "warn.diskLow",
  "warn.nobodyTalking",
  "warn.callOver",
  "warn.nearLimit",
  "warn.behind",
] as const;

interface Kept extends Meeting {
  lines: Line[];
}

/** What the pretend meeting needs from the rest of the pretend backend. */
export interface Host {
  has(flag: string): boolean;
  emit<E extends EventName>(event: E, payload: Events[E]): void;
  settings(): MeetingSettings;
  modelReady(): boolean;
  addNote(id: string, title: string, body: string, updatedAt: number): void;
  noteText(id: string): { title: string; body: string; pinned: boolean } | null;
  removeNote(id: string): void;
  copy(text: string): Promise<void>;
}

const fail = (code: string, message: string): AppError => ({ code, message });

/** The script with times, over and over if there have to be more lines. */
function script(count: number, slow = 1): Line[] {
  let at = 1800;
  return Array.from({ length: count }, (_, i) => {
    const [side, text] = SCRIPT[i % SCRIPT.length]!;
    const ms = Math.max(700, text.split(" ").length * 330);
    const startMs = at;
    at += (ms + 500 + ((i * 377) % 900)) * slow;
    return { n: i + 1, side, startMs: Math.round(startMs), endMs: Math.round(startMs + ms), text, echo: false };
  });
}

/** Some of what they said, heard a second time by the microphone. */
function withEchoes(lines: Line[]): Line[] {
  let n = lines.length;
  const heard = lines.filter((l) => l.side === "them" && l.n % 3 === 0).map((l) => ({ ...l, n: ++n, side: "you" as const, startMs: l.startMs + 140, endMs: l.endMs + 140, echo: true }));
  return [...lines, ...heard];
}

const stamp = (ms: number) => `${Math.floor(ms / MINUTE)}:${String(Math.floor(ms / 1000) % 60).padStart(2, "0")}`;
const NAMES: Record<Line["side"], string> = { you: "You", them: "Them", mark: "" };
const byTime = (a: Line, b: Line) => a.startMs - b.startMs || a.n - b.n;

export class MockMeetings {
  /** How much faster than life it goes. For tests. */
  rate = 1;
  private state: MeetingState = { kind: "idle" };
  private kept = new Map<string, Kept>();
  private coming: Line[] = [];
  private clock: ReturnType<typeof setInterval> | undefined;
  private levels: ReturnType<typeof setInterval> | undefined;
  private writing = new Map<string, ReturnType<typeof setInterval>>();
  private writers: Writer[];
  private next = 1;
  private told = 0;
  private dictatedAt: number | null = null;
  private received = new Map<string, number>();
  private downloads = new Map<string, ReturnType<typeof setInterval>>();

  constructor(
    private readonly host: Host,
    now: number,
    empty: boolean,
  ) {
    const there = !this.host.has("noWriter") && !this.host.has("cannotWrite");
    this.writers = [
      { id: "writer-small", name: "Small", description: "Writes the notes in the language of the meeting. Needs about 4 GB of free memory while it writes.", downloadBytes: 1_117_320_736, diskBytes: 1_117_320_736, state: there ? "ready" : "absent", recommended: true },
      { id: "writer-large", name: "Large", description: "Finds more, and needs 16 GB of memory. Takes about twice as long.", downloadBytes: 2_497_280_256, diskBytes: 2_497_280_256, state: "absent", recommended: false },
    ];
    if (!empty) this.add("m1", "Kestrel Bay open day", "Ask about the school.\nWho has the key to the shed?", now - DAY - 3 * 60 * MINUTE, { written: there ? WRITTEN : null });
    if (this.host.has("meetingStates")) {
      const day = now - 2 * DAY;
      const speakers = withEchoes(script(SCRIPT.length, 7));
      this.add("m2", "Call with the printers", "", day, { written: WRITTEN, ended: "cutOff", missing: [{ side: "them", fromMs: 190_000, toMs: 412_000, unwritten: false }], speakers: true }, speakers);
      this.add("m3", "Crew call", "", day - DAY, { status: "failed", error: "The writing model ran out of memory. Close some programs and try again.", hasAudio: true });
      this.add("m4", "Meeting, 9:30", "", day - 2 * DAY, { durationMs: 4 * MINUTE }, []);
      const half = script(SCRIPT.length, 7).slice(0, 20);
      const unwrittenFromMs = half.at(-1)!.endMs + 1000;
      this.add("m6", "Site visit", "", day - 4 * DAY, { ...unfinished(unwrittenFromMs, now + 3 * DAY), durationMs: 30 * MINUTE }, half);
      this.add("m7", "Call with the crew", "", day - 4 * DAY, { ...unfinished(0, now + 3 * DAY), durationMs: 12 * MINUTE }, []);
      this.add("m5", "Lease questions", "", day - 3 * DAY, { written: null, hasAudio: true });
    }
    const long = this.host.has("longMeeting");
    if (this.host.has("meeting") || long) this.resumeAt(now, long ? 2000 : 24);
  }

  private add(id: string, title: string, body: string, startedAt: number, more: Partial<Meeting>, lines = script(SCRIPT.length, 7)) {
    const durationMs = more.durationMs ?? Math.max(0, ...lines.map((l) => l.endMs)) + 4000;
    this.host.addNote(id, title, body, startedAt + durationMs);
    this.kept.set(id, { ...blank(id, startedAt), ended: "stopped", autoTitle: title.startsWith("Meeting") ? title : "Meeting", ...more, audioUntil: more.audioUntil ?? (more.hasAudio && !this.host.has("settingsLost") ? Date.now() + 5 * DAY : null), durationMs, writtenBy: more.written ? "writer-small" : null, lines });
  }

  /** A recording that has been running for a while. */
  private resumeAt(now: number, count: number) {
    const all = script(count + 400);
    const speakers = this.host.has("echo");
    const lines = speakers ? withEchoes(all.slice(0, count)) : all.slice(0, count);
    const recordedMs = all[count]!.startMs + 300;
    this.coming = all.slice(count);
    this.next = lines.length + 1;
    this.host.addNote("live", "Kestrel Bay, second call", "Small tent is enough?\nAsk how many maps are left.", now);
    this.kept.set("live", { ...blank("live", now - recordedMs), status: "recording", speakers, lines });
    this.state = { ...running("live", now - recordedMs), recordedMs };
    const warning = MEETING_FLAGS.find((f) => f.startsWith("warn.") && this.host.has(f))?.slice(5) as MeetingWarning | undefined;
    if (warning) this.warn(warning);
    this.run();
  }

  // Recording

  current = (): MeetingState => this.state;

  private set(state: MeetingState) {
    this.state = state;
    this.host.emit("meeting", structuredClone(state));
  }

  private patch(change: Partial<Recording>) {
    if (this.state.kind === "recording") this.set({ ...this.state, ...change });
  }

  start(noteId: string | null): string {
    if (this.state.kind !== "idle" && this.state.kind !== "finishing") throw fail("meetingBusy", "A meeting is being recorded already. Stop that one first.");
    if (!this.host.modelReady()) throw fail("meetingNoModel", "Meetings need one of the Parakeet speech models.");
    if (this.host.has("micMissing")) throw fail("micMissing", "No microphone found. Plug one in and try again.");
    if (this.host.has("micBlocked")) throw fail("micBlocked", "Windows is blocking the microphone. Allow it in privacy settings.");
    if (this.host.has("noSpace")) throw fail("meetingNoSpace", "There is less than 1 GB free on this disk. Make some room and try again.");
    if (this.host.has("noSound")) throw fail("meetingNoSound", "No loudspeaker or headphones are connected, so the other side cannot be recorded. Plug some in and try again.");
    if (noteId && this.kept.has(noteId)) throw fail("meetingBusy", "This note has a meeting already. Record the next one in a new note.");
    const now = Date.now();
    const id = noteId ?? `m${now}`;
    const autoTitle = `Meeting, ${new Date(now).toLocaleString("en-US", { month: "long", day: "numeric", hour: "numeric", minute: "2-digit" })}`;
    if (!noteId) this.host.addNote(id, autoTitle, "", now);
    this.kept.set(id, { ...blank(id, now), autoTitle, status: "recording", lines: [] });
    this.coming = this.host.has("nobodySpoke") ? [] : script(2400);
    this.next = 1;
    this.set({ kind: "starting", noteId: id });
    this.host.emit("meetingsChanged", null);
    setTimeout(() => {
      if (this.state.kind !== "starting" || this.state.noteId !== id) return;
      this.set(running(id, Date.now()));
      this.run();
    }, 350);
    return id;
  }

  private halt() {
    clearInterval(this.clock);
    clearInterval(this.levels);
  }

  private run() {
    this.halt();
    let last = Date.now();
    this.told = last;
    this.clock = setInterval(() => {
      const now = Date.now();
      const s = this.state;
      const gone = (now - last) * this.rate;
      last = now;
      if (s.kind !== "recording") return;
      if (!s.paused) this.hear({ ...s, recordedMs: s.recordedMs + gone }, now);
      else if (now - this.told >= 1000) this.tell(s, now);
    }, 100);
    this.levels = setInterval(() => {
      const s = this.state;
      if (s.kind !== "recording" || s.paused) return;
      const t = Date.now() / 1000;
      const loud = (on: boolean, at: number) => (on ? Math.min(1, 0.5 + 0.5 * Math.abs(Math.sin(t * 5.1 + at)) * (0.7 + 0.3 * Math.sin(t * 13.7 + at))) : 0.05);
      const quiet = (side: Side) => s.warning === `${side}Silent` || s.warning === `${side}Lost`;
      this.host.emit("meetingLevel", { you: s.dictating || quiet("you") ? 0 : loud(s.talking.you, 0), them: quiet("them") ? 0 : loud(s.talking.them, 2) });
    }, 100);
  }

  private tell(s: Recording, now: number) {
    this.told = now;
    this.set(s);
  }

  /** Time has passed: who is talking, and which lines are done. */
  private hear(s: Recording, now: number) {
    while (this.coming[0] && this.coming[0].endMs + 500 <= s.recordedMs) {
      const line = this.coming.shift()!;
      // Now and then one line is ready before another that began earlier.
      const after = this.coming[0];
      if (after && line.n % 23 === 7) {
        this.coming[0] = { ...line, n: line.n + 1, endMs: after.endMs };
        this.arrive(after.side, after.text, after.startMs, after.endMs);
        continue;
      }
      // What is said during a dictation is not part of the meeting.
      if (line.side === "you" && (s.dictating || (this.dictatedAt !== null && line.endMs > this.dictatedAt))) continue;
      this.arrive(line.side, line.text, line.startMs, line.endMs);
    }
    const on = (side: Side) => this.coming.slice(0, 2).some((l) => l.side === side && l.startMs <= s.recordedMs && l.endMs > s.recordedMs);
    const talking = { you: on("you") && !s.dictating, them: on("them") };
    const changed = talking.you !== s.talking.you || talking.them !== s.talking.them;
    if (changed || now - this.told >= 1000) this.tell({ ...s, talking }, now);
    else this.state = s;
  }

  /** For tests too: one more line, now. */
  arrive(side: Line["side"], text: string, startMs?: number, endMs?: number) {
    const s = this.state;
    const k = s.kind === "idle" ? undefined : this.kept.get(s.noteId);
    if (!k) return;
    const at = s.kind === "recording" ? s.recordedMs : k.durationMs;
    k.lines.push({ n: this.next++, side, startMs: Math.round(startMs ?? at), endMs: Math.round(endMs ?? at), text, echo: false });
    this.host.emit("meetingLines", { noteId: k.noteId, after: this.next - 2 });
  }

  private mark(kind: MarkKind, startMs: number, endMs: number) {
    this.arrive("mark", kind, startMs, endMs);
  }

  /** For tests, and for the flags: a question or a warning comes up. */
  warn(warning: MeetingWarning | null) {
    const minutes = { nobodyTalking: 5, callOver: 2, nearLimit: 5 }[warning as string];
    this.patch({ warning, endsAt: minutes ? Date.now() + minutes * MINUTE : null });
  }

  /** A dictation starts or ends. */
  onSession(session: SessionState) {
    const s = this.state;
    if (s.kind !== "recording") return;
    const on = session.kind === "arming" || session.kind === "listening";
    if (on && !s.dictating) {
      this.dictatedAt = s.recordedMs;
      this.patch({ dictating: true, talking: { ...s.talking, you: false } });
    } else if (!on && s.dictating) {
      this.mark("dictated", this.dictatedAt ?? s.recordedMs, s.recordedMs);
      this.coming = this.coming.filter((l) => l.side !== "you" || l.startMs > s.recordedMs);
      this.dictatedAt = null;
      this.patch({ dictating: false });
    }
  }

  pause() {
    if (this.state.kind !== "recording" || this.state.paused) return;
    this.patch({ paused: true, talking: { you: false, them: false } });
    this.host.emit("meetingLevel", { you: 0, them: 0 });
  }

  resume() {
    if (this.state.kind !== "recording" || !this.state.paused) return;
    this.mark("paused", this.state.recordedMs, this.state.recordedMs);
    this.patch({ paused: false });
  }

  keep() {
    this.patch({ warning: null, endsAt: null });
  }

  stop(ended: MeetingEnd = "stopped") {
    const s = this.state;
    if (s.kind !== "recording" && s.kind !== "starting") return;
    const k = this.kept.get(s.noteId)!;
    this.halt();
    Object.assign(k, { durationMs: s.kind === "recording" ? Math.round(s.recordedMs) : 0, status: "transcribing", hasAudio: true, ended });
    this.set({ kind: "finishing", noteId: k.noteId, done: 0, ended });
    this.host.emit("meetingsChanged", null);
    let done = 0;
    const timer = setInterval(() => {
      done += 0.2;
      const mine = this.state.kind === "finishing" && this.state.noteId === k.noteId;
      if (done < 0.99) {
        if (mine) this.set({ kind: "finishing", noteId: k.noteId, done, ended });
        return;
      }
      clearInterval(timer);
      if (mine) this.set({ kind: "idle" });
      if (!this.kept.has(k.noteId)) return;
      if (this.host.has("wordsFail")) {
        const from = Math.max(0, ...k.lines.map((l) => l.endMs));
        Object.assign(k, unfinished(from, Date.now() + 7 * DAY));
        return this.host.emit("meetingsChanged", null);
      }
      k.status = "ready";
      k.hasAudio = this.host.settings().keepAudioDays > 0;
      k.audioUntil = k.hasAudio ? Date.now() + this.host.settings().keepAudioDays * DAY : null;
      if (this.writer() && k.lines.some((l) => l.side !== "mark")) this.write(k.noteId);
      else this.host.emit("meetingsChanged", null);
    }, 300 / this.rate);
  }

  discard(noteId: string) {
    if (this.state.kind !== "idle" && this.state.noteId === noteId) {
      this.halt();
      this.set({ kind: "idle" });
    }
    const auto = this.kept.get(noteId)?.autoTitle;
    this.forget(noteId);
    const note = this.host.noteText(noteId);
    if (note && !note.pinned && !note.body.trim() && ["", auto].includes(note.title)) this.host.removeNote(noteId);
  }

  /** How long sound is kept was chosen. */
  keepSound(days: number) {
    for (const k of this.kept.values()) {
      if (!k.hasAudio || k.unwrittenFromMs !== null) continue;
      k.audioUntil = days ? k.startedAt + k.durationMs + days * DAY : null;
      if (!days || k.audioUntil! < Date.now()) Object.assign(k, { hasAudio: false, audioUntil: null });
    }
  }

  /** Its note was deleted. */
  forget(noteId: string) {
    clearInterval(this.writing.get(noteId));
    this.writing.delete(noteId);
    if (this.kept.delete(noteId)) this.host.emit("meetingsChanged", null);
  }

  // Afterwards

  private of(noteId: string): Kept {
    const k = this.kept.get(noteId);
    if (!k) throw fail("notFound", "That meeting is not here any more.");
    return k;
  }

  list(): Meeting[] {
    return [...this.kept.values()].map(({ lines: _, ...m }) => ({ ...m, written: null }));
  }

  get(noteId: string): Meeting | null {
    const k = this.kept.get(noteId);
    if (!k) return null;
    const { lines: _, ...m } = k;
    return m;
  }

  lines(noteId: string, after: number): Line[] {
    return this.kept.get(noteId)?.lines.filter((l) => l.n > after) ?? [];
  }

  deleteLines(noteId: string, from: number, to: number | null): Meeting {
    const k = this.of(noteId);
    const first = k.lines.find((l) => l.n === from);
    if (!first) return this.get(noteId)!;
    // To the end goes by time, because that is the order on screen.
    const gone = k.lines.filter((l) => (to === null ? l.startMs >= first.startMs : l.n >= from && l.n <= to));
    k.lines = k.lines.filter((l) => !gone.includes(l));
    if (to === null) k.durationMs = first.startMs;
    // What was written may be about what is gone. Only single lines leave the person's own version alone.
    const had = k.written;
    if (to === null || !k.edited) k.written = null;
    else if (had) {
      const left = (items: Written["actions"]) => items.filter((i) => !i.from.length || i.from.some((n) => !gone.some((l) => l.n === n)));
      k.written = { ...had, decisions: left(had.decisions), actions: left(had.actions), questions: left(had.questions) };
    }
    this.host.emit("meetingLines", { noteId, after: Math.min(...gone.map((l) => l.n)) - 1 });
    this.host.emit("meetingsChanged", null);
    if (had && !k.written && this.writer()) this.write(noteId);
    return this.get(noteId)!;
  }

  private writer(): Writer | undefined {
    const there = this.listWriters().filter((w) => w.state === "ready");
    return there.find((w) => w.id === this.host.settings().writer) ?? there.find((w) => w.recommended) ?? there[0];
  }

  write(noteId: string) {
    const k = this.of(noteId);
    if (k.unwrittenFromMs !== null) return this.writeDown(k);
    const by = this.writer();
    if (!by) throw fail("meetingNoWriter", "Download a writing model first.");
    clearInterval(this.writing.get(noteId));
    const busy = () => this.state.kind === "recording" || this.state.kind === "starting";
    Object.assign(k, { status: busy() ? "waiting" : "writing", progress: busy() ? null : 0, error: null });
    this.host.emit("meetingsChanged", null);
    this.writing.set(
      noteId,
      setInterval(() => {
        if (busy()) return;
        k.status = "writing";
        k.progress = (k.progress ?? 0) + 0.1;
        if (this.host.has("writeFails") && k.progress > 0.55) {
          this.end(k, { status: "failed", error: "The writing model ran out of memory. Close some programs and try again." });
        } else if (k.progress >= 0.99 && this.host.has("tooLittle")) {
          this.end(k, { status: "ready" });
        } else if (k.progress >= 0.99) {
          const there = new Set(k.lines.map((l) => l.n));
          const pick = (items: Written["actions"]) => items.filter((i) => i.from.every((n) => there.has(n)));
          const decisions = pick(WRITTEN.decisions);
          this.end(k, {
            status: "ready",
            written: { summary: decisions.length ? WRITTEN.summary.slice(0, there.has(40) ? 2 : 1) : ["A short call about the open day."], decisions, actions: pick(WRITTEN.actions), questions: pick(WRITTEN.questions) },
            writtenBy: by.id,
            edited: false,
          });
        } else this.host.emit("meetingsChanged", null);
      }, 500 / this.rate),
    );
  }

  /** The rest of the words, after that failed. */
  private writeDown(k: Kept) {
    const from = k.unwrittenFromMs!;
    Object.assign(k, { status: "transcribing", error: null, progress: 0.2, unwrittenFromMs: null });
    this.host.emit("meetingsChanged", null);
    setTimeout(() => {
      if (!this.kept.has(k.noteId)) return;
      if (this.host.has("wordsFail")) Object.assign(k, unfinished(from, Date.now() + 7 * DAY));
      else {
        const last = Math.max(0, ...k.lines.map((l) => l.n));
        k.lines.push(...script(SCRIPT.length, 7).filter((l) => l.startMs >= from && l.startMs < k.durationMs).map((l, i) => ({ ...l, n: last + 1 + i })));
        Object.assign(k, { status: "ready", progress: null, hasAudio: false, audioUntil: null });
        this.host.emit("meetingLines", { noteId: k.noteId, after: last });
      }
      this.host.emit("meetingsChanged", null);
      if (k.status === "ready" && this.writer()) this.write(k.noteId);
    }, 1500 / this.rate);
  }

  private end(k: Kept, change: Partial<Meeting>) {
    clearInterval(this.writing.get(k.noteId));
    this.writing.delete(k.noteId);
    Object.assign(k, { progress: null, ...change });
    this.host.emit("meetingsChanged", null);
  }

  cancelWriting(noteId: string) {
    this.end(this.of(noteId), { status: "ready" });
  }

  saveWritten(noteId: string, written: Written): Meeting {
    Object.assign(this.of(noteId), { written: structuredClone(written), edited: true });
    this.host.emit("meetingsChanged", null);
    return this.get(noteId)!;
  }

  deleteAudio(noteId: string): Meeting {
    const k = this.of(noteId);
    Object.assign(k, { hasAudio: false, audioUntil: null });
    if (k.unwrittenFromMs !== null) {
      for (const side of ["you", "them"] as const) k.missing.push({ side, fromMs: k.unwrittenFromMs, toMs: k.durationMs, unwritten: true });
      Object.assign(k, { unwrittenFromMs: null, status: "ready", error: null });
    }
    this.host.emit("meetingsChanged", null);
    return this.get(noteId)!;
  }

  async copy(noteId: string, what: MeetingPart): Promise<void> {
    const k = this.of(noteId);
    const note = this.host.noteText(noteId);
    const out = [`# ${note?.title || "Meeting"}`, ...k.missing.map((m) => `_${NAMES[m.side]}: nothing was ${m.unwritten ? "written down" : "recorded"} from ${stamp(m.fromMs)} to ${stamp(m.toMs)}._`)];
    if (what !== "transcript" && k.written) {
      const list = (title: string, items: Written["actions"]) =>
        items.length ? [`## ${title}\n\n${items.map((i) => `- ${i.text}${i.owner || i.due ? ` (${[i.owner, i.due].filter(Boolean).join(", ")})` : ""}`).join("\n")}`] : [];
      out.push(...k.written.summary, ...list("Decisions", k.written.decisions), ...list("Action items", k.written.actions), ...list("Open questions", k.written.questions));
    }
    if (what === "all" && note?.body.trim()) out.push(`## My notes\n\n${note.body.trim()}`);
    const said = k.lines.filter((l) => !l.echo).sort(byTime);
    if (what !== "summary" && said.length) out.push(`## Transcript\n\n${said.map((l) => (l.side === "mark" ? `_${l.text}_` : `${stamp(l.startMs)} ${NAMES[l.side]}: ${l.text}`)).join("\n")}`);
    await this.host.copy(out.join("\n\n"));
  }

  // The writing model

  listWriters = (): Writer[] => (this.host.has("cannotWrite") ? [] : this.writers);

  private setWriter(id: string, state: Writer["state"]) {
    clearInterval(this.downloads.get(id));
    this.downloads.delete(id);
    this.writers = this.writers.map((w) => (w.id === id ? { ...w, state } : w));
    return this.writers;
  }

  downloadWriter(id: string): Writer[] {
    const w = this.writers.find((x) => x.id === id);
    if (!w) throw fail("notFound", "That model is not in the list any more.");
    const totalBytes = w.downloadBytes;
    const tell = (phase: Events["modelProgress"]["phase"], error?: string) => this.host.emit("modelProgress", { id, receivedBytes: this.received.get(id) ?? 0, totalBytes, phase, error });
    this.setWriter(id, "downloading");
    tell("downloading");
    this.downloads.set(
      id,
      setInterval(() => {
        const received = Math.min(totalBytes, (this.received.get(id) ?? 0) + (totalBytes / 50) * this.rate);
        this.received.set(id, received);
        if (this.host.has("downloadFails") && received > totalBytes * 0.4) {
          this.setWriter(id, "absent");
          return tell("failed", "The connection dropped. What arrived so far is kept.");
        }
        if (received < totalBytes) return tell("downloading");
        clearInterval(this.downloads.get(id));
        tell("verifying");
        setTimeout(() => {
          this.setWriter(id, "ready");
          this.received.delete(id);
          tell("done");
        }, 900 / this.rate);
      }, 120),
    );
    return this.writers;
  }

  cancelWriter(id: string): Writer[] {
    if (!this.downloads.has(id)) return this.writers;
    this.setWriter(id, "absent");
    this.host.emit("modelProgress", { id, receivedBytes: this.received.get(id) ?? 0, totalBytes: this.writers.find((w) => w.id === id)!.downloadBytes, phase: "cancelled" });
    return this.writers;
  }

  deleteWriter(id: string): Writer[] {
    this.received.delete(id);
    return this.setWriter(id, "absent");
  }
}

const unfinished = (unwrittenFromMs: number, audioUntil: number): Partial<Meeting> => ({
  status: "failed",
  error: "The speech model stopped while it wrote down the meeting.",
  unwrittenFromMs,
  hasAudio: true,
  audioUntil,
});

const blank = (noteId: string, startedAt: number): Meeting => ({
  noteId,
  startedAt,
  durationMs: 0,
  status: "ready",
  progress: null,
  error: null,
  hasAudio: false,
  written: null,
  writtenBy: null,
  edited: false,
  ended: null,
  speakers: false,
  missing: [],
  unwrittenFromMs: null,
  audioUntil: null,
  autoTitle: "Meeting",
});

const running = (noteId: string, startedAt: number): Recording => ({
  kind: "recording",
  noteId,
  startedAt,
  recordedMs: 0,
  paused: false,
  dictating: false,
  talking: { you: false, them: false },
  warning: null,
  endsAt: null,
});
