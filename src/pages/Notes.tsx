import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { useResource } from "../lib/store";
import { ago } from "../lib/format";
import { noteName, sortNotes } from "../lib/noteSaver";
import { go, useRoute } from "../lib/route";
import { useHidden } from "../lib/undo";
import type { Note } from "../lib/types";
import { liveNote, useMeetings, useMeetingState } from "../meeting/data";
import { RecordedClock } from "../meeting/Live";
import { useRecord } from "../meeting/Start";
import { stageOf } from "../meeting/words";
import { Button, Ghosts, Problem } from "../ui/controls";
import { Glide, useWay } from "../ui/Glide";
import { MeetingIcon, PinIcon, PlusIcon } from "../ui/Icons";
import { Editor } from "./Editor";

const fresh = (): Note => ({ id: "", title: "", body: "", updatedAt: Date.now(), pinned: false });

export function Notes() {
  const notes = useResource("notes", api.listNotes, "notesChanged");
  const isHidden = useHidden("notes");
  const meetings = useMeetings();
  const recording = useMeetingState(liveNote);
  const paused = useMeetingState((s) => s.kind === "recording" && s.paused);
  const route = useRoute();
  // The tray asks for "record" when the person has not read yet what a recording means.
  const asked = route.part === "record";
  const part = asked ? null : route.part;
  const list = sortNotes((notes.data ?? []).filter((n) => !isHidden(n.id)));
  // On a wide window the newest note is open from the start. On a narrow one the list comes first.
  // The one that is open then stays open, by its id, whatever comes to the top of the list, until
  // another is picked or it is deleted.
  const [held, setHeld] = useState<string | null>(null);
  // Deleted, and its Undo may still come. If it is brought back, the page opens as it did before.
  const [deleted, setDeleted] = useState<string | null>(null);
  const openId = part ?? ((list.some((n) => n.id === held) ? held : list[0]?.id) || null);
  const open = part === "new" ? fresh() : (list.find((n) => n.id === openId) ?? null);

  // Once a new note is saved it has an id and a row of its own, but the editor must not reopen.
  const [made, setMade] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  const start = useCallback(() => {
    setHeld(null);
    setMade(null);
    setRound((n) => n + 1);
    go("notes/new");
  }, []);
  const current = part === "new" ? made : openId;
  if (held && isHidden(held)) {
    setDeleted(held);
    setHeld(null);
  } else if (deleted && list.some((n) => n.id === deleted)) {
    setDeleted(null);
    setHeld(null);
  } else if (current && current !== held && !isHidden(current) && !notes.loading) {
    // Not before the list has been read again: what is kept from the last visit may be old.
    setHeld(current);
  }
  const editor = part === "new" ? `new ${round}` : (open?.id ?? null);
  const meetingOf = (id: string) => meetings.data?.find((m) => m.noteId === id);

  const { set: setNotes } = notes;
  const showing = useRef(current);
  showing.current = current;
  const { record, explain, dialog, busy } = useRecord(
    useCallback(
      async (id: string) => {
        // Its note may be a minute old or new this second. Know it before going there.
        await api.listNotes().then(setNotes, () => undefined);
        if (showing.current !== id || !window.location.hash.includes("notes/")) go(`notes/${id}`);
      },
      [setNotes],
    ),
  );
  const answered = useRef(false);
  useEffect(() => {
    if (!asked) return void (answered.current = false);
    if (answered.current) return;
    answered.current = true;
    explain();
    // Going back to this address later must not ask again.
    window.history.replaceState(null, "", "#/notes");
  }, [asked, explain]);

  const way = useWay(editor, part === "new" ? -1 : list.findIndex((n) => n.id === openId));

  useEffect(() => {
    const key = (ev: KeyboardEvent) => {
      if ((ev.ctrlKey || ev.metaKey) && !ev.shiftKey && !ev.altKey && ev.key === "n") {
        ev.preventDefault();
        start();
      }
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [start]);

  if (notes.error && !notes.data) {
    return (
      <>
        <h1>Notes</h1>
        <Problem title="Your notes did not load" message={notes.error} onRetry={notes.reload} />
      </>
    );
  }
  return (
    <div className="notes" data-open={part ? true : undefined} data-live={(part && recording && current === recording) || undefined}>
      <aside aria-label="All notes">
        <div className="notes-head">
          <h1>Notes</h1>
          <div className="notes-start">
            {recording ? (
              <Button small onClick={() => go(`notes/${recording}`)} title="Go to the recording">
                <RecordedClock paused={paused} named />
              </Button>
            ) : (
              <Button small busy={busy} onClick={() => record()}>
                <MeetingIcon /> Record a meeting
              </Button>
            )}
            <Button small onClick={start}>
              <PlusIcon /> New
            </Button>
          </div>
        </div>
        {!notes.data ? (
          <Ghosts rows={3} what="your notes" />
        ) : !list.length && part !== "new" ? (
          <p className="hint">Thinking out loud works here too. Start a note and talk.</p>
        ) : (
          <ul className="note-list">
            <Glide as="li" to="[aria-current]" on={`${current} ${list.map((n) => n.id)}`} />
            {part === "new" && !made && (
              <li>
                <a href="#/notes/new" aria-current="true">
                  <b>New note</b>
                </a>
              </li>
            )}
            {list.map((n) => {
              const meeting = meetingOf(n.id);
              return (
                <li key={n.id}>
                  <a href={`#/notes/${encodeURIComponent(n.id)}`} aria-current={n.id === current ? "true" : undefined}>
                    <b dir="auto">
                      {n.pinned && (
                        <>
                          <PinIcon on />
                          <span className="sr">Pinned. </span>
                        </>
                      )}
                      {meeting && (
                        <>
                          <MeetingIcon />
                          <span className="sr">Meeting. </span>
                        </>
                      )}
                      {noteName(n)}
                    </b>
                    <span className="mono muted">{n.id === recording ? <RecordedClock paused={paused} /> : `${ago(n.updatedAt)}${meeting ? `, ${stageOf(meeting)}` : ""}`}</span>
                  </a>
                </li>
              );
            })}
          </ul>
        )}
      </aside>
      {notes.data && open && (meetings.data || meetings.error) && (
        <Editor key={editor} way={way} note={open} listed={current ? meetingOf(current) : undefined} onSaved={notes.set} onMade={setMade} onRecord={record} />
      )}
      {notes.data && !open && (
        <div className="note-none">
          <p>{part ? "That note is not here any more." : "Nothing written yet."}</p>
          <Button look="primary" onClick={start}>
            Start a note
          </Button>
        </div>
      )}
      {dialog}
    </div>
  );
}
