import type { SessionState } from "../lib/types";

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
 */
export class Presenter {
  shown: SessionState = { kind: "idle" };
  private since = 0;
  private queue: SessionState[] = [];
  private timer: ReturnType<typeof setTimeout> | undefined;
  private held = false;

  constructor(
    private readonly onChange: (state: SessionState) => void,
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

  private show(state: SessionState) {
    if (same(this.shown, state)) return;
    this.shown = state;
    this.since = this.now();
    this.onChange(state);
  }
}

const same = (a: SessionState, b: SessionState) => a === b || (a.kind === b.kind && JSON.stringify(a) === JSON.stringify(b));
