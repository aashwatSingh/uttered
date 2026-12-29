import type { SessionState } from "../lib/types";

type Arming = Extract<SessionState, { kind: "arming" }>;

/** What the bar shows: a session state, and whether the microphone is so slow to open that the bar says so. */
export type Shown = Exclude<SessionState, Arming> | (Arming & { slow?: boolean });

/** Most microphones open in about 20 ms. One that takes longer than this is shown to be starting. */
export const SLOW_AFTER = 400;

/** How long each state stays up at the very least, so none flashes past unseen. */
const DWELL: Record<SessionState["kind"], number> = {
  idle: 0,
  arming: 0,
  listening: 0,
  transcribing: 160,
  polishing: 220,
  inserted: 900,
  copied: 1500,
  cancelled: 1200,
  notice: 1500,
};

/**
 * Turns session states, which can arrive milliseconds apart, into what the bar shows.
 * Speaking always comes first: arming and listening cut in at once. Everything else is shown in
 * order for its shortest time. A message under the pointer waits for the pointer to leave.
 * It also notices when `arming` goes on for long, because words said before `listening` are lost.
 */
export class Presenter {
  shown: Shown = { kind: "idle" };
  private since = 0;
  private queue: SessionState[] = [];
  private timer: ReturnType<typeof setTimeout> | undefined;
  private slowTimer: ReturnType<typeof setTimeout> | undefined;
  private held = false;

  constructor(
    private readonly onChange: (state: Shown) => void,
    private readonly now: () => number = () => performance.now(),
  ) {}

  receive(state: SessionState) {
    if (state.kind === "arming" || state.kind === "listening") {
      this.queue = [];
      return this.show(state);
    }
    const last = this.queue[this.queue.length - 1] ?? this.shown;
    if (same(last, state)) return;
    this.queue.push(state);
    this.pump();
  }

  /** The pointer is over the bar. */
  hold(on: boolean) {
    this.held = on;
    if (!on) this.pump();
  }

  /** The person closed it. Do not wait for anything. */
  release() {
    this.held = false;
    this.queue = [];
    this.show({ kind: "idle" });
  }

  stop() {
    clearTimeout(this.timer);
    clearTimeout(this.slowTimer);
  }

  private pump() {
    clearTimeout(this.timer);
    const next = this.queue[0];
    if (!next) return;
    const reading = this.held && next.kind === "idle" && (this.shown.kind === "copied" || this.shown.kind === "notice");
    if (reading) return;
    const wait = this.since + DWELL[this.shown.kind] - this.now();
    if (wait > 0) {
      this.timer = setTimeout(() => this.pump(), wait);
      return;
    }
    this.queue.shift();
    this.show(next);
    this.pump();
  }

  private show(next: Shown) {
    const waiting = this.shown.kind === "arming" ? this.shown : null;
    // Hold can turn into hands-free while the microphone opens. It is still the same wait.
    const state: Shown = next.kind === "arming" && waiting ? { ...next, slow: next.slow || waiting.slow } : next;
    if (same(this.shown, state)) return;
    if (state.kind !== "arming") clearTimeout(this.slowTimer);
    else if (!waiting) this.slowTimer = setTimeout(() => this.shown.kind === "arming" && this.show({ ...this.shown, slow: true }), SLOW_AFTER);
    this.shown = state;
    this.since = this.now();
    this.onChange(state);
  }
}

const same = (a: Shown, b: Shown) => a === b || (a.kind === b.kind && JSON.stringify(a) === JSON.stringify(b));
