import { useMemo, useState } from "react";
import { api, errorMessage } from "../lib/api";
import { go } from "../lib/route";
import { toast } from "../lib/toast";
import type { Meeting } from "../lib/types";
import { Button } from "../ui/controls";
import { CopyButton } from "../ui/CopyButton";
import { Confirm } from "../ui/Dialog";
import { BackIcon } from "../ui/Icons";
import { useMeetingState } from "./data";
import { Summary, Working } from "./Summary";
import { Transcript } from "./Transcript";
import { anyWords, isWorking, type NoteMeeting } from "./useNoteMeeting";
import { sectionsOf } from "./written";
import { ENDS, factsOf, missingText } from "./words";
import { CANNOT_WRITE, WriterOffer } from "./Writers";

const tell = (error: unknown) => toast({ text: errorMessage(error), tone: "problem" });

/** When it was, how long, and what is missing from it. Above every part, because it is true of all of them. */
export function Facts({ meeting }: { meeting: Meeting }) {
  const why = meeting.ended && ENDS[meeting.ended];
  const less = [...(why ? [why] : []), ...missingText(meeting)];
  return (
    <div className="facts-line">
      <p className="mono muted">{factsOf(meeting)}</p>
      {less.map((text) => (
        <p key={text}>{text}</p>
      ))}
    </div>
  );
}

interface PaneProps {
  noteId: string;
  meeting: Meeting;
  said: NoteMeeting["said"];
  writing: NoteMeeting["writing"];
}

/** What stands between this meeting and its summary. Nothing if there is one, or nothing to write. */
function Next({ noteId, meeting, said, writing, quiet }: PaneProps & { quiet?: boolean }) {
  const lastWords = useMeetingState((s) => (s.kind === "finishing" && s.noteId === noteId ? s.done : null));
  const write = () => api.writeMeeting(noteId).catch(tell);
  if (lastWords !== null || isWorking(meeting)) return <Working meeting={meeting} lastWords={lastWords} onStop={writing.stop} />;
  if (meeting.status === "failed") {
    return (
      <div className="offer" role="alert">
        <div className="offer-say">
          <p>
            <b>{meeting.written ? "The new summary was not written, so the old one is still here." : "The summary was not written."}</b> {meeting.error}
          </p>
        </div>
        <Button small onClick={() => void write()}>
          Try again
        </Button>
      </div>
    );
  }
  if (meeting.written || !anyWords(said)) return null;
  // The transcript is complete without these two, and the Summary part says them.
  if (writing.never || writing.little) return quiet ? null : <p className="pane-none">{writing.never ? CANNOT_WRITE : "Too little was said for a summary."}</p>;
  if (writing.able === false) return <WriterOffer state={writing} />;
  if (!writing.able) return null;
  return (
    <div className="offer">
      <div className="offer-say">
        <p>There is no summary of this meeting yet.</p>
      </div>
      <Button small look="primary" onClick={() => void write()}>
        Write it
      </Button>
    </div>
  );
}

function Nothing({ onDelete }: { onDelete?: () => void }) {
  return (
    <div className="pane-none">
      <p>Nobody spoke while this was recorded, so there is nothing to read or to sum up.</p>
      {onDelete && (
        <Button small onClick={onDelete}>
          Delete recording
        </Button>
      )}
    </div>
  );
}

export function SummaryPane(props: PaneProps & { onOpen: (from: number[]) => void; onSaved: (meeting: Meeting) => void }) {
  const { noteId, meeting, said, writing, onOpen, onSaved } = props;
  const [asking, setAsking] = useState(false);
  const there = useMemo(() => new Map((said.lines ?? []).filter((l) => l.side !== "mark").map((l) => [l.n, l.startMs])), [said.lines]);
  const empty = said.lines !== null && !anyWords(said) && !isWorking(meeting);
  const again = () => {
    setAsking(false);
    void api.writeMeeting(noteId).catch(tell);
  };
  return (
    <>
      {meeting.written && (
        <div className="pane-head">
          <CopyButton look="primary" copy={() => api.copyMeeting(noteId, "summary")}>
            Copy
          </CopyButton>
          <CopyButton copy={() => api.copyMeeting(noteId, "all")}>Copy everything</CopyButton>
          {writing.able && !isWorking(meeting) && meeting.status !== "failed" && (
            <Button small look="quiet" onClick={() => (meeting.edited ? setAsking(true) : again())}>
              Write again
            </Button>
          )}
        </div>
      )}
      <Next {...props} />
      {meeting.written ? (
        <>
          <p className="hint sum-draft">
            <b>Draft.</b> Written by a model on this computer, which can be wrong. The transcript is what counts.
          </p>
          <Summary meeting={meeting} there={there} onOpen={onOpen} onSaved={onSaved} />
          {sectionsOf(meeting.written).some((x) => x.items.some((i) => i.from.length)) && (
            <p className="hint pane-foot">Choose a line with a time to see where it was said.</p>
          )}
        </>
      ) : (
        empty && <Nothing />
      )}
      {asking && (
        <Confirm title="Replace your summary?" text="You have changed this summary. Writing it again replaces it, and your changes are lost." confirm="Write it again" cancel="Keep mine" onConfirm={again} onClose={() => setAsking(false)} />
      )}
    </>
  );
}

export function TranscriptPane(props: PaneProps & { marked: ReadonlySet<number> | null; typed: boolean; onBack: () => void }) {
  const { noteId, meeting, said, marked, typed, onBack } = props;
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const words = anyWords(said);
  const discard = async () => {
    setBusy(true);
    try {
      await api.discardMeeting(noteId);
      toast({ text: typed ? "Recording and transcript deleted. Your own notes are still here." : "Recording deleted." });
      // With nothing of the person's own in it, the note goes too.
      if (!typed) go("notes");
    } catch (error) {
      tell(error);
      setBusy(false);
      setAsking(false);
    }
  };
  const empty = said.lines !== null && !words && !isWorking(meeting);
  return (
    <>
      {!empty && (
        <div className="pane-head">
          {marked && (
            <Button small onClick={onBack}>
              <BackIcon /> Summary
            </Button>
          )}
          {words && (
            <CopyButton look={marked ? "plain" : "primary"} copy={() => api.copyMeeting(noteId, "transcript")}>
              Copy
            </CopyButton>
          )}
          {meeting.hasAudio && !isWorking(meeting) && (
            <Button small look="quiet" onClick={() => api.deleteMeetingAudio(noteId).then(() => toast({ text: "The sound is deleted. The words stay." }), tell)}>
              Delete the sound
            </Button>
          )}
          <Button small look="quiet" onClick={() => setAsking(true)}>
            Delete recording and transcript
          </Button>
        </div>
      )}
      {!meeting.written && <Next {...props} quiet />}
      {empty ? <Nothing onDelete={() => setAsking(true)} /> : <Transcript noteId={noteId} meeting={meeting} said={said} marked={marked} able={props.writing.able === true} />}
      {asking && (
        <Confirm
          title={words ? "Delete recording and transcript?" : "Delete this recording?"}
          text={`${words ? "The summary goes too. " : ""}${typed ? "What you typed in My notes stays." : "The note goes as well, because you typed nothing in it."} This cannot be undone.`}
          confirm="Delete it"
          busy={busy}
          onConfirm={() => void discard()}
          onClose={() => setAsking(false)}
        />
      )}
    </>
  );
}
