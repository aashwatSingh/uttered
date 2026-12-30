import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ripple, startWater } from "./water";

// A display and a graphics card made of numbers: time moves one refresh at a time, and every draw is written down.
interface Drawn {
  at: number;
  to: "screen" | "lines";
  rows: number;
  time: number;
  high: number;
  dark: number;
  x: number;
}
let now = 0;
let frames = new Map<number, (t: number) => void>();
let drawn: Drawn[] = [];
let still = false;
let hidden = false;
let canvas: HTMLCanvasElement;
let water: ReturnType<typeof startWater>;

function graphics() {
  const values: Record<string, number[]> = {};
  let target: unknown = null;
  let rows = 0;
  const set = (name: string | null, ...v: number[]) => void (values[name ?? ""] = v);
  const known: Record<string, unknown> = {
    getExtension: () => null,
    getProgramParameter: () => true,
    getUniformLocation: (_: unknown, name: string) => name,
    createFramebuffer: () => ({}),
    bindFramebuffer: (_: unknown, to: unknown) => void (target = to),
    scissor: (_x: number, _y: number, _w: number, h: number) => void (rows = h),
    uniform1f: set,
    uniform2f: set,
    uniform3f: set,
    drawArrays: () => {
      const last = (name: string) => values[name]?.[0] ?? NaN;
      drawn.push({ at: now, to: target ? "lines" : "screen", rows: target ? rows : 0, time: last("u_time"), high: canvas.height, dark: last("u_dark"), x: last("u_ptr") });
    },
  };
  return new Proxy(known, { get: (all, name: string) => (name in all ? all[name] : /^[A-Z]/.test(name) ? 1 : () => ({})) });
}

/** Lets `ms` go by on a display with `hz`. `cost` is how long the graphics card needs for a refresh with these draws.
    Like a browser, it takes one refresh in advance and lets the page wait when the card falls further behind. */
function run(ms: number, hz: number, cost: (d: Drawn[]) => number = () => 0) {
  const beat = 1000 / hz;
  const from = drawn.length;
  let refreshes = 0;
  let behind = 0;
  for (const end = now + ms - beat / 2; now < end; refreshes++) {
    const before = drawn.length;
    const due = [...frames.values()];
    frames = new Map();
    due.forEach((fn) => fn(now));
    behind += cost(drawn.slice(before));
    do {
      now += beat;
      behind = Math.max(0, behind - beat);
    } while (behind > beat);
  }
  const all = drawn.slice(from);
  const screen = all.filter((d) => d.to === "screen");
  return { refreshes, screen, lines: all.filter((d) => d.to === "lines"), rate: (screen.length * 1000) / ms };
}
const gaps = (list: Drawn[], of: "at" | "time") => list.slice(1).map((d, i) => d[of] - list[i]![of]);
const move = (x: number, y = 300) => window.dispatchEvent(new MouseEvent("pointermove", { clientX: x, clientY: y }));
const press = () => document.body.dispatchEvent(new MouseEvent("pointerdown", { clientX: 200, clientY: 200, bubbles: true }));
const theme = (name: string) => {
  document.documentElement.dataset.theme = name;
  window.dispatchEvent(new Event("uttered:shade"));
};

beforeEach(() => {
  now = 5000;
  frames = new Map();
  drawn = [];
  still = hidden = false;
  let id = 0;
  document.documentElement.dataset.theme = "light";
  vi.spyOn(performance, "now").mockImplementation(() => now);
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  vi.spyOn(document, "hidden", "get").mockImplementation(() => hidden);
  vi.stubGlobal("requestAnimationFrame", (fn: (t: number) => void) => (frames.set(++id, fn), id));
  vi.stubGlobal("cancelAnimationFrame", (which: number) => frames.delete(which));
  vi.stubGlobal("matchMedia", () => Object.defineProperty(new EventTarget(), "matches", { get: () => still }));
  window.innerWidth = 1024;
  window.innerHeight = 768;
  canvas = document.createElement("canvas");
  canvas.getContext = graphics as never;
  water = startWater(canvas);
});
afterEach(() => {
  water!.stop();
  vi.unstubAllGlobals();
});

describe.each([60, 144, 165])("water on a %i Hz display", (hz) => {
  const beat = 1000 / hz;
  // The nearest whole number of refreshes to a 24th of a second.
  const slow = Math.ceil((1000 / 24 - 2) / beat) * beat;

  it("drifts at about 24 pictures a second, evenly, when nobody does anything", () => {
    run(500, hz);
    const { screen, lines } = run(2000, hz);
    for (const gap of gaps(screen, "at")) expect(gap).toBeCloseTo(slow, 3);
    expect(lines).toHaveLength(screen.length);
  });

  it("follows the pointer at every refresh, and goes back to drifting", () => {
    run(1000, hz);
    move(100);
    run(1000, hz);
    let x = 100;
    let count = 0;
    const from = drawn.length;
    for (let i = 0; i < hz; i++) {
      move((x += 3));
      count += run(beat, hz).screen.length;
    }
    expect(count).toBe(hz);
    const following = drawn.slice(from);
    expect(following.filter((d) => d.to === "screen").every((d, i, all) => !i || d.x > all[i - 1]!.x)).toBe(true);
    // The costly part comes in small helpings, never all at once.
    const whole = run(4000, hz).lines.at(-1)!.rows;
    const most = Math.max(...following.filter((d) => d.to === "lines").slice(1).map((d) => d.rows));
    expect(most / whole).toBeLessThan((beat / (1000 / 24 - 2)) * 1.01);
    expect(run(1000, hz).rate).toBeLessThan(26);
  });

  it("drifts on at the same pace before, during and after, without a jump", () => {
    run(1000, hz);
    move(100);
    run(1500, hz);
    press();
    run(5000, hz);
    const starts = drawn.filter((d) => d.to === "lines").filter((d, i, all) => !i || d.time !== all[i - 1]!.time);
    const steps = gaps(starts.slice(1), "time").map((s) => s * 1000);
    for (const s of steps) expect(s > slow - 0.01 && s < slow + beat + 0.01, `a step of ${s} ms`).toBe(true);
    expect(steps.filter((s) => s > slow + 0.01).length, "only on the way back to drifting").toBeLessThanOrEqual(2);
    // Time itself never slips against the clock.
    const screen = drawn.filter((d) => d.to === "screen");
    for (const d of screen) expect(d.time * 1000).toBeCloseTo(d.at - 5000, 3);
  });

  it("shows a ripple at every refresh for as long as it lives", () => {
    run(1000, hz);
    press();
    expect(run(3900, hz).rate).toBeGreaterThan(hz * 0.98);
    run(200, hz);
    expect(run(1000, hz).rate).toBeLessThan(26);
    ripple("said");
    expect(run(1000, hz).rate).toBeGreaterThan(hz * 0.98);
  });

  it("fades the theme once per refresh, moving or resting, and arrives", () => {
    run(1000, hz);
    for (const rest of [false, true]) {
      if (rest) window.dispatchEvent(new Event("blur"));
      theme(rest ? "light" : "dark");
      const { screen, refreshes } = run(200, hz);
      expect(Math.abs(screen.length - refreshes)).toBeLessThanOrEqual(1);
      const last = run(60, hz).screen.at(-1);
      expect(last?.dark ?? screen.at(-1)!.dark).toBeCloseTo(rest ? 0 : 1, 5);
    }
  });
});

describe("water", () => {
  it("lets the shine glide the same way at any rate", () => {
    for (const hz of [60, 144, 165]) {
      move(100);
      run(3000, hz);
      const from = now;
      move(500);
      for (const { x, at } of run(400, hz).screen) {
        const gone = (x / 0.8 - 100) / 400;
        expect(gone).toBeCloseTo(1 - Math.exp(-(at - from + 1000 / hz) / 130), 2);
      }
    }
  });

  it("draws less often when the display cannot keep up, and tries again after a rest", () => {
    // The page itself takes 1 ms of the 6 between two refreshes. With the water it does not fit.
    for (const [ms, every] of [[7, 2], [11, 3]] as const) {
      const heavy = (d: Drawn[]) => (d.length ? ms : 0) + 1;
      run(1000, 165, heavy);
      press();
      run(1500, 165, heavy);
      const { screen, refreshes } = run(1000, 165, heavy);
      for (const gap of gaps(screen, "at")) expect(gap).toBeCloseTo((every * 1000) / 165, 3);
      expect(refreshes, "nothing is late any more").toBe(165);
      window.dispatchEvent(new Event("blur"));
      window.dispatchEvent(new Event("focus"));
    }
    // Hopeless: then it is no worse than drifting.
    const heavy = (d: Drawn[]) => (d.length ? 25 : 0);
    press();
    run(1500, 165, heavy);
    expect(run(1000, 165, heavy).rate).toBeLessThan(26);
    window.dispatchEvent(new Event("blur"));
    window.dispatchEvent(new Event("focus"));
    run(1000, 165);
    press();
    expect(run(1000, 165).rate).toBeGreaterThan(160);
  });

  it("is not put off by a few late refreshes", () => {
    run(1000, 165);
    let count = 0;
    for (let i = 0; i < 12; i++) {
      press();
      count += run(300, 165, (d) => (drawn.length % 40 < d.length ? 30 : 0)).screen.length;
    }
    expect(run(1000, 165).rate).toBeGreaterThan(160);
    expect(count).toBeGreaterThan(300);
  });

  it("gives up only when pictures keep arriving late", () => {
    // Now and then something else holds everything up.
    run(1000, 165);
    for (let i = 0; i < 40; i++) {
      press();
      run(200, 165);
      run(130, 165, () => 130);
    }
    expect(water!.stats.why).toBe("moving");
    // A display or a battery saver that shows 30 pictures a second is not slow graphics.
    run(20_000, 30, (d) => (drawn.length % 3 < d.length ? 40 : 0));
    expect(water!.stats.why).toBe("moving");
    run(1000, 165);
    for (const [ms, why] of [[55, "moving"], [90, "slow graphics"]] as const) {
      press();
      run(3000, 165, (d) => (d.length ? ms : 0));
      expect(water!.stats.why, `${ms} ms a picture`).toBe(why);
    }
  });

  it("rests with one picture when hidden, not in front, asked for less motion, or left alone", () => {
    run(1000, 165);
    const quiet = (why: string) => {
      expect(water!.stats.why).toBe(why);
      move(300);
      expect(run(1000, 165).screen).toHaveLength(0);
    };
    window.dispatchEvent(new Event("blur"));
    quiet("not in front");
    window.dispatchEvent(new Event("focus"));
    expect(run(1000, 165).rate).toBeGreaterThan(20);
    hidden = true;
    document.dispatchEvent(new Event("visibilitychange"));
    quiet("hidden");
    hidden = false;
    document.dispatchEvent(new Event("visibilitychange"));
    expect(run(46_000, 60).screen.length).toBeGreaterThan(0);
    expect(water!.stats.why).toBe("idle");
    move(400);
    expect(run(200, 165).screen.length).toBeGreaterThan(30);
    still = true;
    run(20, 165);
    quiet("reduced motion");
  });

  it("does not take new measurements at every refresh while the window changes size", () => {
    run(1000, 165);
    press();
    const sizes = new Set<number>();
    for (let i = 0; i < 165; i++) {
      window.innerWidth = 1000 + i;
      run(1000 / 165, 165);
      sizes.add(canvas.width);
    }
    expect(sizes.size).toBeLessThan(26);
    run(100, 165);
    expect(canvas.width).toBe(Math.round(1164 * 0.8));
    // New textures are empty. The first picture at the new size has its lines made before it.
    window.innerHeight = 500;
    const from = drawn.length;
    run(60, 165);
    const { to, rows } = drawn.slice(from)[drawn.slice(from).findIndex((d) => d.to === "screen" && d.high === 400) - 1]!;
    expect(to).toBe("lines");
    expect(rows, "all of them").toBeGreaterThan(300);
  });

  it("does not owe ripples from while it rested", () => {
    run(1000, 165);
    window.dispatchEvent(new Event("blur"));
    run(20_000, 60);
    ripple("said");
    window.dispatchEvent(new Event("focus"));
    expect(run(2000, 165).rate).toBeLessThan(26);
  });
});
