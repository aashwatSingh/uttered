import { useEffect, useId, useMemo, useState, type FormEvent } from "react";
import { api, errorMessage } from "../lib/api";
import { useApp, useDelayed } from "../lib/store";
import type { AppOverride, Category, Tone, ToneCategory } from "../lib/types";
import { Button, Field, Pick, Select } from "../ui/controls";
import { useWay } from "../ui/Glide";

export const CATEGORIES: { value: ToneCategory; label: string; about: string; sample: string }[] = [
  {
    value: "personal",
    label: "Messages",
    about: "Chats with people you know, such as WhatsApp, Signal or Telegram.",
    sample: "Hey, um, are we still on for Saturday? I was thinking seven at the noodle place.",
  },
  {
    value: "work",
    label: "Work",
    about: "Work chat and documents, such as Slack, Teams or Word.",
    sample: "Quick update. The, uh, the build is green and I will merge it after lunch, unless anyone objects.",
  },
  {
    value: "email",
    label: "Email",
    about: "Outlook, Thunderbird, Gmail and other mail.",
    sample: "Thanks for sending the draft. Um, I read it last night, and I only have two small changes.",
  },
  {
    value: "other",
    label: "Everywhere else",
    about: "Any app that is not on a list.",
    sample: "The talk is at two, actually three, and the room is on the second floor.",
  },
];
const TONES: { value: Tone; label: string }[] = [
  { value: "formal", label: "Proper" },
  { value: "casual", label: "Relaxed" },
  { value: "veryCasual", label: "Lowercase" },
];
const CATEGORY_NAMES: { value: Category; label: string }[] = [
  { value: "personal", label: "Messages" },
  { value: "work", label: "Work" },
  { value: "email", label: "Email" },
  { value: "code", label: "Code, no style" },
  { value: "other", label: "Everywhere else" },
];

export function Styles() {
  const { settings, change } = useApp();
  const [category, setCategory] = useState<ToneCategory>("personal");
  const about = CATEGORIES.find((c) => c.value === category)!;
  const way = useWay(category, CATEGORIES.indexOf(about));
  return (
    <>
      <h1>Styles</h1>
      <p className="lede">Write to a friend and to a client in different voices, without thinking about it.</p>
      <div className="style-pick">
        <Pick label="Where you are writing" value={category} options={CATEGORIES} onChange={setCategory} />
        <p className="hint">{about.about}</p>
      </div>
      <Tones key={category} way={way} category={category} sample={about.sample} tone={settings.styles[category]} onChange={(tone) => void change({ styles: { [category]: tone } })} />
      <Overrides list={settings.appOverrides} onChange={(appOverrides) => change({ appOverrides })} />
    </>
  );
}

function Tones({ way, category, sample, tone, onChange }: { way: number; category: ToneCategory; sample: string; tone: Tone; onChange: (tone: Tone) => void }) {
  const { settings } = useApp();
  const [raw, setRaw] = useState(sample);
  const [results, setResults] = useState<Partial<Record<Tone, string>>>({});
  const [error, setError] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  const name = useId();
  const slow = useDelayed(!Object.keys(results).length && !error);
  const cleanup = settings.cleanup;

  useEffect(() => {
    let live = true;
    const timer = setTimeout(
      () => {
        if (!raw.trim()) return setResults({ formal: "", casual: "", veryCasual: "" });
        Promise.all(TONES.map((t) => api.previewCleanup(raw, category, t.value))).then(
          ([formal, casual, veryCasual]) => {
            if (!live) return;
            setResults({ formal: formal!.text, casual: casual!.text, veryCasual: veryCasual!.text });
            setError(null);
          },
          (reason) => live && setError(errorMessage(reason)),
        );
      },
      raw === sample ? 0 : 160,
    );
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [raw, sample, category, cleanup, round]);

  return (
    <div className="tones" data-way={way || undefined}>
      <div className="tone-said said">
        <label htmlFor={`${name}-raw`}>You say</label>
        <textarea id={`${name}-raw`} className="bare" value={raw} maxLength={600} spellCheck={false} onChange={(ev) => setRaw(ev.target.value)} />
        {raw !== sample && (
          <Button small look="quiet" onClick={() => setRaw(sample)}>
            Put the example back
          </Button>
        )}
      </div>
      <fieldset className="tone-list">
        <legend className="sr">How it is written</legend>
        {error ? (
          <div className="tone written">
            <p role="alert">{error}</p>
            <Button small onClick={() => setRound(round + 1)}>
              Try again
            </Button>
          </div>
        ) : (
          TONES.map((t) => (
            <label key={t.value} className="tone written" data-on={t.value === tone || undefined}>
              <input type="radio" name={name} value={t.value} checked={t.value === tone} onChange={() => onChange(t.value)} />
              <span className="tone-name">
                <i className="radio" aria-hidden="true" />
                {t.label}
              </span>
              <span className="tone-text" dir="auto">
                {results[t.value] ?? (slow ? "…" : "\u00a0")}
              </span>
            </label>
          ))
        )}
      </fieldset>
    </div>
  );
}

function Overrides({ list, onChange }: { list: AppOverride[]; onChange: (list: AppOverride[]) => Promise<boolean> }) {
  const [app, setApp] = useState("");
  const [category, setCategory] = useState<Category>("work");
  const [error, setError] = useState<string | null>(null);
  const [recent, setRecent] = useState<string[]>([]);
  const options = useId();
  useEffect(() => {
    let live = true;
    api.listHistory("", null, 200).then(
      (page) => live && setRecent([...new Set(page.entries.map((e) => e.app).filter((a): a is string => Boolean(a)))]),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, []);
  const sorted = useMemo(() => [...list].sort((a, b) => a.app.localeCompare(b.app)), [list]);
  const suggestions = recent.filter((r) => !list.some((o) => o.app.toLowerCase() === r.toLowerCase()));

  const add = async (ev: FormEvent) => {
    ev.preventDefault();
    const name = app.trim();
    if (!name) return setError("Type the name of an app.");
    if (list.some((o) => o.app.toLowerCase() === name.toLowerCase())) return setError(`${name} is on the list already.`);
    if (await onChange([...list, { app: name, category }])) setApp("");
  };

  return (
    <section className="block" aria-labelledby={`${options}-title`}>
      <h2 id={`${options}-title`}>Your own rules</h2>
      <p className="hint">Uttered knows most apps by name. Put one here if it guesses wrong.</p>
      <div className="panel">
        {sorted.length > 0 && (
          <ul className="lines">
            {sorted.map((o) => (
              <li key={o.app} className="line">
                <div className="line-main">
                  <b>{o.app}</b>
                </div>
                <div className="line-select">
                  <Select label={`Style for ${o.app}`} value={o.category} options={CATEGORY_NAMES} onChange={(value) => void onChange(list.map((x) => (x.app === o.app ? { ...x, category: value } : x)))} />
                </div>
                <Button small look="quiet" aria-label={`Remove ${o.app}`} onClick={() => void onChange(list.filter((x) => x.app !== o.app))}>
                  Remove
                </Button>
              </li>
            ))}
          </ul>
        )}
        <form className="rule-form" onSubmit={(ev) => void add(ev)}>
          <Field label="App" value={app} list={`${options}-apps`} maxLength={80} spellCheck={false} placeholder="Figma" error={error} onChange={(ev) => (setApp(ev.target.value), setError(null))} />
          <datalist id={`${options}-apps`}>
            {suggestions.map((s) => (
              <option key={s} value={s} />
            ))}
          </datalist>
          <div className="field">
            <span className="label">Write as</span>
            <Select label="Style for the new app" value={category} options={CATEGORY_NAMES} onChange={setCategory} />
          </div>
          <Button type="submit">Add</Button>
        </form>
      </div>
    </section>
  );
}
