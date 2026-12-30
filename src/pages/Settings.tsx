import { useCallback, useEffect, useId, useMemo, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { api, errorMessage } from "../lib/api";
import { useApp, useDelayed, usePermissionWatch, useResource, forgetLists } from "../lib/store";
import { languageName, bytes } from "../lib/format";
import { allLanguages } from "../lib/language";
import { hrefFor, useRoute } from "../lib/route";
import { addressProblem, hostOf, isLocal } from "../lib/address";
import { toast } from "../lib/toast";
import type { CleanupLevel, HistoryKeep, Platform, PolishProvider, PolishTest, Settings, Theme } from "../lib/types";
import { Button, Field, Keys, Pick, Select, Switch } from "../ui/controls";
import { Confirm } from "../ui/Dialog";
import { Glide } from "../ui/Glide";
import { MicTest } from "../ui/MicTest";
import { MicHelp } from "../ui/MicHelp";
import { Models, WrongLanguage } from "../ui/Models";
import { ShortcutField } from "../ui/ShortcutField";

const SECTIONS = [
  ["shortcuts", "Shortcuts"],
  ["microphone", "Microphone"],
  ["models", "Speech model"],
  ["cleanup", "Clean-up"],
  ["polish", "AI polish"],
  ["bar", "Bar and sounds"],
  ["privacy", "Privacy"],
  ["app", "App"],
  ["about", "About"],
] as const;
type SectionId = (typeof SECTIONS)[number][0];

export function SettingsPage() {
  const { part } = useRoute();
  const [active, setActive] = useState<SectionId>("shortcuts");

  const { models } = useApp();
  const settled = models !== null;
  const moved = useRef<string | null>(null);
  // Coming from another page starts at the asked part. From then on the page glides there.
  const here = useRef(false);
  // What was clicked stays marked until the person scrolls, also where the page ends before it reaches the top.
  const chosen = useRef(false);
  const reveal = useCallback((id: string, glide: boolean) => {
    const section = document.getElementById(`s-${id}`);
    if (!section) return;
    const calm = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    chosen.current = true;
    setActive(id as SectionId);
    section.scrollIntoView({ block: "start", behavior: glide && !calm ? "smooth" : "auto" });
    section.querySelector<HTMLElement>("h2")?.focus({ preventScroll: true });
  }, []);

  // Go to the asked part. Lists above it may still be loading, so go again once they are in,
  // unless the person has started to scroll for themselves.
  useEffect(() => {
    const glide = here.current;
    here.current = settled;
    if (!part || moved.current === part) return;
    reveal(part, glide);
    const mine = () => (moved.current = part);
    if (settled) mine();
    const events = ["wheel", "keydown", "pointerdown"] as const;
    events.forEach((e) => window.addEventListener(e, mine, { once: true, passive: true }));
    return () => events.forEach((e) => window.removeEventListener(e, mine));
  }, [part, settled, reveal]);
  useEffect(() => {
    if (part !== moved.current) moved.current = null;
  }, [part]);

  useEffect(() => {
    let raf = 0;
    const read = () => {
      raf = 0;
      if (chosen.current) return;
      const sections = [...document.querySelectorAll<HTMLElement>(".setting-section")];
      const end = window.innerHeight + window.scrollY >= document.documentElement.scrollHeight - 4;
      const line = window.innerHeight * 0.35;
      const at = end ? sections[sections.length - 1] : (sections.filter((el) => el.getBoundingClientRect().top <= line).pop() ?? sections[0]);
      if (at) setActive(at.id.slice(2) as SectionId);
    };
    const queue = () => (raf ||= requestAnimationFrame(read));
    queue();
    window.addEventListener("scroll", queue, { passive: true });
    window.addEventListener("resize", queue);
    const byHand = () => (chosen.current = false);
    const hands = ["wheel", "touchmove", "keydown", "pointerdown"] as const;
    hands.forEach((e) => window.addEventListener(e, byHand, { passive: true }));
    return () => {
      hands.forEach((e) => window.removeEventListener(e, byHand));
      cancelAnimationFrame(raf);
      window.removeEventListener("scroll", queue);
      window.removeEventListener("resize", queue);
    };
  }, []);

  return (
    <div className="settings">
      <aside>
        <h1>Settings</h1>
        <nav aria-label="Settings sections">
          <ul>
            <Glide as="li" to="[aria-current]" on={active} />
            {SECTIONS.map(([id, name]) => (
              <li key={id}>
                {/* The address does not change when it is the same part again, so go there by hand. */}
                <a href={hrefFor("settings", id)} aria-current={active === id ? "true" : undefined} onClick={() => id === part && reveal(id, true)}>
                  {name}
                </a>
              </li>
            ))}
          </ul>
        </nav>
      </aside>
      <div className="setting-sections">
        <Shortcuts />
        <Microphone />
        <Section id="models" title="Speech model" about="This turns your voice into words. It runs on this computer and works without the internet.">
          <Models />
          <Language />
        </Section>
        <Cleanup />
        <Polish />
        <BarAndSounds />
        <Privacy />
        <AppSection />
        <About />
      </div>
    </div>
  );
}

function Section({ id, title, about, children }: { id: SectionId; title: string; about?: ReactNode; children: ReactNode }) {
  return (
    <section className="setting-section" id={`s-${id}`} aria-labelledby={`s-${id}-title`}>
      <h2 id={`s-${id}-title`} tabIndex={-1}>
        {title}
      </h2>
      {about && <p className="hint section-about">{about}</p>}
      <div className="setting-rows">{children}</div>
    </section>
  );
}

interface RowProps {
  title: string;
  about?: ReactNode;
  /** Put the control under the words instead of beside them. */
  tall?: boolean;
  children: ReactNode;
}

function Row({ title, about, tall, children }: RowProps) {
  return (
    <div className="setting" data-tall={tall || undefined}>
      <div className="setting-say">
        <h3>{title}</h3>
        {about && <p className="hint">{about}</p>}
      </div>
      <div className="setting-do">{children}</div>
    </div>
  );
}

function Toggle({ title, about, on, disabled, onChange }: { title: string; about?: ReactNode; on: boolean; disabled?: boolean; onChange: (on: boolean) => void }) {
  const id = useId();
  return (
    <div className="setting setting-toggle" data-off={disabled || undefined}>
      <div className="setting-say">
        <h3>{title}</h3>
        {about && (
          <p className="hint" id={id}>
            {about}
          </p>
        )}
      </div>
      <div className="setting-do">
        <Switch on={on} label={title} describedBy={about ? id : undefined} disabled={disabled} onChange={onChange} />
      </div>
    </div>
  );
}

function Shortcuts() {
  const { settings, permissions, change } = useApp();
  return (
    <Section id="shortcuts" title="Shortcuts" about="They work in every app, even when this window is closed.">
      <Row title="Hold to talk" about="Hold while you speak and let go to write.">
        <ShortcutField slot="hold" label="hold to talk" />
      </Row>
      <Row title="Hands-free" about="Press once to start and again to finish.">
        <ShortcutField slot="handsFree" label="hands-free" />
      </Row>
      <Toggle
        title="Double tap for hands-free"
        about={
          <>
            Tap <Keys shortcut={settings.shortcuts.hold} platform={permissions.platform} /> twice quickly instead of holding it.
          </>
        }
        on={settings.doubleTapHandsFree}
        onChange={(doubleTapHandsFree) => void change({ doubleTapHandsFree })}
      />
      <Row title="Command" about="Select text, hold this and say how to change it. Needs an AI provider.">
        <ShortcutField slot="command" label="command" />
      </Row>
      <Row title="Paste last" about="Write your last dictation again, wherever the cursor is.">
        <ShortcutField slot="pasteLast" label="paste last" />
      </Row>
      <Row title="Cancel" about="Only listened for while you are dictating.">
        <ShortcutField slot="cancel" label="cancel" />
      </Row>
    </Section>
  );
}

function Microphone() {
  const { settings, permissions, change } = useApp();
  const mics = useResource("microphones", api.listMicrophones);
  usePermissionWatch();
  const list = mics.data ?? [];
  const chosen = list.find((m) => m.id === settings.microphoneId);
  const current = chosen ?? list.find((m) => m.isDefault);
  const missing = Boolean(mics.data && settings.microphoneId && !chosen);
  const options = useMemo(() => {
    const standard = list.find((m) => m.isDefault);
    return [
      { value: "", label: standard ? `Same as ${systemName(permissions.platform)}: ${standard.name}` : `Same as ${systemName(permissions.platform)}` },
      ...list.map((m) => ({ value: m.id, label: m.bluetooth ? `${m.name}, Bluetooth` : m.name })),
      ...(missing ? [{ value: settings.microphoneId!, label: "Your chosen microphone (not connected)" }] : []),
    ];
  }, [list, missing, settings.microphoneId, permissions.platform]);

  return (
    <Section id="microphone" title="Microphone">
      {(permissions.microphone === "denied" || permissions.accessibility === "denied") && <MicHelp />}
      <Row
        title="Which one"
        tall
        about={
          mics.error
            ? mics.error
            : mics.data && !list.length
              ? "No microphone found. Plug one in and it will show up here."
              : missing
                ? "The one you chose is not connected, so the default is used until it is back."
                : current?.bluetooth
                  ? "Bluetooth headsets take a moment to start and sound less clear. A built-in or wired one usually works better."
                  : undefined
        }
      >
        <div className="pair-controls">
          <Select label="Microphone" value={settings.microphoneId ?? ""} options={options} disabled={!mics.data} onChange={(id) => void change({ microphoneId: id || null })} />
          <Button look="quiet" small onClick={mics.reload}>
            Look again
          </Button>
        </div>
        <MicTest micId={settings.microphoneId} />
      </Row>
      <Toggle
        title="Keep the microphone ready"
        about={`Catches words said the instant you press the key. The microphone then stays open all the time, and ${systemName(permissions.platform)} will show it as in use. Never done with Bluetooth.`}
        on={settings.keepMicReady}
        onChange={(keepMicReady) => void change({ keepMicReady })}
      />
    </Section>
  );
}

const systemName = (platform: Platform) => (platform === "windows" ? "Windows" : platform === "macos" ? "macOS" : "the system");

function Language() {
  const { settings, models, change } = useApp();
  const active = models?.find((m) => m.active && m.state === "ready");
  const { language } = settings;
  const options = useMemo(() => {
    const list = [{ value: "auto", label: languageName("auto") }, ...allLanguages(models ?? [])];
    if (!list.some((o) => o.value === language)) list.push({ value: language, label: languageName(language) });
    return list;
  }, [models, language]);
  const only = active?.languages.length === 1 ? languageName(active.languages[0]!) : null;
  return (
    <>
      <Row
        title="Language"
        about={
          language !== "auto"
            ? "What you speak. Pick “Detect automatically” if you switch between languages."
            : only
              ? `${active!.name} only knows ${only}, so there is nothing to detect.`
              : "Pick yours if it guesses wrong."
        }
      >
        <Select label="Language" value={language} options={options} disabled={!models} onChange={(value) => void change({ language: value })} />
      </Row>
      <WrongLanguage />
    </>
  );
}

const LEVELS: { value: CleanupLevel; label: string; about: string }[] = [
  { value: "none", label: "Off", about: "Exactly what was heard. Your dictionary and snippets still apply." },
  { value: "light", label: "Tidy", about: "Fixes slips and follows spoken punctuation. Your wording stays yours." },
  { value: "medium", label: "Smooth", about: "Tidy, and AI polish may smooth a clumsy sentence." },
  { value: "high", label: "Rewrite", about: "Tidy, and AI polish may shorten and rearrange." },
];
const SAMPLE = "so um can we meet at two actually three question mark i have two things first the budget and second the the new logo";

function Cleanup() {
  const { settings, change } = useApp();
  const { cleanup, polish } = settings;
  const [raw, setRaw] = useState(SAMPLE);
  const [result, setResult] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [again, setAgain] = useState(0);
  const id = useId();
  useEffect(() => {
    let live = true;
    const timer = setTimeout(() => {
      api.previewCleanup(raw, "other").then(
        (r) => {
          if (!live) return;
          setResult(r.text);
          setError(null);
        },
        (reason) => live && setError(errorMessage(reason)),
      );
    }, 120);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [raw, cleanup, again]);

  const off = cleanup.level === "none";
  const needsPolish = cleanup.level === "medium" || cleanup.level === "high";
  const set = (patch: Partial<Settings["cleanup"]>) => void change({ cleanup: patch });
  return (
    <Section id="cleanup" title="Clean-up" about="How far the written version may drift from what you said.">
      <Row
        title="How much"
        tall
        about={
          <>
            {LEVELS.find((l) => l.value === cleanup.level)?.about}
            {needsPolish && (
              <>
                {" "}
                Only works with <a href={hrefFor("settings", "polish")}>AI polish</a> on{polish.enabled ? "." : ". It is off, so for now this does the same as Tidy."}
              </>
            )}
          </>
        }
      >
        <Pick label="How much to clean up" value={cleanup.level} options={LEVELS} onChange={(level) => set({ level })} />
        <div className="live">
          <div className="sheet said">
            <label htmlFor={`${id}-raw`}>You say</label>
            <textarea id={`${id}-raw`} className="bare" rows={5} maxLength={1000} spellCheck={false} value={raw} onChange={(ev) => setRaw(ev.target.value)} />
          </div>
          <div className="sheet written">
            <h4>Written</h4>
            {error ? (
              <p role="alert">
                {error}{" "}
                <Button small onClick={() => setAgain(again + 1)}>
                  Try again
                </Button>
              </p>
            ) : (
              <p className="live-text" dir="auto" role="status">
                {result ?? "\u00a0"}
              </p>
            )}
          </div>
        </div>
      </Row>
      <Toggle title="Leave out um and uh" about="Stutters such as “the the” too." on={cleanup.removeFillers} disabled={off} onChange={(removeFillers) => set({ removeFillers })} />
      <Toggle title="Follow corrections" about="“At two, actually three” is written as “at 3”. “Scratch that” drops the sentence before it." on={cleanup.backtrack} disabled={off} onChange={(backtrack) => set({ backtrack })} />
      <Toggle title="Make lists" about="“First, second, third” becomes a numbered list." on={cleanup.lists} disabled={off} onChange={(lists) => set({ lists })} />
      <Toggle title="Spoken punctuation" about="Say “comma”, “question mark” or “new line”." on={cleanup.spokenPunctuation} disabled={off} onChange={(spokenPunctuation) => set({ spokenPunctuation })} />
      <Toggle title="Write numbers as digits" about="From 10 up, and for times, dates and money." on={cleanup.numbers} disabled={off} onChange={(numbers) => set({ numbers })} />
      <Toggle title="“Press enter” sends" about="When those are your last words, Uttered presses Enter after writing. Handy in chats." on={cleanup.pressEnterCommand} disabled={off} onChange={(pressEnterCommand) => set({ pressEnterCommand })} />
    </Section>
  );
}

const PROVIDERS: Record<PolishProvider, { label: string; baseUrl: string; model: string; key: boolean }> = {
  ollama: { label: "Ollama", baseUrl: "http://localhost:11434", model: "llama3.2", key: false },
  openai: { label: "OpenAI", baseUrl: "https://api.openai.com/v1", model: "", key: true },
  anthropic: { label: "Anthropic", baseUrl: "https://api.anthropic.com", model: "", key: true },
  custom: { label: "Another", baseUrl: "", model: "", key: true },
};

function Polish() {
  const { settings, change } = useApp();
  const { polish } = settings;
  const [url, setUrl] = useState(polish.baseUrl);
  const [model, setModel] = useState(polish.model);
  const [key, setKey] = useState("");
  const [savingKey, setSavingKey] = useState(false);
  const [keyError, setKeyError] = useState<string | null>(null);
  const [testing, setTesting] = useState(false);
  const [result, setResult] = useState<PolishTest | null>(null);
  const [asking, setAsking] = useState(false);
  const provider = PROVIDERS[polish.provider];
  // Set when a new provider or host has just turned polish off, so the page can say so.
  const [moved, setMoved] = useState<"provider" | "address" | null>(null);

  useEffect(() => setUrl(polish.baseUrl), [polish.baseUrl]);
  useEffect(() => setModel(polish.model), [polish.model]);
  useEffect(() => setResult(null), [polish.provider, polish.baseUrl, polish.model, polish.hasKey]);

  const urlError = url.trim() ? addressProblem(url.trim()) : null;
  // Ollama, OpenAI and Anthropic have a built-in address to fall back on. Another has none.
  const blocked = polish.baseUrl || polish.provider === "custom" ? addressProblem(polish.baseUrl) : null;
  const host = hostOf(polish.baseUrl);
  const local = isLocal(polish.baseUrl);

  // The backend turns polish off and forgets the key for a new host. Say so, and drop a half typed key.
  const leaving = (why: "provider" | "address") => {
    setKey("");
    setKeyError(null);
    if (polish.enabled || polish.hasKey) setMoved(why);
  };
  const choose = (next: PolishProvider) => {
    const p = PROVIDERS[next];
    leaving("provider");
    void change({ polish: { provider: next, baseUrl: p.baseUrl, model: p.model } });
  };
  const saveKey = async (value: string | null) => {
    setSavingKey(true);
    setKeyError(null);
    try {
      await api.setPolishKey(value);
      setKey("");
      toast({ text: value ? "Key saved in your system’s password store." : "Key removed." });
    } catch (error) {
      setKeyError(errorMessage(error));
    } finally {
      setSavingKey(false);
    }
  };
  const test = async () => {
    setTesting(true);
    setResult(null);
    try {
      setResult(await api.testPolish());
    } catch (error) {
      setResult({ ok: false, ms: 0, message: errorMessage(error) });
    } finally {
      setTesting(false);
    }
  };

  return (
    <Section id="polish" title="AI polish" about="A language model can tidy what the built-in rules cannot, and carry out spoken commands. While it is off, your words never leave this computer.">
      <Toggle
        title="Use AI polish"
        about={
          <>
            {local ? (
              <>
                {polish.enabled ? "Each dictation goes" : "When on, each dictation goes"} to the model on this computer, with your dictionary and the kind of app you are in. With a command, the text you selected goes too. Nothing is sent over the internet.
              </>
            ) : (
              <>
                {polish.enabled ? "Each dictation is sent" : "When on, each dictation is sent"} to {host ? <b>{host}</b> : "the address below"}: the words you said, your dictionary and the kind of app you are in. With a command, the text you selected is sent too. Sound recordings never are.
              </>
            )}
            {blocked && !polish.enabled && <> {blocked}</>}
            {moved && !polish.enabled && (
              <b role="status" className="polish-moved">
                AI polish is off{provider.key || moved === "address" ? " and the saved key was removed" : ""}, because the {moved} changed.
                {provider.key && !polish.hasKey ? ` Add the key for ${host ?? "the new address"}, then turn it on again.` : " Turn it on again when you are ready."}
              </b>
            )}
          </>
        }
        on={polish.enabled}
        disabled={Boolean(blocked) && !polish.enabled}
        onChange={(on) => (on && !local ? setAsking(true) : void change({ polish: { enabled: on } }))}
      />
      <Row title="Provider" tall about={polish.provider === "ollama" ? "Ollama is free and runs models on your own computer. Install it from ollama.com first." : polish.provider === "custom" ? "Anything that speaks the OpenAI format." : undefined}>
        <Pick label="Provider" value={polish.provider} options={(Object.keys(PROVIDERS) as PolishProvider[]).map((value) => ({ value, label: PROVIDERS[value].label }))} onChange={choose} />
        <div className="polish-form">
          <Field
            label="Address"
            mono
            value={url}
            spellCheck={false}
            inputMode="url"
            placeholder="https://"
            error={urlError}
            onChange={(ev) => setUrl(ev.target.value)}
            onBlur={() => {
              const next = url.trim();
              if (next === polish.baseUrl || (next && urlError)) return;
              if (hostOf(next) !== host) leaving("address");
              void change({ polish: { baseUrl: next } });
            }}
          />
          <Field label="Model" mono value={model} spellCheck={false} placeholder="Name of the model" onChange={(ev) => setModel(ev.target.value)} onBlur={() => model.trim() !== polish.model && void change({ polish: { model: model.trim() } })} />
          {provider.key && (
            <form
              className="key-form"
              onSubmit={(ev) => {
                ev.preventDefault();
                if (key.trim()) void saveKey(key.trim());
              }}
            >
              <Field
                label="API key"
                type="password"
                mono
                value={key}
                spellCheck={false}
                autoComplete="off"
                placeholder={polish.hasKey ? "Saved. Type a new one to replace it" : "Paste it here"}
                error={keyError}
                hint="Kept in your system’s password store, never in a file."
                onChange={(ev) => setKey(ev.target.value)}
              />
              {key.trim() ? (
                <Button type="submit" busy={savingKey}>
                  Save key
                </Button>
              ) : (
                polish.hasKey && (
                  <Button look="quiet" busy={savingKey} onClick={() => void saveKey(null)}>
                    Remove key
                  </Button>
                )
              )}
            </form>
          )}
        </div>
        <div className="polish-test">
          <Button small busy={testing} disabled={Boolean(blocked) || !host} onClick={() => void test()}>
            Test it
          </Button>
          <p className={result && !result.ok ? "wrong" : "hint"} role="status">
            {testing ? "Asking…" : result ? `${result.message}${result.ok ? ` It took ${(result.ms / 1000).toFixed(1)} seconds.` : ""}` : ""}
          </p>
        </div>
      </Row>
      <Row title="Wait at most" about="After this the plain version is written instead.">
        <Select
          label="Longest wait for AI polish"
          value={String(polish.timeoutMs)}
          options={withCurrent([3000, 5000, 8000, 15000, 30000], polish.timeoutMs).map((ms) => ({ value: String(ms), label: `${ms / 1000} seconds` }))}
          onChange={(ms) => void change({ polish: { timeoutMs: Number(ms) } })}
        />
      </Row>
      {asking && (
        <Confirm
          title="Send your words to a server?"
          text={
            <>
              Each dictation will go to <b>{host ?? "the address you add"}</b>: the words you said, your dictionary and the kind of app you are in. With a command, the text you selected goes too. Their own privacy terms apply. Sound recordings stay on this computer.
            </>
          }
          confirm="Turn it on"
          cancel="Not now"
          onClose={() => setAsking(false)}
          onConfirm={() => {
            setAsking(false);
            setMoved(null);
            void change({ polish: { enabled: true } });
          }}
        />
      )}
    </Section>
  );
}

const withCurrent = (list: number[], value: number) => (list.includes(value) ? list : [...list, value].sort((a, b) => a - b));

function BarAndSounds() {
  const { settings, change } = useApp();
  const [volume, setVolume] = useState(settings.soundVolume);
  useEffect(() => setVolume(settings.soundVolume), [settings.soundVolume]);
  const percent = Math.round(volume * 100);
  const commit = () => volume !== settings.soundVolume && void change({ soundVolume: volume });
  return (
    <Section id="bar" title="Bar and sounds">
      <Row title="Show the bar" about="The small floating bar that shows when Uttered is listening.">
        <Pick
          label="Show the bar"
          value={settings.bar.visible}
          options={[
            { value: "always", label: "Always" },
            { value: "whileDictating", label: "While dictating" },
          ]}
          onChange={(visible) => void change({ bar: { visible } })}
        />
      </Row>
      <Row title="Where">
        <Pick
          label="Where the bar sits"
          value={settings.bar.position}
          options={[
            { value: "bottom", label: "Bottom" },
            { value: "top", label: "Top" },
          ]}
          onChange={(position) => void change({ bar: { position } })}
        />
      </Row>
      <Toggle title="Sounds" about="A short sound when listening starts and when the text is in." on={settings.sounds} onChange={(sounds) => void change({ sounds })} />
      <Toggle
        title="Quiet during calls"
        about="No sounds while another app is using the microphone, so the others don’t hear them."
        on={settings.quietInCalls}
        disabled={!settings.sounds}
        onChange={(quietInCalls) => void change({ quietInCalls })}
      />
      <Row title="Volume">
        <div className="volume">
          <input
            type="range"
            className="range"
            min={0}
            max={100}
            step={5}
            value={percent}
            disabled={!settings.sounds}
            aria-label="Sound volume"
            aria-valuetext={`${percent} percent`}
            style={{ "--fill": `${percent}%` } as CSSProperties}
            onChange={(ev) => setVolume(Number(ev.target.value) / 100)}
            onPointerUp={commit}
            onKeyUp={commit}
            onBlur={commit}
          />
          <span className="mono muted">{percent}%</span>
        </div>
      </Row>
      <Toggle title="Pause music while I talk" about="Only what is playing is paused, and only that starts again." on={settings.pauseMedia} onChange={(pauseMedia) => void change({ pauseMedia })} />
    </Section>
  );
}

const KEEP: { value: HistoryKeep; label: string }[] = [
  { value: "forever", label: "Until I delete it" },
  { value: "30d", label: "30 days" },
  { value: "24h", label: "24 hours" },
  { value: "never", label: "Do not keep it" },
];

function Privacy() {
  const { settings, change } = useApp();
  const { history } = settings;
  const [asking, setAsking] = useState<"clear" | HistoryKeep | null>(null);
  const [busy, setBusy] = useState(false);
  const [exporting, setExporting] = useState(false);
  const rank = (k: HistoryKeep) => KEEP.findIndex((x) => x.value === k);
  const keep = (value: HistoryKeep) => {
    // Off doesn't mean empty: after a damaged settings file older entries are still there, and a
    // time limit would delete them. Only "Until I delete it" is sure to delete nothing.
    const mayDelete = value !== "forever" && (history.keep === "never" || rank(value) > rank(history.keep));
    if (mayDelete) setAsking(value);
    else void change({ history: { keep: value } });
  };

  const clear = async () => {
    setBusy(true);
    try {
      await api.clearHistory();
      forgetLists();
      toast({ text: "History cleared, with its recordings." });
      setAsking(null);
    } catch (error) {
      toast({ text: errorMessage(error), tone: "problem" });
    } finally {
      setBusy(false);
    }
  };
  const exportAll = async () => {
    setExporting(true);
    try {
      const path = await api.exportData();
      if (path) toast({ text: `Saved to ${path}`, ms: 7000 });
    } catch (error) {
      toast({ text: errorMessage(error), tone: "problem" });
    } finally {
      setExporting(false);
    }
  };

  return (
    <Section
      id="privacy"
      title="Privacy"
      about={
        <>
          Your voice is turned into text on this computer and is never uploaded. Uttered goes online only to download a speech model, to look for a new version if you allow it, and for AI polish if you turn it on. It collects nothing about you.
        </>
      }
    >
      <Row title="Keep history for" about="What you said and what was written, in a file only you can read.">
        <Select label="Keep history for" value={history.keep} options={KEEP} onChange={keep} />
      </Row>
      <Toggle
        title="Keep recordings too"
        about={history.keep === "never" ? "Nothing is kept while history is off." : "Lets you transcribe again if something went wrong. Removed after 14 days, or sooner if they pass 500 MB."}
        on={history.keepAudio && history.keep !== "never"}
        disabled={history.keep === "never"}
        onChange={(keepAudio) => void change({ history: { keepAudio } })}
      />
      <Toggle title="Put my clipboard back" about="Uttered writes by pasting. This restores what you had copied before." on={settings.restoreClipboard} onChange={(restoreClipboard) => void change({ restoreClipboard })} />
      <Row title="Save a copy" about="History, dictionary, snippets, notes and settings in one JSON file. API keys are left out.">
        <Button small busy={exporting} onClick={() => void exportAll()}>
          Export
        </Button>
      </Row>
      <Row title="Clear history" about="Removes every entry and recording. Your dictionary, snippets and notes stay.">
        <Button small onClick={() => setAsking("clear")}>
          Clear
        </Button>
      </Row>
      {asking === "clear" && <Confirm title="Clear all history?" text="Every entry and every recording will be deleted from this computer. This cannot be undone." confirm="Clear history" busy={busy} onConfirm={() => void clear()} onClose={() => setAsking(null)} />}
      {asking && asking !== "clear" && (
        <Confirm
          title={asking === "never" ? "Stop keeping history?" : "Keep less history?"}
          text={asking === "never" ? "What is there now will be deleted, and new dictations will not be kept. If the text lands in the wrong place, you cannot look it up here." : `Entries older than ${KEEP[rank(asking)]!.label} will be deleted now. This cannot be undone.`}
          confirm={asking === "never" ? "Delete and stop" : "Delete older ones"}
          onConfirm={() => {
            void change({ history: { keep: asking } });
            setAsking(null);
          }}
          onClose={() => setAsking(null)}
        />
      )}
    </Section>
  );
}

const THEMES: { value: Theme; label: string }[] = [
  { value: "system", label: "Same as system" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
];

function AppSection() {
  const { settings, permissions, change } = useApp();
  return (
    <Section id="app" title="App">
      <Row title="Appearance">
        <Pick label="Appearance" value={settings.theme} options={THEMES} onChange={(theme) => void change({ theme })} />
      </Row>
      <Toggle title="Open when I sign in" about={permissions.platform === "windows" ? "Uttered starts quietly in the tray, next to the clock." : "Uttered starts quietly, ready for your shortcut."} on={settings.launchAtLogin} onChange={(launchAtLogin) => void change({ launchAtLogin })} />
      {permissions.platform === "macos" && <Toggle title="Show in the Dock" on={settings.showInDock} onChange={(showInDock) => void change({ showInDock })} />}
      <Updates />
      <Row title="Set up again" about="Go through the first steps once more. Nothing is deleted.">
        <Button small onClick={() => void change({ onboarded: false })}>
          Start
        </Button>
      </Row>
    </Section>
  );
}

function Updates() {
  const { settings, change } = useApp();
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState<ReactNode>(null);
  const slow = useDelayed(busy);
  const check = async () => {
    setBusy(true);
    try {
      const info = await api.checkForUpdates();
      setSaid(
        info.newer ? (
          <>
            Version {info.latest} is out.{" "}
            <a
              href={info.url}
              onClick={(ev) => {
                ev.preventDefault();
                api.openExternal(info.url).catch((error) => toast({ text: errorMessage(error), tone: "problem" }));
              }}
            >
              See what is new
            </a>
          </>
        ) : (
          `You have the newest version, ${info.current}.`
        ),
      );
    } catch (error) {
      setSaid(errorMessage(error));
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      <Toggle title="Check for new versions" about="Asks GitHub once a day for the latest version number. It sends nothing about you, and nothing is installed by itself." on={settings.checkForUpdates} onChange={(checkForUpdates) => void change({ checkForUpdates })} />
      <Row title="Check now" about={<span role="status">{slow ? "Asking GitHub…" : said}</span>}>
        <Button small busy={busy} onClick={() => void check()}>
          Check
        </Button>
      </Row>
    </>
  );
}

const REPO = "https://github.com/aashwatSingh/uttered";

function About() {
  const { info, models } = useApp();
  const open = (url: string) => (ev: React.MouseEvent) => {
    ev.preventDefault();
    api.openExternal(url).catch((error) => toast({ text: errorMessage(error), tone: "problem" }));
  };
  const copy = useCallback((text: string, what: string) => {
    api.copyText(text).then(
      () => toast({ text: `${what} copied.` }),
      (error) => toast({ text: errorMessage(error), tone: "problem" }),
    );
  }, []);
  const disk = (models ?? []).filter((m) => m.state === "ready").reduce((sum, m) => sum + m.diskBytes, 0);
  const box = useRef<HTMLDivElement>(null);
  return (
    <Section id="about" title="About">
      <div className="about" ref={box}>
        <p>
          Uttered {info.version}. Free, open source, MIT licence.{" "}
          <a href={REPO} onClick={open(REPO)}>
            Read the code
          </a>{" "}
          or{" "}
          <a href={`${REPO}/issues`} onClick={open(`${REPO}/issues`)}>
            report a problem
          </a>
          .
        </p>
        <dl className="facts-list">
          <div>
            <dt>Your data</dt>
            <dd>
              <code>{info.dataDir}</code>
              <Button small look="quiet" aria-label="Copy the data folder" onClick={() => copy(info.dataDir, "Folder")}>
                Copy
              </Button>
            </dd>
          </div>
          <div>
            <dt>Log</dt>
            <dd>
              <code>{info.logPath}</code>
              <Button small look="quiet" aria-label="Copy the log file location" onClick={() => copy(info.logPath, "Location")}>
                Copy
              </Button>
            </dd>
          </div>
          {disk > 0 && (
            <div>
              <dt>Speech models</dt>
              <dd>{bytes(disk)} on disk</dd>
            </div>
          )}
        </dl>
        <p className="hint">The log never holds your words. Text is set in Newsreader and IBM Plex Mono, both under the SIL Open Font License.</p>
      </div>
    </Section>
  );
}

