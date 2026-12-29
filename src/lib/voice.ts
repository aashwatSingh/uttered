// The voice line. It is drawn the way a nib would write sound: the line swells upward with the
// bright part of a voice (s, t, sh) and downward with the chest part (vowels), and runs left as
// you talk, so you see your own syllables go by. When you finish, it turns from gold (what you
// said) into a thin silver line (what is being written).

import type { Level } from "./types";

export type VoiceMode = "rest" | "arming" | "voice" | "writing" | "polishing";

interface Sample {
  at: number;
  up: number;
  down: number;
}

const SPEED = 78; // CSS pixels a second
const DELAY = 40; // ms behind the newest sample, so there is always one ahead to ease towards
const QUIET_AFTER = 130; // no level for this long means silence
const STEP = 1.5;

const mean = (list: number[], from: number, to: number) => {
  let sum = 0;
  let n = 0;
  for (let i = from; i < to; i++) {
    const v = list[i];
    if (v !== undefined && Number.isFinite(v)) {
      sum += v;
      n++;
    }
  }
  return n ? sum / n : 0;
};
const clamp = (v: number) => (v > 0 ? (v < 1 ? v : 1) : 0);

/** A smooth curve through b and c that knows where it came from and where it is going. */
const curve = (a: number, b: number, c: number, d: number, x: number) =>
  Math.max(0, b + 0.5 * x * (c - a + x * (2 * a - 5 * b + 4 * c - d + x * (3 * (b - c) + d - a))));

/** How far the line swells up and down for one level, each 0 to 1. */
export function shape(level: Level): { up: number; down: number } {
  const rms = clamp(Number(level.rms));
  if (rms < 0.02) return { up: 0, down: 0 };
  const bands = Array.isArray(level.bands) ? level.bands : [];
  const half = Math.floor(bands.length / 2);
  const low = mean(bands, 0, half);
  const high = mean(bands, half, bands.length);
  const total = low + high;
  const bright = total > 0.001 ? high / total : 0.4;
  const loud = Math.pow(rms, 0.8);
  return { up: clamp(loud * (0.42 + 0.95 * bright)), down: clamp(loud * (1.12 - 0.85 * bright)) };
}

export class VoiceTrace {
  private samples: Sample[] = [];

  push(level: Level, at: number) {
    const last = this.samples[this.samples.length - 1];
    let { up, down } = shape(level);
    // Quick to rise and a little slower to fall, which is what keeps the edge round.
    if (last && at - last.at <= QUIET_AFTER) {
      up = last.up + (up - last.up) * (up > last.up ? 0.72 : 0.5);
      down = last.down + (down - last.down) * (down > last.down ? 0.72 : 0.5);
    }
    // After a gap the line must fall to rest rather than bridge it with a slope.
    if (last && at - last.at > QUIET_AFTER) {
      this.samples.push({ at: last.at + 60, up: 0, down: 0 }, { at: Math.max(last.at + 61, at - 34), up: 0, down: 0 });
    }
    this.samples.push({ at, up, down });
  }

  trim(before: number) {
    let drop = 0;
    while (drop < this.samples.length - 2 && this.samples[drop + 1]!.at < before) drop++;
    if (drop) this.samples.splice(0, drop);
  }

  clear() {
    this.samples = [];
  }

  /** The swell at a moment, eased between samples. Zero before the first and once levels stop coming. */
  at(time: number): { up: number; down: number } {
    const list = this.samples;
    const last = list[list.length - 1];
    if (!last || time <= list[0]!.at) return { up: 0, down: 0 };
    if (time >= last.at) {
      const fade = Math.max(0, 1 - (time - last.at) / QUIET_AFTER);
      return { up: last.up * fade, down: last.down * fade };
    }
    let lo = 0;
    let hi = list.length - 1;
    while (hi - lo > 1) {
      const mid = (lo + hi) >> 1;
      if (list[mid]!.at <= time) lo = mid;
      else hi = mid;
    }
    const a = list[lo]!;
    const b = list[hi]!;
    const before = list[lo - 1] ?? a;
    const after = list[hi + 1] ?? b;
    const x = (time - a.at) / Math.max(1, b.at - a.at);
    return { up: curve(before.up, a.up, b.up, after.up, x), down: curve(before.down, a.down, b.down, after.down, x) };
  }
}

export interface VoiceColors {
  said: string;
  written: string;
  rest: string;
}

const ease = (x: number) => 1 - Math.pow(1 - clamp(x), 3);

export class VoiceLine {
  private ctx: CanvasRenderingContext2D | null;
  private trace = new VoiceTrace();
  private mode: VoiceMode = "rest";
  private since = 0;
  private frozenAt = 0;
  private raf = 0;
  private width = 0;
  private height = 0;
  private ratio = 1;
  frames = 0;

  constructor(
    private canvas: HTMLCanvasElement,
    private colors: VoiceColors,
  ) {
    this.ctx = canvas.getContext("2d");
  }

  /** Sizes come from the caller, so nothing here ever asks the page to lay itself out. */
  resize(width: number, height: number) {
    this.ratio = Math.min(3, window.devicePixelRatio || 1);
    this.width = width;
    this.height = height;
    this.canvas.width = Math.round(width * this.ratio);
    this.canvas.height = Math.round(height * this.ratio);
    this.canvas.style.width = `${width}px`;
    this.canvas.style.height = `${height}px`;
    this.draw(performance.now());
  }

  setColors(colors: VoiceColors) {
    this.colors = colors;
  }

  push(level: Level) {
    if (this.mode === "voice") this.trace.push(level, performance.now());
  }

  set(mode: VoiceMode) {
    if (mode === this.mode) return;
    const now = performance.now();
    // Writing and polishing are one long movement; do not start the sweep again between them.
    const continues = this.mode === "writing" && mode === "polishing";
    if (mode === "writing" || (mode === "polishing" && !continues)) this.frozenAt = now;
    if (mode === "arming") this.trace.clear();
    if (mode === "voice" && this.mode !== "arming") this.trace.clear();
    this.mode = mode;
    if (!continues) this.since = now;
    if (mode === "rest") {
      this.stop();
      this.draw(now);
    } else this.start();
  }

  start() {
    if (this.raf) return;
    const tick = (now: number) => {
      this.raf = requestAnimationFrame(tick);
      this.draw(now);
    };
    this.raf = requestAnimationFrame(tick);
  }

  stop() {
    cancelAnimationFrame(this.raf);
    this.raf = 0;
  }

  draw(now: number) {
    const { ctx, width: w, height: h, ratio } = this;
    if (!ctx || !w || !h) return;
    this.frames++;
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    ctx.clearRect(0, 0, w, h);
    const age = now - this.since;
    const thin = 0.75;
    const reach = h / 2 - 1;
    const mid = h / 2;
    const writing = this.mode === "writing" || this.mode === "polishing";
    const clock = writing ? this.frozenAt : now;
    this.trace.trim(clock - DELAY - (w / SPEED) * 1000 - 200);

    // While writing, a front runs left to right and lays the swells down flat.
    const front = writing ? ease(age / 620) * (w + 40) - 20 : -1;
    const open = this.mode === "arming" ? ease(age / 260) : 1;
    const from = (w / 2) * (1 - open);
    const to = w - from;

    const up: number[] = [];
    const down: number[] = [];
    const xs: number[] = [];
    const lap = this.mode === "polishing" ? 1500 : 1150;
    const head = ((age / lap) % 1.25) * (w + 60) - 30;
    for (let x = from; x <= to + 0.01; x += STEP) {
      let u = 0;
      let d = 0;
      if (this.mode === "voice" || writing) {
        const s = this.trace.at(clock - DELAY - ((w - x) / SPEED) * 1000);
        u = s.up;
        d = s.down;
      }
      if (writing) {
        const laid = clamp((front - x) / 26);
        const pulse = Math.exp(-(((x - head) / 15) ** 2)) * 0.2 * clamp((age - 420) / 260);
        u = u * (1 - laid) + pulse * laid;
        d = d * (1 - laid) + pulse * laid;
      }
      // Both ends taper, like a stroke.
      const taper = Math.min(1, (x - from) / 14, (to - x) / 5 + 0.25);
      const soft = Math.max(0, taper);
      xs.push(x);
      up.push(mid - thin - u * reach * soft);
      down.push(mid + thin + d * reach * soft);
    }
    const n = xs.length;
    if (n < 2) return;

    ctx.beginPath();
    ctx.moveTo(xs[0]!, up[0]!);
    for (let i = 1; i < n; i++) ctx.lineTo(xs[i]!, up[i]!);
    ctx.arc(xs[n - 1]!, mid, thin, -Math.PI / 2, Math.PI / 2);
    for (let i = n - 1; i >= 0; i--) ctx.lineTo(xs[i]!, down[i]!);
    ctx.closePath();

    if (writing) {
      const fill = ctx.createLinearGradient(0, 0, w, 0);
      const edge = clamp(front / w);
      fill.addColorStop(0, this.colors.written);
      if (edge < 1) {
        fill.addColorStop(edge, this.colors.written);
        fill.addColorStop(Math.min(1, edge + 0.12), this.colors.said);
      }
      ctx.fillStyle = fill;
    } else ctx.fillStyle = this.mode === "voice" ? this.colors.said : this.colors.rest;
    ctx.fill();
    if (this.mode !== "rest" && this.mode !== "arming") {
      // Metal is lighter where it faces up.
      const shine = ctx.createLinearGradient(0, mid - reach, 0, mid + reach);
      shine.addColorStop(0, "rgba(255,255,255,0.55)");
      shine.addColorStop(0.5, "rgba(255,255,255,0)");
      shine.addColorStop(1, "rgba(0,0,0,0.3)");
      ctx.globalCompositeOperation = "source-atop";
      ctx.fillStyle = shine;
      ctx.fillRect(0, 0, w, h);
      ctx.globalCompositeOperation = "source-over";
    }

    // The oldest part fades away on the left.
    if (this.mode === "voice" || (writing && age < 620)) {
      const fade = ctx.createLinearGradient(0, 0, 26, 0);
      fade.addColorStop(0, "rgba(0,0,0,1)");
      fade.addColorStop(1, "rgba(0,0,0,0)");
      ctx.globalCompositeOperation = "destination-out";
      ctx.globalAlpha = writing ? 1 - ease(age / 620) : 1;
      ctx.fillStyle = fade;
      ctx.fillRect(0, 0, 26, h);
      ctx.globalAlpha = 1;
      ctx.globalCompositeOperation = "source-over";
    }
  }
}
