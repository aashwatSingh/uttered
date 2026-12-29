import { describe, expect, it } from "vitest";
import { speech } from "./mock";
import { shape, VoiceTrace } from "./voice";

const flat = (v: number) => new Array<number>(16).fill(v);
const low = [...new Array<number>(8).fill(0.8), ...new Array<number>(8).fill(0.05)];

describe("voice line", () => {
  it("is flat in silence", () => {
    expect(shape({ rms: 0, bands: flat(0) })).toEqual({ up: 0, down: 0 });
    expect(shape({ rms: 0.01, bands: flat(1) })).toEqual({ up: 0, down: 0 });
  });
  it("swells down for a deep voice and up for a hiss", () => {
    const vowel = shape({ rms: 0.7, bands: low });
    const hiss = shape({ rms: 0.7, bands: [...low].reverse() });
    expect(vowel.down).toBeGreaterThan(vowel.up);
    expect(hiss.up).toBeGreaterThan(hiss.down);
  });
  it("survives nonsense from the microphone", () => {
    for (const level of [{ rms: NaN, bands: flat(1) }, { rms: 9, bands: [NaN, Infinity, -4] }, { rms: 0.5, bands: [] }, { rms: 0.5, bands: null as never }]) {
      const { up, down } = shape(level);
      expect(up).toBeGreaterThanOrEqual(0);
      expect(up).toBeLessThanOrEqual(1);
      expect(down).toBeGreaterThanOrEqual(0);
      expect(down).toBeLessThanOrEqual(1);
    }
  });
  it("falls to rest when levels stop coming instead of freezing", () => {
    const trace = new VoiceTrace();
    for (let t = 0; t <= 330; t += 33) trace.push({ rms: 0.8, bands: flat(0.8) }, 1000 + t);
    expect(trace.at(1300).down).toBeGreaterThan(0.3);
    expect(trace.at(1330 + 200)).toEqual({ up: 0, down: 0 });
    // and does not draw a bridge over the gap once they come back
    trace.push({ rms: 0.8, bands: flat(0.8) }, 3000);
    expect(trace.at(2000)).toEqual({ up: 0, down: 0 });
  });
  it("never goes below the line between samples", () => {
    const trace = new VoiceTrace();
    const voice = speech();
    for (let t = 0; t < 4000; t += 33) trace.push(voice(t / 1000), t);
    for (let t = 0; t < 4200; t += 3) {
      const { up, down } = trace.at(t);
      expect(up).toBeGreaterThanOrEqual(0);
      expect(down).toBeGreaterThanOrEqual(0);
    }
  });
  it("forgets what has left the screen", () => {
    const trace = new VoiceTrace();
    for (let t = 0; t < 60_000; t += 33) {
      trace.push({ rms: 0.5, bands: flat(0.5) }, t);
      trace.trim(t - 2200);
    }
    expect((trace as unknown as { samples: unknown[] }).samples.length).toBeLessThan(90);
  });
});
