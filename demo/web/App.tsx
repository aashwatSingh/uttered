import { useEffect, useId, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { speechSupported, EXAMPLES, type Options, type Tone } from "./engine";
import type { EditKind } from "../../src/lib/types";
import { Edits, Pair } from "../../src/ui/Said";
import { MicIcon } from "../../src/ui/Icons";
import { Water } from "../../src/ui/Water";
import { Bar } from "./Bar";
import { Button, Pick, ThemeSwitch, Toggle } from "./controls";
import { Desk } from "./Desk";
import { APP_NAMES, Dictation, type AppId, type View } from "./dictation";
import { useHoldButton, useSpace } from "./hold";

const DOWNLOAD = "https://github.com/aashwatSingh/uttered/releases/latest/download/Uttered-Setup.exe";
const SOURCE = "https://github.com/aashwatSingh/uttered";
const APPS = (Object.keys(APP_NAMES) as AppId[]).map((value) => ({ value, label: APP_NAMES[value] }));
const TONES: { value: Tone; label: string }[] = [
  { value: "formal", label: "Proper" },
  { value: "casual", label: "Relaxed" },
  { value: "veryCasual", label: "Lowercase" },
];

type Machine = "windows" | "mac" | "phone" | "other";
function machine(): Machine {
  const ua = navigator.userAgent;
  if (/Android|iPhone|iPad|iPod|Mobile/.test(ua) || (/Macintosh/.test(ua) && navigator.maxTouchPoints > 1)) return "phone";
  return /Windows/.test(ua) ? "windows" : /Macintosh/.test(ua) ? "mac" : "other";
}
const HERE: Record<Machine, string> = {
  windows: "",
  mac: "You are on a Mac. Uttered is for Windows, so open this page on a Windows computer to install it.",
  phone: "Uttered is for Windows computers. It does not run on phones or tablets.",
  other: "Uttered is for Windows. The download is a Windows installer.",
};

export function App() {
  const [d] = useState(() => new Dictation());
  const view = useSyncExternalStore(d.subscribe, d.read);
  const [here] = useState(machine);
  const [touch] = useState(() => here === "phone" || window.matchMedia("(hover: none) and (pointer: coarse)").matches);
  const canTalk = speechSupported();
  const desk = useRef<HTMLDivElement>(null);
  useSpace(d);
  useEffect(() => {
    void d.load();
    void d.watchPermission();
  }, [d]);

  const play = (raw: string, app?: AppId, tidyFirst?: boolean) => {
    d.play(raw, app, tidyFirst);
    // On a small screen the windows can be out of sight by now.
    const box = desk.current?.getBoundingClientRect();
    if (box && box.bottom < window.innerHeight * 0.45) desk.current?.scrollIntoView({ block: "start", behavior: "smooth" });
  };

  return (
    <>
      <Water deep />
      <header className="nav">
        <nav aria-label="Uttered">
          <span className="wordmark">
            <img className="mark" src="./mark.svg" width="22" height="22" alt="" />
            Uttered
          </span>
          <a className="nav-link" href={SOURCE}>
            GitHub
          </a>
          <a className="btn btn-primary btn-small" href={DOWNLOAD}>
            <span>
              Download<span className="wide-only"> for Windows</span>
            </span>
          </a>
          <ThemeSwitch />
        </nav>
      </header>
      <main className="demo">
        <div className="intro">
          <h1>Hold, talk, let go.</h1>
          <p className="lede">Uttered is a dictation app for Windows. It types what you say, tidied up, wherever your cursor is.</p>
        </div>

        <div className="desk-pick">
          <Pick label="Write into" value={view.app} options={APPS} onChange={(app) => d.select(app)} />
        </div>
        <div ref={desk} className="desk-place">
          <Desk d={d} view={view} />
        </div>

        <div className="work">
          <section className="try" aria-label="Try it">
            {view.engine === "failed" ? (
              <div className="trouble" role="alert">
                <p>{view.engineError}</p>
                <Button small onClick={() => void d.load()}>
                  Try again
                </Button>
              </div>
            ) : canTalk ? (
              <Talk d={d} view={view} />
            ) : (
              <p className="no-speech">
                <b>This browser cannot turn speech into text.</b> Everything else works: pick an example, or type what you would say.
              </p>
            )}
            <Loading on={view.engine === "loading"} />
            <div className="examples" data-strong={!canTalk || Boolean(view.trouble) || undefined}>
              <h2 id="examples">{canTalk && !view.trouble ? "Or play an example" : "Play an example"}</h2>
              <ul aria-labelledby="examples">
                {EXAMPLES.map((e) => (
                  <li key={e.id}>
                    <Button small disabled={view.engine !== "ready"} onClick={() => play(e.said, e.app, true)}>
                      {e.title}
                    </Button>
                  </li>
                ))}
              </ul>
            </div>
            <TypeIt strong={!canTalk || Boolean(view.trouble)} ready={view.engine === "ready"} onSay={(text) => play(text)} />
          </section>
          <Result d={d} view={view} />
        </div>

        <Tuning d={d} view={view} />

        <footer className="end">
          <h2>Uttered for Windows</h2>
          <p>It works in every app, and speech is recognised on your own computer. Free, open source, no account. For Windows 10 and 11.</p>
          {HERE[here] && <p className="end-here">{HERE[here]}</p>}
          <p className="end-links">
            <a className={`btn ${here === "windows" || here === "other" ? "btn-primary" : ""}`} href={DOWNLOAD}>
              Download for Windows
            </a>
            <a className="btn" href={SOURCE}>
              See the code
            </a>
          </p>
        </footer>
      </main>
      <Bar d={d} view={view} invite={canTalk && !touch && !view.last && !view.trouble} />
      <p className="sr" role="status">
        {view.say}
      </p>
    </>
  );
}

function Loading({ on }: { on: boolean }) {
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    if (!on) return setSlow(false);
    const timer = setTimeout(() => setSlow(true), 500);
    return () => clearTimeout(timer);
  }, [on]);
  return slow && on ? (
    <p className="hint" role="status">
      Loading the engine that tidies your words.
    </p>
  ) : null;
}

function Talk({ d, view }: { d: Dictation; view: View }) {
  const { handlers, held, away } = useHoldButton(d);
  const note = useId();
  const { session } = view;
  const talking = !view.playing && (session.kind === "arming" || session.kind === "listening");
  const free = talking && session.mode === "handsFree";
  const label = held && away ? "Let go to cancel" : free ? "Stop and write it" : talking ? "Let go to write it" : "Hold to talk";
  return (
    <>
      <div className="talk">
        <button type="button" className="btn btn-primary talk-btn" data-talk aria-describedby={note} data-held={held || undefined} data-away={away || undefined} disabled={view.engine !== "ready"} {...handlers}>
          <MicIcon />
          {label}
        </button>
        <p className="talk-keys">
          <span>
            or hold <kbd className="key">Space</kbd>
          </span>
          <span>
            <kbd className="key">Esc</kbd> cancels
          </span>
        </p>
      </div>
      {view.trouble && (
        <p className="trouble-line" role="alert">
          {view.trouble}
        </p>
      )}
      <p className="hint" id={note}>
        This page uses your browser's speech recognition, and some browsers send the audio to their maker. The Windows app recognises speech on your computer.
      </p>
    </>
  );
}

function TypeIt({ strong, ready, onSay }: { strong: boolean; ready: boolean; onSay: (text: string) => void }) {
  const [text, setText] = useState("");
  const id = useId();
  return (
    <form
      className="type"
      data-strong={strong || undefined}
      onSubmit={(ev) => {
        ev.preventDefault();
        if (!text.trim()) return;
        onSay(text);
        setText("");
      }}
    >
      <label htmlFor={id}>Or type what you would say</label>
      <div>
        <input id={id} className="input" value={text} autoComplete="off" enterKeyHint="send" maxLength={2000} placeholder="um see you at five no six" onChange={(ev) => setText(ev.target.value)} />
        <Button type="submit" look={strong ? "primary" : "plain"} disabled={!ready}>
          Say it
        </Button>
      </div>
    </form>
  );
}

function Result({ d, view }: { d: Dictation; view: View }) {
  const { last } = view;
  if (!last)
    return (
      <section className="result" aria-label="Said and written">
        <h3 className="sr">Said and written</h3>
        <div className="pair pair-empty">
          <div className="sheet said">
            <h4>You said</h4>
            <p>Your words, just as they came out.</p>
          </div>
          <div className="sheet written">
            <h4>Written</h4>
            <p>The same words, tidied, with every change marked.</p>
          </div>
        </div>
      </section>
    );
  const { cleaned, raw } = last;
  return (
    <section className="result" aria-label="Said and written">
      <h3 className="sr">Said and written</h3>
      <Pair raw={raw} text={cleaned.text} />
      <Edits edits={cleaned.edits.map((e) => ({ ...e, kind: e.kind as EditKind }))} />
      <div className="result-tools">
        <p className="mono muted">
          {cleaned.edits.length ? "" : "Nothing to change. "}Tidied in {cleaned.ms < 1 ? "under 1" : Math.round(cleaned.ms)} ms
        </p>
        <Button small disabled={!last.placed} onClick={() => d.undo()}>
          Undo
        </Button>
        <Button small look="quiet" onClick={() => d.clearWindows()}>
          Start over
        </Button>
      </div>
    </section>
  );
}

const SWITCHES: { key: keyof Options & ("removeFillers" | "backtrack" | "lists" | "numbers" | "spokenPunctuation"); title: string; about: string }[] = [
  { key: "removeFillers", title: "Leave out um and uh", about: "Stutters such as “the the” too." },
  { key: "backtrack", title: "Follow corrections", about: "“At two, actually three” is written as “at 3”." },
  { key: "lists", title: "Make lists", about: "“Number one, number two” becomes a numbered list." },
  { key: "numbers", title: "Write numbers as digits", about: "From 10 up, and for times, dates and money." },
  { key: "spokenPunctuation", title: "Spoken punctuation", about: "Say “comma”, “question mark” or “new line”." },
];

function Tuning({ d, view }: { d: Dictation; view: View }) {
  const { options } = view;
  const word = options.dictionary[0] ?? { write: "", hears: [] };
  const snippet = options.snippets[0] ?? { say: "", write: "" };
  // What is typed, also while it is not yet a full entry.
  const [hears, setHears] = useState(word.hears.join(", "));
  return (
    <section className="tune" aria-labelledby="tune">
      <div className="tune-head">
        <h2 id="tune">Change how it writes</h2>
        <p className="hint">Your last sentence is written again at once.</p>
      </div>
      <div className="tune-grid">
        <div className="setting-rows">
          <div className="setting">
            <div className="setting-say">
              <h3>Tone</h3>
            </div>
            <div className="setting-do">
              <Pick label="Tone" value={options.tone} options={TONES} onChange={(tone) => d.tune({ tone })} />
            </div>
          </div>
          {SWITCHES.map((s) => (
            <Toggle key={s.key} title={s.title} about={s.about} on={options[s.key]} onChange={(on) => d.tune({ [s.key]: on })} />
          ))}
        </div>
        <div className="tune-words">
          <h3>A word it should know</h3>
          <div className="pair">
            <Sheet side="said" label="When it hears">
              {(id) => (
                <input
                  id={id}
                  className="bare"
                  value={hears}
                  autoComplete="off"
                  spellCheck={false}
                  onChange={(ev) => {
                    setHears(ev.target.value);
                    const list = ev.target.value.split(",").map((s) => s.trim()).filter(Boolean);
                    d.tune({ dictionary: [{ write: word.write, hears: list }] });
                  }}
                />
              )}
            </Sheet>
            <Sheet side="written" label="Write">
              {(id) => <input id={id} className="bare" value={word.write} autoComplete="off" spellCheck={false} onChange={(ev) => d.tune({ dictionary: [{ ...word, write: ev.target.value }] })} />}
            </Sheet>
          </div>
          <p className="hint">Separate several spellings with commas.</p>
          <h3>A snippet</h3>
          <div className="pair">
            <Sheet side="said" label="When you say">
              {(id) => <input id={id} className="bare" value={snippet.say} autoComplete="off" spellCheck={false} onChange={(ev) => d.tune({ snippets: [{ ...snippet, say: ev.target.value }] })} />}
            </Sheet>
            <Sheet side="written" label="Write">
              {(id) => <input id={id} className="bare" value={snippet.write} autoComplete="off" spellCheck={false} onChange={(ev) => d.tune({ snippets: [{ ...snippet, write: ev.target.value }] })} />}
            </Sheet>
          </div>
          <Button
            small
            className="tune-try"
            disabled={view.engine !== "ready" || !(hears.trim() || word.write.trim()) || !snippet.say.trim()}
            onClick={() => d.play(`${word.hears[0] ?? word.write} can use ${snippet.say.trim()}`, "email", true)}
          >
            Try both in a sentence
          </Button>
        </div>
      </div>
    </section>
  );
}

function Sheet({ side, label, children }: { side: "said" | "written"; label: string; children: (id: string) => ReactNode }) {
  const id = useId();
  return (
    <div className={`sheet ${side}`}>
      <label htmlFor={id}>{label}</label>
      {children(id)}
    </div>
  );
}
