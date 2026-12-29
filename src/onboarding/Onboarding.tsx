import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api } from "../lib/api";
import { useApp, useEvent } from "../lib/store";
import { DEFAULT_SHORTCUTS, HOLD_CHOICES, spokenShortcut } from "../lib/keys";
import { bytes, languageName } from "../lib/format";
import { allLanguages, knows, modelFor, systemLanguage } from "../lib/language";
import type { HistoryEntry } from "../lib/types";
import { Button, Keys, Progress, Switch } from "../ui/controls";
import { CheckIcon } from "../ui/Icons";
import { MicHelp } from "../ui/MicHelp";
import { MicTest } from "../ui/MicTest";
import { downloadText, useModelActions } from "../ui/Models";
import { Mark } from "../ui/Nav";
import { Edits, Pair } from "../ui/Said";
import { ShortcutField } from "../ui/ShortcutField";
import { ThemeSwitch } from "../ui/ThemeSwitch";
import { saveStep, savedStep, stepsFor, type Step } from "./steps";

interface StepProps {
  next: () => void;
  back?: () => void;
}

export function Onboarding({ onDone }: { onDone: () => void }) {
  const { permissions, change } = useApp();
  const steps = useMemo(() => stepsFor(permissions), [permissions.accessibility === "notNeeded"]);
  const [step, setStep] = useState<Step>(() => savedStep(steps));
  const [forward, setForward] = useState(true);
  const at = Math.max(0, steps.indexOf(step));
  const frame = useRef<HTMLElement>(null);
  const first = useRef(true);

  useEffect(() => {
    document.title = "Set up Uttered";
    saveStep(step);
    if (first.current) {
      first.current = false;
      return;
    }
    window.scrollTo(0, 0);
    frame.current?.querySelector<HTMLElement>("h1")?.focus({ preventScroll: true });
  }, [step]);

  const move = useCallback(
    (by: number) => {
      setForward(by > 0);
      setStep(steps[Math.min(steps.length - 1, Math.max(0, at + by))]!);
    },
    [steps, at],
  );
  const finish = async () => {
    // Even if this cannot be written, do not trap anyone here.
    await change({ onboarded: true });
    saveStep(null);
    onDone();
  };
  const props: StepProps = { next: () => move(1), back: at > 0 ? () => move(-1) : undefined };
  const views: Record<Step, ReactNode> = {
    welcome: <Welcome {...props} />,
    microphone: <Microphone {...props} />,
    accessibility: <Accessibility {...props} />,
    model: <Model {...props} />,
    shortcut: <Shortcut {...props} />,
    try: <Try {...props} />,
    done: <Done {...props} next={() => void finish()} />,
  };

  return (
    <main className="setup" ref={frame} data-step={step} aria-label="Set up Uttered">
      <header className="setup-head">
        <span className="wordmark">
          <Mark />
          <span>Uttered</span>
        </span>
        {step !== "welcome" && (
          <ol className="setup-steps" aria-label={`Step ${at} of ${steps.length - 1}`}>
            {steps.slice(1).map((s, i) => (
              <li key={s} data-done={i + 1 < at || undefined} aria-current={s === step ? "step" : undefined} />
            ))}
          </ol>
        )}
        <span className="setup-tools">
          {step !== "done" && (
            <Button look="quiet" small onClick={() => void finish()}>
              Skip setup
            </Button>
          )}
          <ThemeSwitch />
        </span>
      </header>
      <div key={step} className="setup-step" data-back={!forward || undefined}>
        {views[step]}
      </div>
      {step !== "model" && step !== "welcome" && <Background />}
    </main>
  );
}

function StepFrame({ title, lede, children, actions }: { title: string; lede?: ReactNode; children?: ReactNode; actions: ReactNode }) {
  return (
    <>
      <h1 tabIndex={-1}>{title}</h1>
      {lede && <p className="lede">{lede}</p>}
      {children}
      <div className="setup-actions">{actions}</div>
    </>
  );
}

const Back = ({ back }: { back?: () => void }) =>
  back ? (
    <Button look="quiet" onClick={back}>
      Back
    </Button>
  ) : null;

function Welcome({ next }: StepProps) {
  return (
    <>
      <h1 tabIndex={-1} className="setup-name">
        Uttered
      </h1>
      <p className="lede">Hold a key, talk, and let go. What you said is tidied and written wherever your cursor is.</p>
      <div className="spread">
        <div className="leaf said">
          <h2>You say</h2>
          <blockquote>
            let’s <mark>um</mark> meet at <mark>two actually</mark> three and bring <mark>the uh</mark> the draft
          </blockquote>
        </div>
        <div className="leaf written">
          <h2>It writes</h2>
          <blockquote>
            <mark>Let’s</mark> meet at <mark>3</mark> and bring the draft.
          </blockquote>
        </div>
      </div>
      <div className="setup-actions">
        <Button look="primary" onClick={next}>
          Set it up
        </Button>
        <p className="hint">Two minutes and one download. No account. Your voice stays on this computer.</p>
      </div>
    </>
  );
}

function Microphone({ next, back }: StepProps) {
  const { permissions, settings } = useApp();
  const [heard, setHeard] = useState(false);
  const [busy, setBusy] = useState(false);
  const denied = permissions.microphone === "denied";
  const unknown = permissions.microphone === "unknown";
  const ask = async () => {
    setBusy(true);
    await api.requestPermission("microphone").catch(() => undefined);
    setBusy(false);
  };
  return (
    <StepFrame
      title={heard ? "It hears you" : "Can it hear you?"}
      lede={unknown ? "Uttered needs your microphone while you hold the key, and only then." : denied ? undefined : heard ? "The line moves with your voice. Everything is fine here." : "Say anything. The line should move with your voice."}
      actions={
        <>
          {unknown ? (
            <Button look="primary" busy={busy} onClick={() => void ask()}>
              Use the microphone
            </Button>
          ) : (
            <Button look={heard ? "primary" : "plain"} onClick={next}>
              {heard ? "Continue" : "Continue anyway"}
            </Button>
          )}
          <Back back={back} />
        </>
      }
    >
      {denied && <MicHelp />}
      {permissions.microphone === "granted" && (
        <div className="panel setup-panel">
          <MicTest micId={settings.microphoneId} auto onHeard={() => setHeard(true)} />
          <MicChoice />
        </div>
      )}
    </StepFrame>
  );
}

function MicChoice() {
  const { settings, change } = useApp();
  const [mics, setMics] = useState<{ id: string; name: string; isDefault: boolean }[]>([]);
  useEffect(() => {
    api.listMicrophones().then(setMics, () => undefined);
  }, []);
  if (mics.length < 2) return null;
  return (
    <label className="setup-mic">
      <span className="label">Listening to</span>
      <select className="select" value={settings.microphoneId ?? ""} onChange={(ev) => void change({ microphoneId: ev.target.value || null })}>
        <option value="">{mics.find((m) => m.isDefault)?.name ?? "The default microphone"}</option>
        {mics
          .filter((m) => !m.isDefault)
          .map((m) => (
            <option key={m.id} value={m.id}>
              {m.name}
            </option>
          ))}
      </select>
    </label>
  );
}

function Accessibility({ next, back }: StepProps) {
  const { permissions } = useApp();
  const granted = permissions.accessibility === "granted";
  return (
    <StepFrame
      title={granted ? "It may type for you" : "Let it type for you"}
      lede={granted ? "Words will land where your cursor is." : "macOS asks you to allow this once. Without it your words are copied, and you paste them yourself."}
      actions={
        <>
          <Button look={granted ? "primary" : "plain"} onClick={next}>
            {granted ? "Continue" : "Not now"}
          </Button>
          <Back back={back} />
        </>
      }
    >
      {!granted && <MicHelp />}
    </StepFrame>
  );
}

function Model({ next, back }: StepProps) {
  const { models, modelsError, progress, settings, change, reloadModels } = useApp();
  const actions = useModelActions();
  const { language } = settings;

  // Start from the language of the computer. Whatever the person picks after that is theirs.
  const asked = useRef(false);
  useEffect(() => {
    if (!models || asked.current) return;
    asked.current = true;
    const system = language === "auto" && !models.some((m) => m.state !== "absent") ? systemLanguage(models) : null;
    if (system) void change({ language: system });
  }, [models, language, change]);

  const ready = models?.find((m) => m.state === "ready" && knows(m, language));
  const coming = models?.find((m) => m.state === "downloading");
  const model = models ? modelFor(models, language) : null;
  const wrongOne = Boolean(coming && !knows(coming, language));
  const p = model && progress[model.id];
  const moving = coming && progress[coming.id];
  const failed = p?.phase === "failed" && !coming && !ready;
  const checking = moving?.phase === "verifying" || moving?.phase === "unpacking";
  const spoken = language === "auto" ? null : languageName(language);

  const go = async () => {
    if (ready && !ready.active) await actions.activate(ready.id);
    next();
  };

  return (
    <StepFrame
      title={ready ? "Ready to listen" : coming && !wrongOne ? "On its way" : "One download"}
      lede={
        ready
          ? `${ready.name} is on this computer. It works without the internet from now on.`
          : coming && !wrongOne
            ? "It carries on by itself. You can go on, or even close this window."
            : model
              ? `Your voice becomes words on this computer, with a speech model that is downloaded once. For ${spoken ?? "several languages"}, that is ${model.name}, ${bytes(model.downloadBytes)}.`
              : "Your voice becomes words on this computer, with a speech model that is downloaded once."
      }
      actions={
        <>
          {ready || (coming && !wrongOne) ? (
            <Button look="primary" onClick={() => void go()}>
              Continue
            </Button>
          ) : (
            <>
              <Button
                look="primary"
                disabled={!model}
                busy={Boolean(model && actions.busy === model.id)}
                onClick={() => {
                  if (!model) return;
                  if (coming) void actions.cancel(coming.id);
                  void actions.download(model.id);
                }}
              >
                {failed ? "Try again" : p?.phase === "cancelled" && p.receivedBytes > 0 ? "Carry on" : wrongOne ? `Get ${model?.name} instead` : "Download it"}
              </Button>
              <Button look="quiet" onClick={next}>
                Later
              </Button>
            </>
          )}
          <Back back={back} />
        </>
      }
    >
      {modelsError && !models && (
        <p className="wrong" role="alert">
          {modelsError}{" "}
          <Button small onClick={reloadModels}>
            Try again
          </Button>
        </p>
      )}
      <div className="panel setup-panel">
        <label className="setup-language">
          <span className="label">I speak</span>
          <select className="select" value={language} disabled={!models} onChange={(ev) => void change({ language: ev.target.value })}>
            <option value="auto">Several languages</option>
            {allLanguages(models ?? []).map((l) => (
              <option key={l.value} value={l.value}>
                {l.label}
              </option>
            ))}
          </select>
        </label>
        {coming && (
          <div className="setup-coming">
            <Progress label={`${coming.name} download`} value={(moving?.receivedBytes ?? 0) / (moving?.totalBytes || coming.downloadBytes)} busy={checking} />
            <div className="setup-download">
              <span className="mono muted">
                {coming.name}: {downloadText(moving, coming)}
              </span>
              {!checking && (
                <Button small look="quiet" onClick={() => void actions.cancel(coming.id)}>
                  Stop
                </Button>
              )}
            </div>
            {wrongOne && <p className="wrong">{`${coming.name} does not know ${spoken}.`}</p>}
          </div>
        )}
      </div>
      {failed && (
        <p className="wrong" role="alert">
          {p.error || "The download stopped."}
        </p>
      )}
    </StepFrame>
  );
}

const PATIENCE = 9000;

function Shortcut({ next, back }: StepProps) {
  const { settings, permissions, change } = useApp();
  const { platform } = permissions;
  const hold = settings.shortcuts.hold;
  const [works, setWorks] = useState(false);
  const [quiet, setQuiet] = useState(false);
  const choices = HOLD_CHOICES[platform];
  const custom = !choices.includes(hold);

  useEffect(() => {
    setWorks(false);
    setQuiet(false);
    const timer = setTimeout(() => setQuiet(true), PATIENCE);
    return () => clearTimeout(timer);
  }, [hold]);
  // Anything the shortcut sets off means the keys got through, even “there is no model yet”.
  useEvent("session", (state) => {
    if (state.kind === "idle") return;
    // Somebody who talks into another program meanwhile means it. Only a press in here is a check.
    if (!document.hasFocus()) return state.kind === "cancelled" ? undefined : setWorks(true);
    // Tidy up after the check: no “Cancelled” left on the bar.
    if (state.kind === "cancelled") return void api.dismissNotice().catch(() => undefined);
    setWorks(true);
    if (["arming", "listening", "transcribing", "polishing"].includes(state.kind)) void api.cancelSession().catch(() => undefined);
    if (state.kind === "notice") void api.dismissNotice().catch(() => undefined);
  });

  return (
    <StepFrame
      title={works ? "That works" : "Pick the keys to hold"}
      lede={
        works ? (
          <>
            <Keys shortcut={hold} platform={platform} /> got through. Hold it whenever you want to talk.
          </>
        ) : (
          "Choose what is easy to reach, then press it once to check that it gets through."
        )
      }
      actions={
        <>
          <Button look={works ? "primary" : "plain"} onClick={next}>
            {works ? "Continue" : "Continue without checking"}
          </Button>
          <Back back={back} />
        </>
      }
    >
      <fieldset className="choices panel">
        <legend className="sr">Keys to hold while you talk</legend>
        {choices.map((c) => (
          <label key={c} className="choice" data-on={c === hold || undefined}>
            <input type="radio" name="hold" checked={c === hold} onChange={() => void change({ shortcuts: { hold: c } })} />
            <i className="radio" aria-hidden="true" />
            <Keys shortcut={c} platform={platform} />
            {c === DEFAULT_SHORTCUTS[platform].hold && <span className="muted">suggested</span>}
            {c === hold && works && (
              <span className="choice-ok">
                <CheckIcon /> works
              </span>
            )}
          </label>
        ))}
        <div className="choice choice-own">
          <span className="label">{custom ? "Your own" : "Something else"}</span>
          <ShortcutField slot="hold" label="the keys to hold" hideKeys={!custom} />
        </div>
      </fieldset>
      <p className="hint" role="status">
        {works ? `${spokenShortcut(hold, platform)} works.` : quiet ? (hold.startsWith("Fn") ? "Nothing yet. Some keyboards keep the Fn key to themselves. Pick another one above." : "Nothing yet. Another program may be using those keys. Pick others above.") : "\u00a0"}
      </p>
    </StepFrame>
  );
}

function Try({ next, back }: StepProps) {
  const { settings, permissions, models, session } = useApp();
  const [text, setText] = useState("");
  const [entry, setEntry] = useState<HistoryEntry | null>(null);
  const box = useRef<HTMLTextAreaElement>(null);
  const ready = models?.some((m) => m.active && m.state === "ready");
  const coming = models?.some((m) => m.state === "downloading");
  const { platform } = permissions;

  useEffect(() => box.current?.focus({ preventScroll: true }), []);
  useEffect(() => {
    if (session.kind !== "inserted" && session.kind !== "copied") return;
    const id = session.entryId;
    api.listHistory("", null, 1).then(
      ({ entries }) => entries[0] && (!id || entries[0].id === id) && setEntry(entries[0]),
      () => undefined,
    );
  }, [session]);

  const listening = session.kind === "listening";
  return (
    <StepFrame
      title={entry ? "Just like that" : "Try it"}
      lede={
        entry ? (
          "On pink is what you said. On blue is what was written, with every change listed below."
        ) : !ready ? (
          coming ? "This works as soon as the speech model is here. Wait a moment, or go on and try later." : "This needs a speech model. Go back to download one, or carry on and do it later."
        ) : (
          <>
            Click in the box, hold <Keys shortcut={settings.shortcuts.hold} platform={platform} />, say a sentence and let go.
          </>
        )
      }
      actions={
        <>
          <Button look={entry ? "primary" : "plain"} onClick={next}>
            {entry ? "Continue" : "Skip this"}
          </Button>
          <Back back={back} />
        </>
      }
    >
      <textarea ref={box} className="input setup-try" rows={4} aria-label="Try dictating here" placeholder={listening ? "Listening" : "Let’s um meet at two, actually three"} value={text} onChange={(ev) => setText(ev.target.value)} />
      {entry && entry.raw && (
        <div className="setup-result">
          <Pair raw={entry.raw} text={entry.text} />
          <Edits edits={entry.edits} />
        </div>
      )}
    </StepFrame>
  );
}

function Done({ next, back }: StepProps) {
  const { settings, permissions, change } = useApp();
  const { platform } = permissions;
  return (
    <StepFrame
      title="You are set"
      lede={
        platform === "windows"
          ? "Close this window whenever you like. Uttered stays in the tray, next to the clock."
          : platform === "macos"
            ? "Close this window whenever you like. Uttered stays in the menu bar."
            : "Close this window whenever you like. Uttered stays in the tray."
      }
      actions={
        <>
          <Button look="primary" onClick={next}>
            Open Uttered
          </Button>
          <Back back={back} />
        </>
      }
    >
      <dl className="panel setup-list">
        <div>
          <dt>Hold to talk</dt>
          <dd>
            <Keys shortcut={settings.shortcuts.hold} platform={platform} />
          </dd>
        </div>
        <div>
          <dt>Hands-free, press to start and to finish</dt>
          <dd>
            <Keys shortcut={settings.shortcuts.handsFree} platform={platform} />
          </dd>
        </div>
        <div>
          <dt>Cancel while talking</dt>
          <dd>
            <Keys shortcut={settings.shortcuts.cancel} platform={platform} />
          </dd>
        </div>
        <div>
          <dt>Open when I sign in</dt>
          <dd>
            <Switch on={settings.launchAtLogin} label="Open when I sign in" onChange={(launchAtLogin) => void change({ launchAtLogin })} />
          </dd>
        </div>
      </dl>
      {platform === "windows" && <p className="hint">Windows may tuck the icon behind the small arrow by the clock. Drag it out to keep it in sight.</p>}
    </StepFrame>
  );
}

/** The download, kept in sight while you do the rest. */
function Background() {
  const { models, progress } = useApp();
  const coming = models?.find((m) => m.state === "downloading");
  if (!coming) return null;
  const p = progress[coming.id];
  return (
    <div className="setup-background">
      <Progress label="Speech model download" value={(p?.receivedBytes ?? 0) / (p?.totalBytes || coming.downloadBytes)} busy={p?.phase === "verifying" || p?.phase === "unpacking"} />
      <span className="mono muted">Speech model: {downloadText(p, coming)}</span>
    </div>
  );
}
