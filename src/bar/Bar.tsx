import { useCallback, useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode, type RefObject } from "react";
import { api, errorMessage } from "../lib/api";
import { plural } from "../lib/format";
import { VoiceLine } from "../lib/voice";
import type { Platform, SessionState, Settings } from "../lib/types";
import { CheckIcon, CloseIcon, MicIcon, StopIcon } from "../ui/Icons";
import { Keys } from "../ui/controls";
import { clip, clockText, isLive, LINE, REST, SESSION_WINDOW, sessionLook, STAGE, together, windowFor, type Live, type Size } from "./layout";
import { MeetingMark } from "./Meeting";
import { Presenter, type Shown } from "./presenter";
import { ACTIONS, copiedLine, spoken } from "./words";

const MORPH_MS = 420;
const LEAVE_MS = 240;

/** Asks the window to grow before the pill does and to shrink after it has. */
class WindowSizer {
  private now: Size = { w: 0, h: 0 };
  private timer: ReturnType<typeof setTimeout> | undefined;
  private interactive: boolean | null = null;

  fit(target: Size) {
    clearTimeout(this.timer);
    this.send({ w: Math.max(this.now.w, target.w), h: Math.max(this.now.h, target.h) });
    this.timer = setTimeout(() => this.send(target), MORPH_MS + 60);
  }
  touchable(on: boolean) {
    if (on === this.interactive) return;
    this.interactive = on;
    api.setBarInteractive(on).catch(() => undefined);
  }
  private send(size: Size) {
    if (size.w === this.now.w && size.h === this.now.h) return;
    this.now = size;
    api.setBarSize(size.w, size.h).catch(() => undefined);
  }
}

const platformOf = (settings: Settings | null): Platform => {
  if (navigator.userAgent.includes("Mac") && !settings) return "macos";
  if (settings?.shortcuts.hold.includes("Fn")) return "macos";
  return /Mac/.test(navigator.platform) ? "macos" : /Linux/.test(navigator.platform) && api.backend === "tauri" ? "linux" : "windows";
};

type SceneKey = "idle" | "live" | "inserted" | "copied" | "cancelled" | "notice";
const sceneOf = (state: Shown): SceneKey => (isLive(state) ? "live" : state.kind);

export function Bar() {
  const [state, setState] = useState<Shown>({ kind: "idle" });
  const [settings, setSettings] = useState<Settings | null>(null);
  const [near, setNear] = useState(false);
  const [presenter] = useState(() => new Presenter(setState));
  const [sizer] = useState(() => new WindowSizer());
  const platform = platformOf(settings);
  const top = settings?.bar.position === "top";

  useEffect(() => {
    api.getSettings().then(setSettings, () => undefined);
    let heard = false;
    const offSession = api.on("session", (s) => {
      heard = true;
      presenter.receive(s);
    });
    // Anything that happened before this page was listening.
    api.getSession().then(
      (s) => !heard && presenter.receive(s),
      () => undefined,
    );
    const offSettings = api.on("settingsChanged", setSettings);
    return () => {
      offSession();
      offSettings();
      presenter.stop();
    };
  }, [presenter]);

  // The pointer over the window opens the resting pill and keeps a message from leaving.
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout>;
    const root = document.documentElement;
    const enter = () => {
      clearTimeout(timer);
      setNear(true);
      presenter.hold(true);
    };
    const leave = () => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        setNear(false);
        presenter.hold(false);
      }, 220);
    };
    root.addEventListener("pointerenter", enter);
    root.addEventListener("pointermove", enter);
    root.addEventListener("pointerleave", leave);
    return () => {
      clearTimeout(timer);
      root.removeEventListener("pointerenter", enter);
      root.removeEventListener("pointermove", enter);
      root.removeEventListener("pointerleave", leave);
    };
  }, [presenter]);

  const run = useCallback(
    (action: Promise<unknown>) => {
      action.catch((error) => {
        presenter.receive({ kind: "notice", code: "internal", message: errorMessage(error) });
        // Something may have started meanwhile. Show what is really going on, never a guess.
        setTimeout(() => void api.getSession().then((s) => presenter.receive(s), () => undefined), 5000);
      });
    },
    [presenter],
  );
  const close = useCallback(() => {
    presenter.release();
    run(api.dismissNotice());
  }, [presenter, run]);

  // While a meeting is recorded, its mark is what rests here.
  const [mark, setMark] = useState<Size | null>(null);
  const scene = sceneOf(state);
  const hidden = scene === "idle" && (settings?.bar.visible === "whileDictating" || mark !== null);
  const open = scene === "idle" && near && !hidden;

  const [size, setSize] = useState<Size>(REST);
  const asked = useRef<Size>(windowFor(REST));
  const marked = useRef(false);
  const fit = useCallback(
    (next: Size, window?: Size) => {
      setSize((old) => (old.w === next.w && old.h === next.h ? old : next));
      asked.current = window ?? windowFor(next);
      if (!marked.current) sizer.fit(asked.current);
    },
    [sizer],
  );
  const place = mark && together(size, mark, hidden);
  const { w, h } = place?.window ?? REST;
  useLayoutEffect(() => {
    // With a mark the window takes clicks all the time, so it is never larger than what is drawn.
    if (mark) sizer.fit({ w, h });
    else if (marked.current) sizer.fit(asked.current);
    marked.current = mark !== null;
  }, [sizer, mark, w, h]);

  const speaking = state.kind === "arming" || state.kind === "listening";
  const through = !mark && (hidden || state.kind === "inserted" || (speaking && state.mode !== "handsFree"));
  useEffect(() => sizer.touchable(!through), [sizer, through]);

  const scenes = useScenes(scene, state);
  return (
    <>
      <main className="bar" data-top={top || undefined} data-scene={scene} data-open={open || undefined} data-hidden={hidden || undefined} data-beside={mark ? true : undefined} style={{ width: STAGE.w, height: STAGE.h, transform: place ? `translateX(${place.main}px)` : undefined }}>
        <div className="bar-ring" aria-hidden="true">
          <i style={{ clipPath: clip(size, top, 1, 4) }} />
        </div>
        <div className="bar-pill" style={{ clipPath: clip(size, top) }}>
          {scenes.map(({ key, state: s, here }) => (
            <div key={key} className="scene" data-here={here || undefined} inert={!here}>
              {s.kind === "idle" ? (
                <Idle open={open && here} here={here} settings={settings} platform={platform} fit={fit} onStart={() => run(api.startSession("handsFree"))} />
              ) : isLive(s) ? (
                <LiveView state={s} here={here} fit={fit} onCancel={() => run(api.cancelSession())} onFinish={() => run(api.finishSession())} />
              ) : (
                <Fitted here={here} fit={fit} window={s.kind === "inserted" ? SESSION_WINDOW : undefined} watch={JSON.stringify(s)}>
                  <Message state={s} platform={platform} run={run} onClose={close} />
                </Fitted>
              )}
            </div>
          ))}
        </div>
        <span className="sr" role="status">
          {spoken(state, platform)}
        </span>
      </main>
      <MeetingMark top={top} beside={scene !== "idle"} x={place?.mark ?? 0} size={mark} settings={settings} onSize={setMark} run={run} />
    </>
  );
}

/** Keeps the scene that is leaving on the page just long enough to fade. */
function useScenes(scene: SceneKey, state: Shown) {
  const [list, setList] = useState<{ key: SceneKey; state: Shown }[]>([{ key: scene, state }]);
  const others = list.filter((s) => s.key !== scene);
  const now = [...others, { key: scene, state }];
  useEffect(() => {
    setList((old) => [...old.filter((s) => s.key !== scene), { key: scene, state }]);
    const timer = setTimeout(() => setList([{ key: scene, state }]), LEAVE_MS);
    return () => clearTimeout(timer);
  }, [scene, state]);
  // A steady order, so React moves nothing around while things fade.
  const order: SceneKey[] = ["idle", "live", "inserted", "copied", "cancelled", "notice"];
  return now.sort((a, b) => order.indexOf(a.key) - order.indexOf(b.key)).map((s) => ({ ...s, here: s.key === scene }));
}

type Fit = (pill: Size, window?: Size) => void;

/** Measures its content once each time the words change, and never while anything moves. */
function Fitted({ here, fit, window: fixed, watch, children }: { here: boolean; fit: Fit; window?: Size; watch: string; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (!here || !ref.current) return;
    const measure = () => ref.current && fit({ w: Math.ceil(ref.current.offsetWidth), h: Math.ceil(ref.current.offsetHeight) }, fixed);
    measure();
    // The first message can arrive before the typeface does.
    if (document.fonts?.status === "loading") void document.fonts.ready.then(measure);
  }, [here, fit, fixed, watch]);
  return (
    <div className="fitted" ref={ref}>
      {children}
    </div>
  );
}

function Idle({ open, here, settings, platform, fit, onStart }: { open: boolean; here: boolean; settings: Settings | null; platform: Platform; fit: Fit; onStart: () => void }) {
  const ref = useRef<HTMLButtonElement>(null);
  const keys = settings?.shortcuts.hold ?? "";
  useLayoutEffect(() => {
    if (!here) return;
    if (open && ref.current) fit({ w: Math.ceil(ref.current.offsetWidth), h: Math.ceil(ref.current.offsetHeight) });
    else fit(REST);
  }, [open, here, fit, keys]);
  return (
    <>
      <span className="rest-line" data-on={!open || undefined} aria-hidden="true" />
      <button ref={ref} type="button" className="idle-open" data-on={open || undefined} aria-label="Start hands-free dictation" onClick={onStart}>
        <span className="round">
          <MicIcon />
        </span>
        {keys && (
          <>
            <span className="idle-or">or hold</span>
            <Keys shortcut={keys} platform={platform} />
          </>
        )}
      </button>
    </>
  );
}

const at = (x: number, on = true): CSSProperties => ({ transform: `translate(calc(${x}px - 50%), -50%)`, opacity: on ? 1 : 0, visibility: on ? "visible" : "hidden" });

function LiveView({ state, here, fit, onCancel, onFinish }: { state: Live; here: boolean; fit: Fit; onCancel: () => void; onFinish: () => void }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const line = useRef<VoiceLine>(undefined);
  const calm = useCalm();
  const startedAt = state.kind === "listening" ? state.startedAt : 0;
  const warn = state.kind === "listening" && state.warnLimit;
  const clock = useClock(startedAt, warn);
  const look = sessionLook(state, clock);
  const { w, h } = look.size;
  const slow = look.starting.on;

  useLayoutEffect(() => {
    if (here) fit({ w, h }, SESSION_WINDOW);
  }, [here, fit, w, h]);

  useEffect(() => {
    const el = canvas.current;
    if (!el || calm) return;
    const style = getComputedStyle(el);
    const color = (name: string) => style.getPropertyValue(name).trim();
    const voice = new VoiceLine(el, { said: color("--line-said"), written: color("--line-written"), rest: color("--line-rest") });
    voice.resize(LINE.w, LINE.h);
    line.current = voice;
    const off = api.on("level", (level) => voice.push(level));
    return () => {
      off();
      voice.stop();
      line.current = undefined;
    };
  }, [calm]);
  useEffect(() => {
    line.current?.set(!here || slow ? "rest" : state.kind === "arming" ? "arming" : state.kind === "listening" ? "voice" : state.kind === "transcribing" ? "writing" : "polishing");
  }, [state.kind, slow, here, calm]);

  const arming = state.kind === "arming";
  const listening = state.kind === "listening" || arming;
  // Keep the last words in place while they fade out.
  const side = useLast(look.side.on ? (listening ? clock : state.kind === "transcribing" ? "Writing" : "Polishing") : "");
  return (
    <div className="live-view" data-kind={state.kind} data-slow={slow || undefined}>
      <button type="button" className="round live-piece" style={at(look.cancel.x, look.cancel.on)} aria-label="Cancel" title="Cancel" onClick={onCancel}>
        <CloseIcon />
      </button>
      <span className="live-piece mono" style={at(look.tag.x, look.tag.on)}>
        Command
      </span>
      <span className="live-piece starting" style={at(look.starting.x, slow)}>
        <svg className="wait" viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" aria-hidden="true">
          <circle cx="8" cy="8" r="6" />
          <path d="M8 2a6 6 0 0 1 6 6" />
        </svg>
        Starting
      </span>
      <span className="live-piece live-line" style={at(look.line.x, look.line.on)}>
        {calm ? <span className="calm-label">{arming ? "" : listening ? "Listening" : state.kind === "transcribing" ? "Writing" : "Polishing"}</span> : <canvas ref={canvas} aria-hidden="true" />}
      </span>
      <span className="live-piece live-side mono" data-warn={warn || undefined} style={at(look.side.x, look.side.on && !(calm && !listening))}>
        {/* No time has passed yet, so no clock. */}
        {arming ? "" : side}
      </span>
      <button type="button" className="round round-solid live-piece" style={at(look.finish.x, look.finish.on)} aria-label="Finish and write it" title="Finish" onClick={onFinish}>
        <StopIcon />
      </button>
    </div>
  );
}

function useLast(text: string): string {
  const last = useRef(text);
  if (text) last.current = text;
  return last.current;
}

function useCalm(): boolean {
  const query = "(prefers-reduced-motion: reduce)";
  const [calm, setCalm] = useState(() => window.matchMedia(query).matches);
  useEffect(() => {
    const media = window.matchMedia(query);
    const read = () => setCalm(media.matches);
    media.addEventListener("change", read);
    return () => media.removeEventListener("change", read);
  }, []);
  return calm;
}

function useClock(startedAt: number, warn: boolean): string {
  const [text, setText] = useState("0:00");
  useEffect(() => {
    if (!startedAt) return setText("0:00");
    const tick = () => setText(clockText(startedAt, warn, Date.now()));
    tick();
    const timer = setInterval(tick, 200);
    return () => clearInterval(timer);
  }, [startedAt, warn]);
  return text;
}

type Told = Exclude<SessionState, Live | { kind: "idle" }>;

function Message({ state, platform, run, onClose }: { state: Told; platform: Platform; run: (p: Promise<unknown>) => void; onClose: () => void }) {
  switch (state.kind) {
    case "inserted":
      return (
        <p className="done">
          <CheckIcon />
          <span>{plural(state.words, "word")}</span>
        </p>
      );
    case "cancelled":
      return (
        <p className="told">
          <span>Cancelled</span>
          {state.canUndo && (
            <button type="button" className="act" onClick={() => run(api.undoCancel())}>
              Undo
            </button>
          )}
        </p>
      );
    case "copied":
      return <Copied state={state} platform={platform} run={run} onClose={onClose} />;
    case "notice": {
      const action = state.action ? ACTIONS[state.action] : null;
      const entryId = state.entryId;
      const usable = action && (action.page || entryId);
      return (
        <div className="told told-notice">
          <span>{state.message}</span>
          <span className="told-acts">
            {usable && (
              <button
                type="button"
                className="act"
                onClick={() => {
                  onClose();
                  run(action.page ? api.openPage(action.page) : api.retryHistory(entryId!));
                }}
              >
                {action.label}
              </button>
            )}
            <button type="button" className="round" aria-label="Dismiss" onClick={onClose}>
              <CloseIcon />
            </button>
          </span>
        </div>
      );
    }
  }
}

function Copied({ state, platform, run, onClose }: { state: Extract<SessionState, { kind: "copied" }>; platform: Platform; run: (p: Promise<unknown>) => void; onClose: () => void }) {
  const [again, setAgain] = useState(false);
  const text = useRef<HTMLParagraphElement>(null) as RefObject<HTMLParagraphElement>;
  const line = copiedLine(state.reason, platform);
  return (
    <div className="card" data-bare={!state.text || undefined}>
      <div className="card-head">
        <span>{line}</span>
        <button type="button" className="round" aria-label="Dismiss" onClick={onClose}>
          <CloseIcon />
        </button>
      </div>
      {state.text && (
        <>
          <p className="card-text" ref={text} dir="auto" tabIndex={0} aria-label="The text">
            {state.text}
          </p>
          <div className="card-foot">
            <span className="mono">{plural(state.text.trim().split(/\s+/).length, "word")}, copied</span>
            <button
              type="button"
              className="act act-solid"
              onClick={() => {
                run(api.copyText(state.text));
                setAgain(true);
              }}
            >
              {again ? "Copied again" : "Copy"}
            </button>
          </div>
        </>
      )}
    </div>
  );
}
