import { useEffect, useRef, useState } from "react";
import { api, errorMessage } from "../lib/api";
import { spokenDuration } from "../lib/format";
import { useApp } from "../lib/store";
import { toast } from "../lib/toast";
import type { Meeting, MeetingWarning, Recording } from "../lib/types";
import { Button } from "../ui/controls";
import { PauseIcon, StopIcon } from "../ui/Icons";
import { meetingSettings, useMeetingState, useRecordedClock, useTimeLeft, useWholeMeetingState, type Lines } from "./data";
import { Meter } from "./Meter";
import { Transcript } from "./Transcript";
import { NOTICE, WARNINGS } from "./words";

const tell = (error: unknown) => toast({ text: errorMessage(error), tone: "problem" });
const NOBODY = { you: false, them: false };

export function RecordedClock({ paused, named }: { paused?: boolean; named?: boolean }) {
  const text = useRecordedClock();
  return (
    <span className="rec" data-paused={paused || undefined}>
      <i className="rec-dot" aria-hidden="true" />
      <span className={named ? undefined : "sr"}>{paused ? "Paused" : "Recording"}</span>
      <span className="mono">{text}</span>
    </span>
  );
}

/** What is going on, and the buttons for it. Always in the same place while a meeting is recorded. */
export function LiveStrip() {
  const state = useWholeMeetingState();
  const [stopping, setStopping] = useState(false);
  const on = state.kind === "recording";
  const paused = on && state.paused;
  const talking = on ? state.talking : NOBODY;
  const warning = on ? state.warning : null;
  const stop = () => {
    setStopping(true);
    api.stopMeeting().catch((error) => {
      setStopping(false);
      tell(error);
    });
  };
  return (
    <div className="strip">
      {on ? <RecordedClock paused={paused} /> : <span className="rec rec-wait">Starting</span>}
      <div className="meters">
        <Meter side="you" talking={talking.you} off={!on || paused} note={on && state.dictating ? "dictating" : warning === "youSilent" || warning === "youLost" ? "no sound" : null} />
        <Meter side="them" talking={talking.them} off={!on || paused} note={warning === "themSilent" || warning === "themLost" ? "no sound" : null} />
      </div>
      <div className="strip-do">
        <Button
          small
          look="quiet"
          onClick={() => api.copyText(NOTICE).then(() => toast({ text: "Copied. Paste it into the chat of the call." }), tell)}
          title="Copies a sentence that tells the others about the recording"
        >
          Copy notice
        </Button>
        <Button small className="strip-pause" disabled={!on} onClick={() => (paused ? api.resumeMeeting() : api.pauseMeeting()).catch(tell)}>
          <PauseIcon /> {paused ? "Carry on" : "Pause"}
        </Button>
        <Button small look="primary" busy={stopping} onClick={stop}>
          <StopIcon /> Stop
        </Button>
      </div>
    </div>
  );
}

/**
 * What a screen reader hears of a warning: all of it when it comes up, and once more when it gets an
 * end. Never the clock that runs beside it.
 */
function useSaidOnce(warning: MeetingWarning | null, endsAt: number | null): string {
  const [said, setSaid] = useState("");
  const told = useRef<{ warning: MeetingWarning; timed: boolean } | null>(null);
  useEffect(() => {
    if (!warning) {
      told.current = null;
      return setSaid("");
    }
    const timed = endsAt !== null;
    if (told.current?.warning === warning && (told.current.timed || !timed)) return;
    told.current = { warning, timed };
    const { question, note } = WARNINGS[warning];
    const left = timed ? ` It stops in ${spokenDuration(Math.max(10_000, Math.round((endsAt - Date.now()) / 10_000) * 10_000))}.` : "";
    setSaid(`${question ? `${question} ` : ""}${note}${left}`);
  }, [warning, endsAt]);
  return said;
}

/** One thing to know or to answer, in the note. The bar says the important ones too. */
export function LiveWarning() {
  const { settings } = useApp();
  const now = useWholeMeetingState();
  const state = now.kind === "recording" ? now : null;
  const left = useTimeLeft(state?.endsAt ?? null);
  const warning = state?.warning ?? null;
  const said = (
    <p className="sr" role="status">
      {useSaidOnce(warning, state?.endsAt ?? null)}
    </p>
  );
  if (!state || !warning) return <div>{said}</div>;
  const say = WARNINGS[warning];
  const more = warning === "nearLimit" && mayExtend(state, meetingSettings(settings).maxHours);
  return (
    <div className="live-warning">
      {said}
      <p>
        {say.question && <b>{say.question} </b>}
        {say.note}
        {left && (
          <span className="nowrap">
            {" "}
            It stops in <span className="mono">{left}</span>.
          </span>
        )}
      </p>
      {(say.question || more) && (
        <Button small onClick={() => (more ? api.extendMeeting() : api.keepRecording()).catch(tell)}>
          {more ? "One more hour" : "Keep recording"}
        </Button>
      )}
    </div>
  );
}

/** A recording can be made longer once. */
export const mayExtend = (s: Recording, maxHours: number) => s.recordedMs < maxHours * 3_600_000;

/** The words of both sides, as they are said. */
export function LiveWords({ noteId, meeting, said }: { noteId: string; meeting: Meeting; said: Lines }) {
  const you = useMeetingState((s) => s.kind === "recording" && s.talking.you);
  const them = useMeetingState((s) => s.kind === "recording" && s.talking.them);
  return (
    <>
      {meeting.speakers && <p className="hint pane-hint">Your microphone hears the loudspeakers. Headphones give better notes.</p>}
      <Transcript noteId={noteId} meeting={meeting} said={said} live={{ talking: { you, them } }} />
    </>
  );
}
