import { dayKey, fromDayKey } from "./format";

export interface DayWords {
  day: string;
  words: number;
}

/** Exactly `length` days ending today, with a zero for any day the backend left out. */
export function fillDays(perDay: DayWords[], length = 84, now = Date.now()): DayWords[] {
  const known = new Map(perDay.map((d) => [d.day, d.words]));
  const out: DayWords[] = [];
  const date = fromDayKey(dayKey(now));
  date.setDate(date.getDate() - (length - 1));
  for (let i = 0; i < length; i++) {
    const day = dayKey(date);
    out.push({ day, words: Math.max(0, known.get(day) ?? 0) });
    date.setDate(date.getDate() + 1);
  }
  return out;
}

/** A round top for the axis with two even steps below it. */
export function axisTop(max: number): number {
  if (max <= 0) return 100;
  const size = 10 ** Math.floor(Math.log10(max));
  for (const step of [1, 1.2, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10]) if (step * size >= max) return Math.max(10, Math.round(step * size));
  return 10 * size;
}

/** Where each month starts, skipping a label that would sit on top of its neighbour. */
export function monthLabels(days: DayWords[], room = 8): { at: number; text: string }[] {
  const out: { at: number; text: string }[] = [];
  days.forEach((d, i) => {
    const date = fromDayKey(d.day);
    if (i !== 0 && date.getDate() !== 1) return;
    const label = { at: i, text: date.toLocaleDateString("en-US", { month: "short" }) };
    const last = out[out.length - 1];
    if (last && i - last.at < room) out.pop();
    if (i <= days.length - 4) out.push(label);
  });
  return out;
}
