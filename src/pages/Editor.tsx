import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { api, errorMessage } from "../lib/api";
import { useApp, useDelayed } from "../lib/store";
import { plural, wordCount } from "../lib/format";
import { NoteSaver, noteName, type SaveState } from "../lib/noteSaver";
import { go } from "../lib/route";
import { toast } from "../lib/toast";
import { deleteWithUndo } from "../lib/undo";
import type { Meeting, Note } from "../lib/types";
import { Button } from "../ui/controls";
import { BackIcon, MeetingIcon, MicIcon, PinIcon, StopIcon, TrashIcon } from "../ui/Icons";
import { Tabs } from "../ui/Tabs";
import { Facts, SummaryPane, TranscriptPane } from "../meeting/After";
import { liveNote, useMeetingState } from "../meeting/data";
import { LiveStrip, LiveWarning, LiveWords } from "../meeting/Live";
import { PARTS, useNoteMeeting, type Part } from "../meeting/useNoteMeeting";

const SAVING: Record<SaveState, string> = { saved: "Saved", waiting: "Saving", saving: "Saving", failed: "Not saved. Trying again" };
const LIVE_PARTS = [
  { value: "notes", label: "My notes" },
  { value: "transcript", label: "Transcript" },
] as const;

interface EditorProps {
  way: number;
  note: Note;
  /** What the list knows about its meeting, if it has one. */
  listed: Meeting | undefined;
  onSaved: (notes: Note[]) => void;
  onMade: (id: string) => void;
  /** Record into the note that the function gives. */
  onRecord: (into: () => Promise<string | null>) => void;
}

export function Editor({ way, note, listed, onSaved, onMade, onRecord }: EditorProps) {
  const [draft, setDraft] = useState(note);
  const [state, setState] = useState<SaveState>("saved");
  const [touched, setTouched] = useState(false);
  const { session } = useApp();
  const body = useRef<HTMLTextAreaElement>(null);
  const saved = useRef(onSaved);
  saved.current = onSaved;
  const live = useRef(true);

  const [saver] = useState(
    () =>
      new NoteSaver(note, api.saveNote, (s, notes) => {
        if (notes) saved.current(notes);
        if (!live.current) return;
        setState(s.state);
        if (s.note.id && window.location.hash.endsWith("/notes/new")) {
          // Give the new note its own address without reopening it.
          window.history.replaceState(null, "", `#/notes/${encodeURIComponent(s.note.id)}`);
          onMade(s.note.id);
        }
      }),
  );
  const id = saver.note.id;
  const recording = useMeetingState((s) => liveNote(s) === id && Boolean(id));
  // Another note is being recorded into. There is only one recording at a time.
  const taken = useMeetingState((s) => liveNote(s) !== null);
  const meeting = useNoteMeeting(id, listed, recording, body);
  const has = meeting.any;

  // Another window or a dictation may have changed it. Take that, unless you are in the middle of typing.
  useEffect(() => {
    if (saver.state === "saved" && note.id && note.id === saver.note.id && note.updatedAt > saver.note.updatedAt) {
      saver.note = note;
      setDraft(note);
    }
  }, [note, saver]);

  useEffect(() => {
    live.current = true;
    const flush = () => void saver.flush();
    const hide = () => document.hidden && flush();
    window.addEventListener("pagehide", flush);
    window.addEventListener("blur", flush);
    document.addEventListener("visibilitychange", hide);
    return () => {
      live.current = false;
      window.removeEventListener("pagehide", flush);
      window.removeEventListener("blur", flush);
      document.removeEventListener("visibilitychange", hide);
      flush();
    };
  }, [saver]);

  const edit = (change: Partial<Pick<Note, "title" | "body" | "pinned">>) => {
    setTouched(true);
    setDraft((d) => ({ ...d, ...change }));
    saver.edit(change);
  };

  // The page grows with the text, so there is one scroll bar and not two. Beside the words of a
  // running meeting it has a place of its own size instead.
  useLayoutEffect(() => {
    const el = body.current;
    if (!el) return;
    if (recording) return void (el.style.height = "");
    if (has && meeting.part !== "notes") return;
    const y = window.scrollY;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight}px`;
    if (window.scrollY !== y) window.scrollTo(0, y);
  }, [draft.body, recording, has, meeting.part]);

  const listening = session.kind === "listening" || session.kind === "arming";
  const dictate = useCallback(() => {
    const el = body.current;
    if (!el) return;
    if (document.activeElement !== el) {
      el.focus({ preventScroll: true });
      if (!listening) el.setSelectionRange(el.value.length, el.value.length);
    }
    (listening ? api.finishSession() : api.startSession("handsFree")).catch((error) => toast({ text: errorMessage(error), tone: "problem" }));
  }, [listening]);

  const remove = () => {
    const throwAway = () => {
      const noteId = saver.note.id;
      // It never got as far as being saved: it is empty, or saving fails. It must not be saved later.
      if (!noteId) return saver.discard();
      // Of a meeting, a part can be gone when the rest could not be deleted. The reason says which.
      deleteWithUndo("notes", [noteId], `“${noteName(saver.note)}” is deleted${has ? ", with your notes, the summary and the transcript" : ""}.`, () => api.deleteNote(noteId), has ? "" : undefined);
    };
    const saving = saver.flush();
    // One that was only just typed is saved first, so that it is deleted like any other, with its Undo.
    if (saver.note.id) throwAway();
    else void saving.then(throwAway);
    go("notes");
  };

  const record = () =>
    onRecord(async () => {
      await saver.flush();
      const { id: noteId, title, body: text } = saver.note;
      if (!noteId && (title.trim() || text.trim())) throw { code: "storage", message: "This note could not be saved yet, so the recording did not start. Try again in a moment." };
      return noteId || null;
    });

  const slowSave = useDelayed(state === "saving" || state === "waiting", 700);
  const words = wordCount(draft.body);
  const panels = useId();

  const dictateButton = (
    // Pressing the button must not take the cursor out of the note.
    <Button small look={listening ? "primary" : "plain"} onMouseDown={(ev) => ev.preventDefault()} onClick={dictate}>
      {listening ? <StopIcon /> : <MicIcon />} {listening ? "Finish" : "Dictate"}
    </Button>
  );
  const saving = (
    <span className="mono muted editor-state" role="status">
      {touched || state === "failed" ? (state === "saved" ? SAVING.saved : slowSave || state === "failed" ? SAVING[state] : "") : ""}
    </span>
  );

  return (
    <article className="editor" data-way={way || undefined} data-meeting={recording ? "live" : has ? "over" : undefined} data-part={has ? (meeting.part ?? "none") : undefined} aria-label={noteName(draft)}>
      <div className="editor-bar">
        <button type="button" className="icon-btn editor-back" aria-label="All notes" onClick={() => go("notes")}>
          <BackIcon />
        </button>
        {recording ? (
          <LiveStrip />
        ) : (
          <>
            {has ? (
              <Tabs id={panels} label="Parts of this note" value={meeting.part} tabs={PARTS} onChange={meeting.choose} />
            ) : (
              <>
                {dictateButton}
                {!taken && (
                  <Button small onClick={record} aria-label="Record a meeting into this note" title="Record a meeting into this note">
                    <MeetingIcon /> <span className="record-word">Record a meeting</span>
                  </Button>
                )}
              </>
            )}
            {saving}
            {!has && <span className="mono muted editor-count">{plural(words, "word")}</span>}
            <button type="button" className="icon-btn" aria-pressed={draft.pinned} aria-label="Keep at the top" title={draft.pinned ? "Stop keeping at the top" : "Keep at the top"} onClick={() => edit({ pinned: !draft.pinned })}>
              <PinIcon on={draft.pinned} />
            </button>
            <Button small look="quiet" className={has ? "note-delete" : ""} aria-label={has ? "Delete note" : undefined} title={has ? "Delete note" : undefined} onClick={remove}>
              {has && <TrashIcon />}
              <span>{has ? "Delete note" : "Delete"}</span>
            </Button>
          </>
        )}
      </div>
      {recording && <LiveWarning />}
      <input
        className="editor-title"
        aria-label="Title"
        placeholder="Title"
        maxLength={200}
        dir="auto"
        value={draft.title}
        onChange={(ev) => edit({ title: ev.target.value })}
        onKeyDown={(ev) => {
          if (ev.key === "Enter" && !ev.nativeEvent.isComposing) {
            ev.preventDefault();
            body.current?.focus();
          }
        }}
      />
      {has && !recording && meeting.now && <Facts meeting={meeting.now} />}
      {recording && <Tabs className="live-tabs" id={panels} label="Parts of this note" value={meeting.part === "transcript" ? "transcript" : "notes"} tabs={LIVE_PARTS} onChange={meeting.choose} />}
      <div className="panes">
        <section className="pane pane-notes" id={`${panels}-notes`} data-way={has && !recording ? meeting.way || undefined : undefined} {...panel(has, panels, "notes", recording)}>
          {has && (
            <div className="pane-head">
              {recording ? <h2>My notes</h2> : <span className="mono muted">{plural(words, "word")}</span>}
              {recording && saving}
              {dictateButton}
            </div>
          )}
          <textarea ref={body} className="editor-body" aria-label={has ? "My notes" : "Note"} placeholder={has ? "Only you write here. Uttered never changes it." : "Write, or press Dictate and talk"} dir="auto" autoFocus={!note.id} value={draft.body} onChange={(ev) => edit({ body: ev.target.value })} />
        </section>
        {has && (
          <section className="pane pane-words" id={`${panels}-transcript`} data-way={!recording ? meeting.way || undefined : undefined} {...panel(has, panels, "transcript", recording)}>
            {recording && (
              <div className="pane-head">
                <h2>Transcript</h2>
              </div>
            )}
            {!meeting.now ? null : recording ? (
              <LiveWords noteId={id} meeting={meeting.now} said={meeting.said} />
            ) : (
              <TranscriptPane noteId={id} meeting={meeting.now} said={meeting.said} marked={meeting.marked} writing={meeting.writing} yours={{ typed: Boolean(draft.body.trim()), title: draft.title, pinned: draft.pinned, save: () => saver.flush() }} onBack={() => meeting.choose("summary")} />
            )}
          </section>
        )}
        {has && !recording && (
          <section className="pane pane-summary" id={`${panels}-summary`} data-way={meeting.way || undefined} {...panel(has, panels, "summary", false)}>
            {meeting.now && <SummaryPane noteId={id} meeting={meeting.now} said={meeting.said} writing={meeting.writing} onOpen={meeting.open} onSaved={meeting.set} />}
          </section>
        )}
      </div>
    </article>
  );
}

const panel = (has: boolean, id: string, part: Part, recording: boolean) =>
  !has ? {} : recording ? { "aria-label": part === "notes" ? "My notes" : "Transcript" } : { role: "tabpanel", "aria-labelledby": `${id}-tab-${part}` };
