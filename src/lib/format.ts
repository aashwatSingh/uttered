export const plural = (n: number, one: string, many = `${one}s`): string => `${count(n)} ${n === 1 ? one : many}`;

export const count = (n: number): string => Math.round(n).toLocaleString("en-US");

export function duration(ms: number): string {
  const total = Math.max(0, Math.round(ms / 1000));
  const minutes = Math.floor(total / 60);
  return `${minutes}:${String(total % 60).padStart(2, "0")}`;
}

export function spokenDuration(ms: number): string {
  const total = Math.max(0, Math.round(ms / 1000));
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  if (!minutes) return plural(seconds, "second");
  return seconds ? `${plural(minutes, "minute")} ${plural(seconds, "second")}` : plural(minutes, "minute");
}

/** 95 becomes "1 h 35 min". */
export function hoursAndMinutes(minutes: number): string {
  const m = Math.max(0, Math.round(minutes));
  if (m < 60) return `${m} min`;
  const h = Math.floor(m / 60);
  return m % 60 ? `${count(h)} h ${m % 60} min` : `${count(h)} h`;
}

/** The same, for the middle of a sentence. */
export function spokenHours(minutes: number): string {
  const m = Math.max(0, Math.round(minutes));
  if (m < 90) return plural(m, "minute");
  const halves = Math.round(m / 30) / 2;
  return halves % 1 ? `${count(Math.floor(halves))} and a half hours` : plural(halves, "hour");
}

export function bytes(n: number): string {
  if (n < 1e6) return `${Math.max(1, Math.round(n / 1e3))}\u00a0KB`;
  if (n < 1e9) return `${Math.round(n / 1e6)}\u00a0MB`;
  return `${(n / 1e9).toFixed(1)}\u00a0GB`;
}

export function clock(at: number): string {
  return new Date(at).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
}

export function dayKey(at: number | Date): string {
  const d = new Date(at);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

/** Local noon, so a daylight saving change cannot move it to another day. */
export const fromDayKey = (key: string): Date => new Date(`${key}T12:00:00`);

export function dayHeading(at: number, now = Date.now()): string {
  const key = dayKey(at);
  if (key === dayKey(now)) return "Today";
  const yesterday = new Date(now);
  yesterday.setDate(yesterday.getDate() - 1);
  if (key === dayKey(yesterday)) return "Yesterday";
  const date = new Date(at);
  const sameYear = date.getFullYear() === new Date(now).getFullYear();
  return date.toLocaleDateString("en-US", {
    weekday: "long",
    month: "long",
    day: "numeric",
    ...(sameYear ? {} : { year: "numeric" }),
  });
}

export function ago(at: number, now = Date.now()): string {
  const minutes = Math.floor((now - at) / 60_000);
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min ago`;
  const heading = dayHeading(at, now);
  if (heading === "Today") return clock(at);
  if (heading === "Yesterday") return "yesterday";
  return new Date(at).toLocaleDateString("en-US", { month: "short", day: "numeric" });
}

export function greeting(now = new Date()): string {
  const hour = now.getHours();
  if (hour < 5) return "Still up";
  if (hour < 12) return "Good morning";
  if (hour < 18) return "Good afternoon";
  return "Good evening";
}

export function wordCount(text: string): number {
  const trimmed = text.trim();
  return trimmed ? trimmed.split(/\s+/).length : 0;
}

const languageNames = (() => {
  try {
    return new Intl.DisplayNames(["en"], { type: "language" });
  } catch {
    return null;
  }
})();

export function languageName(code: string): string {
  if (code === "auto") return "Detect automatically";
  try {
    return languageNames?.of(code) ?? code;
  } catch {
    return code;
  }
}

/** A running clock: 4:07, and 1:04:07 from an hour on. */
export function clockTime(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const seconds = String(total % 60).padStart(2, "0");
  const minutes = Math.floor(total / 60);
  return minutes < 60 ? `${minutes}:${seconds}` : `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, "0")}:${seconds}`;
}
