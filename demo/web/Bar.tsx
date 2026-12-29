// The app's floating bar (src/bar/Bar.tsx), driven by this page instead of by Windows.

import { useCallback, useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { clip, clockText, isLive, LINE, REST, sessionLook, STAGE, type Live, type Size } from "../../src/bar/layout";
import { VoiceLine } from "../../src/lib/voice";
import type { SessionState } from "../../src/lib/types";
import { CheckIcon, CloseIcon, MicIcon, StopIcon } from "../../src/ui/Icons";
import { wordCount, type Dictation, type View } from "./dictation";

const LEAVE_MS = 240;
type SceneKey = "idle" | "live" | "inserted" | "cancelled" | "notice";
type Told = Extract<SessionState, { kind: "inserted" | "cancelled" | "notice" }>;
const sceneOf = (s: SessionState): SceneKey => (isLive(s) ? "live" : (s.kind as SceneKey));

export function Bar({ d, view, invite }: { d: Dictation; view: View; invite: boolean }) {
  const { session } = view;
  const [near, setNear] = useState(false);
  const [size, setSize] = useState<Size>(REST);
  const fit = useCallback((next: Size) => setSize((old) => (old.w === next.w && old.h === next.h ? old : next)), []);
  const scene = sceneOf(session);
  const open = scene === "idle" && (near || invite);
  const scenes = useScenes(scene, session);
  const keep = (on: boolean) => {
    setNear(on);
    d.keep(on);
  };
  // The part with the focus or the pointer can go away without saying so.
  useEffect(() => {
    if (scene === "live" || scene === "idle") d.keep(false);
  }, [d, scene]);
  return (
    <section className="bar-place" aria-label="Floating bar">
      <Words view={view} />
      <div
        className="bar"
        data-scene={scene}
        data-kind={session.kind}
        style={{ width: STAGE.w, height: STAGE.h }}
        onPointerEnter={(ev) => ev.pointerType === "mouse" && keep(true)}
        onPointerLeave={() => keep(false)}
        onFocus={() => d.keep(true)}
        onBlur={() => d.keep(false)}
      >
        <div className="bar-ring" aria-hidden="true">
          <i style={{ clipPath: clip(size, false, 1, 4) }} />
        </div>
        <div className="bar-pill" style={{ clipPath: clip(size, false) }}>
          {scenes.map(({ key, state: s, here }) => (
            <div key={key} className="scene" data-here={here || undefined} inert={!here}>
              {isLive(s) ? (
                <LiveView d={d} state={s} here={here} fit={fit} />
              ) : s.kind === "idle" ? (
                <Idle open={open && here} here={here} fit={fit} onStart={() => d.start("handsFree")} />
              ) : (
                <Fitted here={here} fit={fit} watch={JSON.stringify(s)}>
                  <Message d={d} state={s as Told} />
                </Fitted>
              )}
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}

/** The live words, on the gold that always means "what you said". */
function Words({ view }: { view: View }) {
  const { session, words } = view;
  const on = (session.kind === "listening" || session.kind === "transcribing") && Boolean(words.trim());
  const last = useRef("");
  if (on) last.current = words;
  return (
    <div className="live-words" data-on={on || undefined} aria-hidden="true">
      <p>{last.current}</p>
    </div>
  );
}

function useScenes(scene: SceneKey, state: SessionState) {
  const [list, setList] = useState([{ key: scene, state }]);
  const now = [...list.filter((s) => s.key !== scene), { key: scene, state }];
  useEffect(() => {
    setList((old) => [...old.filter((s) => s.key !== scene), { key: scene, state }]);
    const timer = setTimeout(() => setList([{ key: scene, state }]), LEAVE_MS);
    return () => clearTimeout(timer);
  }, [scene, state]);
  const order: SceneKey[] = ["idle", "live", "inserted", "cancelled", "notice"];
  return now.sort((a, b) => order.indexOf(a.key) - order.indexOf(b.key)).map((s) => ({ ...s, here: s.key === scene }));
}

type Fit = (pill: Size) => void;

function Fitted({ here, fit, watch, children }: { here: boolean; fit: Fit; watch: string; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (!here) return;
    const measure = () => ref.current && fit({ w: Math.ceil(ref.current.offsetWidth), h: Math.ceil(ref.current.offsetHeight) });
    measure();
    if (document.fonts?.status === "loading") void document.fonts.ready.then(measure);
    window.addEventListener("resize", measure);
    return () => window.removeEventListener("resize", measure);
  }, [here, fit, watch]);
  return (
    <div className="fitted" ref={ref}>
      {children}
    </div>
  );
}

function Idle({ open, here, fit, onStart }: { open: boolean; here: boolean; fit: Fit; onStart: () => void }) {
  const ref = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => {
    if (!here) return;
    const measure = () => fit(open && ref.current ? { w: Math.ceil(ref.current.offsetWidth), h: Math.ceil(ref.current.offsetHeight) } : REST);
    measure();
    if (open && document.fonts?.status === "loading") void document.fonts.ready.then(measure);
  }, [open, here, fit]);
  return (
    <>
      <span className="rest-line" data-on={!open || undefined} aria-hidden="true" />
      <button ref={ref} type="button" className="idle-open" data-on={open || undefined} tabIndex={-1} aria-label="Start hands-free dictation" onClick={onStart}>
        <span className="round">
          <MicIcon />
        </span>
        <span className="idle-or">or hold</span>
        <span className="keys">
          <kbd className="key">Space</kbd>
        </span>
      </button>
    </>
  );
}

const at = (x: number, on = true): CSSProperties => ({ transform: `translate(calc(${x}px - 50%), -50%)`, opacity: on ? 1 : 0, visibility: on ? "visible" : "hidden" });

function LiveView({ d, state, here, fit }: { d: Dictation; state: Live; here: boolean; fit: Fit }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const line = useRef<VoiceLine>(undefined);
  const calm = useCalm();
  const clock = useClock(state.kind === "listening" ? state.startedAt : 0);
  const look = sessionLook(state, clock);
  const { w, h } = look.size;
  useLayoutEffect(() => {
    if (here) fit({ w, h });
  }, [here, fit, w, h]);
  useEffect(() => {
    const el = canvas.current;
    if (!el || calm) return;
    const style = getComputedStyle(el);
    const color = (name: string) => style.getPropertyValue(name).trim();
    const voice = new VoiceLine(el, { said: color("--line-said"), written: color("--line-written"), rest: color("--line-rest") });
    voice.resize(LINE.w, LINE.h);
    line.current = voice;
    const off = d.onLevel((value) => voice.push({ rms: value, bands: [] }));
    return () => {
      off();
      voice.stop();
      line.current = undefined;
    };
  }, [d, calm]);
  useEffect(() => {
    line.current?.set(!here ? "rest" : state.kind === "arming" ? "arming" : state.kind === "listening" ? "voice" : "writing");
  }, [state.kind, here, calm]);
  const listening = state.kind === "listening" || state.kind === "arming";
  const side = useLast(look.side.on ? (listening ? clock : "Writing") : "");
  return (
    <div className="live-view" data-kind={state.kind}>
      <button type="button" className="round live-piece" style={at(look.cancel.x, look.cancel.on)} aria-label="Cancel" title="Cancel" onClick={() => d.cancel()}>
        <CloseIcon />
      </button>
      <span className="live-piece live-line" style={at(look.line.x)}>
        {calm ? <span className="calm-label">{state.kind === "arming" ? "Starting" : listening ? "Listening" : "Writing"}</span> : <canvas ref={canvas} aria-hidden="true" />}
      </span>
      <span className="live-piece mono" style={at(look.side.x, look.side.on && !(calm && !listening))}>
        {side}
      </span>
      <button type="button" className="round round-solid live-piece" style={at(look.finish.x, look.finish.on)} aria-label="Finish and write it" title="Finish" onClick={() => d.finish()}>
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

function useClock(startedAt: number): string {
  const [text, setText] = useState("0:00");
  useEffect(() => {
    if (!startedAt) return setText("0:00");
    const tick = () => setText(clockText(startedAt, false, Date.now()));
    tick();
    const timer = setInterval(tick, 200);
    return () => clearInterval(timer);
  }, [startedAt]);
  return text;
}

function Message({ d, state }: { d: Dictation; state: Told }) {
  if (state.kind === "inserted")
    return (
      <div className="told">
        <span className="done">
          <CheckIcon />
          <span>{wordCount(state.words)}</span>
        </span>
        <button type="button" className="act" onClick={() => d.undo()}>
          Undo
        </button>
      </div>
    );
  if (state.kind === "cancelled")
    return (
      <div className="told" data-plain={!state.canUndo || undefined}>
        <span>Cancelled</span>
        {state.canUndo && (
          <button type="button" className="act" onClick={() => d.uncancel()}>
            Undo
          </button>
        )}
      </div>
    );
  return (
    <div className="told">
      <span>{state.message}</span>
      <button type="button" className="round" aria-label="Dismiss" onClick={() => d.dismiss()}>
        <CloseIcon />
      </button>
    </div>
  );
}
