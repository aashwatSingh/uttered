// Pretend data for the browser preview. Everyone and everything named here is made up.
import type { Category, DictionaryEntry, Edit, HistoryEntry, ModelInfo, Note, Platform, Settings, Snippet, Stats } from "./types";
import { dayKey, wordCount } from "./format";
import { DEFAULT_SHORTCUTS } from "./keys";

const MINUTE = 60_000;
const DAY = 86_400_000;

export function random(seed: number): () => number {
  let s = seed >>> 0;
  return () => {
    s = (s + 0x6d2b79f5) >>> 0;
    let t = s;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export function mockSettings(platform: Platform): Settings {
  return {
    shortcuts: { ...DEFAULT_SHORTCUTS[platform] },
    doubleTapHandsFree: true,
    microphoneId: null,
    modelId: "parakeet-v2",
    language: "en",
    bar: { visible: "always", position: "bottom" },
    sounds: true,
    soundVolume: 0.5,
    pauseMedia: false,
    quietInCalls: true,
    launchAtLogin: true,
    showInDock: true,
    theme: "system",
    cleanup: { level: "light", removeFillers: true, backtrack: true, lists: true, spokenPunctuation: true, numbers: true, pressEnterCommand: false },
    polish: { enabled: false, provider: "ollama", baseUrl: "http://localhost:11434", model: "llama3.2", hasKey: false, timeoutMs: 8000 },
    styles: { personal: "casual", work: "casual", email: "formal", other: "formal" },
    appOverrides: [
      { app: "Slack", category: "work" },
      { app: "Obsidian", category: "personal" },
    ],
    history: { keep: "forever", keepAudio: true },
    restoreClipboard: true,
    keepMicReady: false,
    checkForUpdates: true,
    onboarded: true,
    meetings: { told: false, keepAudioDays: 0, maxHours: 2, writer: "auto" },
  };
}

interface Line {
  app: string | null;
  category: Category;
  raw: string;
  text: string;
  edits?: Edit[];
  status?: HistoryEntry["status"];
  error?: string;
  polished?: boolean;
  mode?: HistoryEntry["mode"];
}

const LINES: Line[] = [
  {
    app: "Outlook",
    category: "email",
    raw: "hi sam um thanks for the notes from tuesday can we move the review to thursday at two actually three question mark i'll bring the uh the revised budget",
    text: "Hi Sam, thanks for the notes from Tuesday. Can we move the review to Thursday at 3? I'll bring the revised budget.",
    edits: [
      { kind: "filler", from: "um", to: "" },
      { kind: "backtrack", from: "two actually three", to: "3" },
      { kind: "punctuation", from: "question mark", to: "?" },
      { kind: "filler", from: "uh the", to: "" },
    ],
  },
  {
    app: "Slack",
    category: "work",
    raw: "build is green i'll merge after lunch unless anyone objects",
    text: "Build is green, I'll merge after lunch unless anyone objects",
    edits: [{ kind: "style", from: "objects.", to: "objects" }],
  },
  {
    app: "Visual Studio Code",
    category: "code",
    raw: "rename the helper to parse date range and return null when the end is before the start",
    text: "rename the helper to parseDateRange and return null when the end is before the start",
    edits: [{ kind: "dictionary", from: "parse date range", to: "parseDateRange" }],
  },
  {
    app: "Obsidian",
    category: "personal",
    raw: "three things for the weekend first fix the bike light second call the landlord about the boiler third book the train",
    text: "Three things for the weekend:\n1. Fix the bike light\n2. Call the landlord about the boiler\n3. Book the train",
    edits: [{ kind: "list", from: "first … second … third", to: "3 items" }],
  },
  {
    app: "Outlook",
    category: "email",
    raw: "",
    text: "",
    status: "failed",
    error: "The speech model stopped before it finished. The recording is safe.",
  },
  {
    app: "WhatsApp",
    category: "personal",
    raw: "running about ten minutes late save me a seat",
    text: "Running about 10 minutes late, save me a seat",
    edits: [{ kind: "number", from: "ten", to: "10" }],
  },
  {
    app: "Word",
    category: "work",
    raw: "the pilot ran for six weeks in two clinics and um staff told us the forms were quicker to fill in but harder to find again later which matters more than we expected",
    text: "The pilot ran for six weeks in two clinics. Staff told us the forms were quicker to fill in, but harder to find again later, which matters more than we expected.",
    polished: true,
    edits: [
      { kind: "filler", from: "and um", to: "" },
      { kind: "polish", from: "in but harder", to: "in, but harder" },
    ],
  },
  { app: "Windows Terminal", category: "code", raw: "", text: "", status: "cancelled" },
  {
    app: "Outlook",
    category: "other",
    raw: "dentist at four fifteen on friday bring the referral letter",
    text: "Dentist at 4:15 on Friday. Bring the referral letter.",
    edits: [{ kind: "number", from: "four fifteen", to: "4:15" }],
  },
  {
    app: "Slack",
    category: "work",
    raw: "my calendar link",
    text: "https://cal.example.com/thirty-minutes",
    edits: [{ kind: "snippet", from: "my calendar link", to: "https://cal.example.com/thirty-minutes" }],
  },
  {
    app: "Word",
    category: "work",
    raw: "make this shorter and less formal",
    text: "We tried it in two clinics for six weeks. Filling in forms got faster. Finding them later got harder.",
    mode: "command",
    polished: true,
    edits: [],
  },
  {
    app: null,
    category: "other",
    raw: "remember to ask about the parking permit",
    text: "Remember to ask about the parking permit.",
  },
];

export function mockHistory(now: number, total: number): HistoryEntry[] {
  const rand = random(7);
  const out: HistoryEntry[] = [];
  let at = now - 6 * MINUTE;
  for (let i = 0; i < total; i++) {
    const line = LINES[i % LINES.length]!;
    const spoken = wordCount(line.raw) || 9;
    out.push({
      id: `h${i + 1}`,
      createdAt: Math.round(at),
      raw: line.raw,
      text: line.text,
      app: line.app,
      category: line.category,
      mode: line.mode ?? (i % 5 === 3 ? "handsFree" : "hold"),
      durationMs: Math.round((spoken / (130 + rand() * 50)) * MINUTE),
      words: wordCount(line.text),
      modelId: "parakeet-v2",
      polished: line.polished ?? false,
      status: line.status ?? "ok",
      error: line.error ?? null,
      hasAudio: i < 60,
      edits: line.edits ?? [],
    });
    at -= rand() < 0.14 ? 9 * 60 * MINUTE + rand() * DAY : 4 * MINUTE + rand() * 70 * MINUTE;
  }
  return out;
}

export const AWKWARD: Pick<HistoryEntry, "raw" | "text" | "app">[] = [
  {
    app: "Donaudampfschifffahrtselektrizitätenhauptbetriebswerkbauunterbeamtengesellschaft",
    raw: "https colon slash slash example dot com slash a slash very slash long slash path",
    text: `https://example.com/${"averyveryverylongpathsegmentwithoutanyspaces".repeat(6)}`,
  },
  { app: "Test <b>app</b>", raw: "script alert one", text: '<script>alert(1)</script> <img src=x onerror="document.title=\'broken\'"> <b>not bold</b>' },
  { app: "Outlook", raw: "明日の会議は三時に変更してください", text: "明日の会議は3時に変更してください。" },
  { app: "Word", raw: "مرحبا كيف حالك اليوم", text: "مرحبًا، كيف حالك اليوم؟" },
];

export function mockStats(now: number): Stats {
  const rand = random(21);
  const perDay: Stats["perDay"] = [];
  for (let back = 83; back >= 0; back--) {
    const date = new Date(now);
    date.setHours(12, 0, 0, 0);
    date.setDate(date.getDate() - back);
    const weekend = date.getDay() === 0 || date.getDay() === 6;
    const started = back < 71;
    const off = back > 8 && rand() < 0.1;
    const base = weekend ? 160 : 620;
    const growth = 0.55 + ((83 - back) / 83) * 0.7;
    perDay.push({ day: dayKey(date), words: started && !off ? Math.round(base * growth * (0.5 + rand())) : 0 });
  }
  perDay[perDay.length - 1]!.words = 412;
  const totalWords = perDay.reduce((sum, d) => sum + d.words, 0);
  return { totalWords, wordsToday: 412, averageWpm: 147, dayStreak: 9, minutesSaved: Math.round(totalWords / 40 - totalWords / 147), perDay };
}

export const emptyStats = (now: number): Stats => ({
  totalWords: 0,
  wordsToday: 0,
  averageWpm: 0,
  dayStreak: 0,
  minutesSaved: 0,
  perDay: mockStats(now).perDay.map((d) => ({ ...d, words: 0 })),
});

export function mockDictionary(now: number): DictionaryEntry[] {
  return [
    { id: "d1", word: "parseDateRange", soundsLike: ["parse date range"], starred: true, source: "manual", createdAt: now - 9 * DAY },
    { id: "d2", word: "Anneliese", soundsLike: ["anna lisa", "anna lease"], starred: true, source: "manual", createdAt: now - 30 * DAY },
    { id: "d3", word: "PostgreSQL", soundsLike: ["postgres q l", "post gress"], starred: false, source: "learned", createdAt: now - 4 * DAY },
    { id: "d4", word: "Kestrel Bay", soundsLike: ["castrol bay"], starred: false, source: "manual", createdAt: now - 12 * DAY },
    { id: "d5", word: "OAuth", soundsLike: ["oh auth"], starred: false, source: "learned", createdAt: now - 2 * DAY },
    { id: "d6", word: "Wellington", soundsLike: [], starred: false, source: "manual", createdAt: now - 41 * DAY },
  ];
}

export function mockSnippets(now: number): Snippet[] {
  return [
    { id: "s1", trigger: "my calendar link", expansion: "https://cal.example.com/thirty-minutes", createdAt: now - 20 * DAY },
    { id: "s2", trigger: "standup template", expansion: "Yesterday:\nToday:\nBlocked by:", createdAt: now - 8 * DAY },
    {
      id: "s3",
      trigger: "sign off",
      expansion: "Thanks for reading this far. If anything here looks wrong, reply and I will fix it.\n\nBest,\nAlex",
      createdAt: now - 3 * DAY,
    },
  ];
}

export function mockNotes(now: number): Note[] {
  return [
    {
      id: "n1",
      title: "Talk outline",
      body: "Open with the clinic story, not the numbers.\n\nThen three points:\n1. People speak about three times faster than they type.\n2. They stop when the result needs fixing.\n3. So the fixing has to be visible.\n\nEnd by reading one paragraph aloud and showing what it became.",
      updatedAt: now - 22 * MINUTE,
      pinned: true,
    },
    { id: "n2", title: "Questions for the landlord", body: "Boiler service date.\nWho pays for the window latch?\nCan the bike live in the hall?", updatedAt: now - 2 * DAY, pinned: false },
    { id: "n3", title: "", body: "Book idea: a dictionary written only from things people said twice.", updatedAt: now - 6 * DAY, pinned: false },
  ];
}

// The same line-up as crates/engine/src/catalogue.rs.
const EUROPEAN = "en bg cs da de el es et fi fr hr hu it lt lv mt nl pl pt ro ru sk sl sv uk".split(" ");
const WHISPER =
  "en af ar az be bg bn bs ca cs cy da de el es et fa fi fr gl he hi hr hu hy id is it ja kk kn ko lt lv mi mk mr ms ne nl no pl pt ro ru sk sl sr sv sw ta th tl tr uk ur vi zh".split(" ");

export function recommendedModel(language: string): string {
  const code = language.split(/[-_]/)[0]!.toLowerCase();
  if (code === "en") return "parakeet-v2";
  return !EUROPEAN.includes(code) && WHISPER.includes(code) ? "whisper-turbo" : "parakeet-ultra";
}

export function mockModels(ready: boolean): ModelInfo[] {
  const model = (id: string, name: string, description: string, languages: string[], downloadBytes: number, diskBytes: number, speed: 1 | 2 | 3 | 4 | 5, accuracy: 1 | 2 | 3 | 4 | 5): ModelInfo => ({
    id,
    name,
    description,
    languages,
    downloadBytes,
    diskBytes,
    speed,
    accuracy,
    recommended: false,
    state: "absent",
    active: false,
  });
  const models = [
    model("parakeet-v2", "Parakeet English", "The most accurate for English. Punctuation and capitals included.", ["en"], 482_423_982, 661_346_489, 4, 5),
    model("parakeet-ultra", "Parakeet Multilingual", "25 European languages, detected as you speak.", EUROPEAN, 487_805_035, 671_770_972, 4, 4),
    model("parakeet-small", "Parakeet Small", "English. A quarter of the download and several times faster. Good for older computers.", ["en"], 108_035_095, 136_490_421, 5, 4),
    model("whisper-turbo", "Whisper Turbo", "More languages, including Chinese, Japanese, Hindi and Arabic. Slow without a fast computer.", WHISPER, 563_790_207, 1_036_613_791, 1, 4),
    model("whisper-base-en", "Whisper Base", "English. An older model for computers that cannot run the others.", ["en"], 208_576_005, 160_626_066, 3, 2),
  ];
  if (ready) {
    models[0] = { ...models[0]!, state: "ready", active: true };
    models[2] = { ...models[2]!, state: "ready" };
  }
  return models;
}

export const UTTERANCES = [
  "let's um meet at three thirty on wednesday and bring the uh the printed copy",
  "i read the draft last night comma it's nearly there new line two small changes and then we can send it",
  "tell them the parcel comes on monday actually tuesday and someone has to sign for it",
];
