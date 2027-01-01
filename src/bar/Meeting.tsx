import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import type { MeetingEnd, MeetingState, MeetingWarning, Settings } from "../lib/types";
import { mayExtend } from "../meeting/Live";
import { meetingSettings, useRecordedClock, useTimeLeft, useWholeMeetingState } from "../meeting/data";
import { ENDS, WARNINGS } from "../meeting/words";
import { CloseIcon } from "../ui/Icons";
import { clip, STAGE, type Size } from "./layout";

/** How long the bar says why a recording ended by itself. */
const SAY_MS = 10_000;

interface Ended {
  why: MeetingEnd;
  noteId: string;
}

/** What is there to show: a recording, its last words, or the reason it ended. */
function useMark(state: MeetingState) {
  const [ended, setEnded] = useState<Ended | null>(null);
  const why = state.kind === "finishing" && state.ended !== "stopped" ? state.ended : null;
  const noteId = state.kind === "idle" ? "" : state.noteId;
  useEffect(() => {
    if (why) setEnded({ why, noteId });
  }, [why, noteId]);
  useEffect(() => {
    if (!ended) return;
    const timer = setTimeout(() => setEnded(null), SAY_MS);
    return () => clearTimeout(timer);
  }, [ended]);
  const busy = state.kind === "starting" || state.kind === "recording";
  return { ended: busy ? null : ended, clear: () => setEnded(null) };
}

interface MarkProps {
  top: boolean;
  /** A dictation is using the bar, so this keeps to the mark, the clock and Stop. */
  beside: boolean;
  /** From the middle of the window. */
  x: number;
  size: Size | null;
  settings: Settings | null;
  onSize: (size: Size | null) => void;
  run: (action: Promise<unknown>) => void;
}

/** A pill of its own beside the one for dictation. It is there for as long as anything is recorded, whatever the bar is set to. */
export function MeetingMark({ top, beside, x, size, settings, onSize, run }: MarkProps) {
  const state = useWholeMeetingState();
  const { ended, clear } = useMark(state);
  const [seen, setSeen] = useState<MeetingWarning | null>(null);
  const inner = useRef<HTMLDivElement>(null);
  const recording = state.kind === "recording" ? state : null;
  const warning = recording?.warning ?? null;
  // The same warning can come again later, after it was gone.
  useEffect(() => {
    if (!warning) setSeen(null);
  }, [warning]);
  const left = useTimeLeft(recording?.endsAt ?? null);

  const say = !beside && warning && warning !== seen && WARNINGS[warning].bar ? WARNINGS[warning] : null;
  const why = !beside && ended ? ENDS[ended.why] : null;
  const shown = state.kind !== "idle" || Boolean(ended && !beside);
  const words = `${state.kind} ${say?.bar} ${why} ${beside} ${shown} ${recording?.recordedMs && recording.recordedMs >= 3_600_000} ${recording && recording.recordedMs >= 600_000} ${left.length}`;
  useLayoutEffect(() => {
    if (!shown || !inner.current) return onSize(null);
    const measure = () => inner.current && onSize({ w: Math.ceil(inner.current.offsetWidth), h: Math.ceil(inner.current.offsetHeight) });
    measure();
    if (document.fonts?.status === "loading") void document.fonts.ready.then(measure);
  }, [words, shown, onSize]);
  useEffect(() => () => onSize(null), [onSize]);

  const more = recording && warning === "nearLimit" && mayExtend(recording, meetingSettings(settings).maxHours);
  const noteId = state.kind === "idle" ? ended?.noteId : state.noteId;
  const open = () => noteId && run(api.openPage(`notes/${noteId}`));
  return (
    <>
      {shown && (
        <aside className="bar bar-rec" aria-label="Meeting" data-top={top || undefined} style={{ width: STAGE.w, height: STAGE.h, transform: `translateX(${x}px)` }}>
          <div className="bar-ring" aria-hidden="true">
            <i style={{ clipPath: clip(size ?? { w: 0, h: 0 }, top, 1, 4) }} />
          </div>
          <div className="bar-pill" style={{ clipPath: clip(size ?? { w: 0, h: 0 }, top) }}>
            <div className="fitted rec-in" ref={inner} data-says={Boolean(say || why) || undefined}>
              {say && (
                <p className="rec-say">
                  {say.question && <b>{say.question} </b>}
                  {say.bar}
                  {left && (
                    <span className="nowrap">
                      {" "}
                      It stops in <span className="mono">{left}</span>.
                    </span>
                  )}
                </p>
              )}
              {why && <p className="rec-say">{why}</p>}
              <div className="rec-row">
                {state.kind === "recording" ? <Running paused={state.paused} onOpen={open} /> : <span className="rec-word">{state.kind === "starting" ? "Starting" : state.kind === "finishing" ? "Writing the last words" : ""}</span>}
                <span className="told-acts">
                  {say && (say.question || more) ? (
                    <button type="button" className="act" onClick={() => run(more ? api.extendMeeting() : api.keepRecording())}>
                      {more ? "One more hour" : "Keep recording"}
                    </button>
                  ) : say ? (
                    <button type="button" className="act" onClick={() => setSeen(warning)}>
                      OK
                    </button>
                  ) : null}
                  {why && (
                    <>
                      <button
                        type="button"
                        className="act"
                        onClick={() => {
                          open();
                          clear();
                        }}
                      >
                        Open the note
                      </button>
                      <button type="button" className="round" aria-label="Dismiss" onClick={clear}>
                        <CloseIcon />
                      </button>
                    </>
                  )}
                  {(state.kind === "recording" || state.kind === "starting") && (
                    <button type="button" className={`act ${beside ? "" : "act-solid"}`} aria-label="Stop recording the meeting" title="Stop recording the meeting" onClick={() => run(api.stopMeeting())}>
                      Stop
                    </button>
                  )}
                </span>
              </div>
            </div>
          </div>
        </aside>
      )}
      <span className="sr" aria-live="polite">
        {say ? `${say.question ?? ""} ${say.bar}`.trim() : why ?? { idle: "", starting: "", recording: recording?.paused ? "The meeting is paused" : "Recording a meeting", finishing: "Writing the last words of the meeting" }[state.kind]}
      </span>
    </>
  );
}

function Running({ paused, onOpen }: { paused: boolean; onOpen: () => void }) {
  const clock = useRecordedClock();
  return (
    <button type="button" className="rec-open" data-paused={paused || undefined} aria-label={`${paused ? "Paused at" : "Recording,"} ${clock}. Open the note`} title="Open the note" onClick={onOpen}>
      <i className="rec-dot" />
      <span className="mono">{clock}</span>
    </button>
  );
}
