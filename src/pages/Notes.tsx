import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { api, errorMessage } from "../lib/api";
import { useApp, useDelayed, useResource } from "../lib/store";
import { ago, plural, wordCount } from "../lib/format";
import { NoteSaver, noteName, sortNotes, type SaveState } from "../lib/noteSaver";
import { go, useRoute } from "../lib/route";
import { toast } from "../lib/toast";
import { deleteWithUndo, useHidden } from "../lib/undo";
import type { Note } from "../lib/types";
import { Button, Ghosts, Problem } from "../ui/controls";
import { Glide, useWay } from "../ui/Glide";
import { BackIcon, MicIcon, PinIcon, PlusIcon, StopIcon } from "../ui/Icons";

const fresh = (): Note => ({ id: "", title: "", body: "", updatedAt: Date.now(), pinned: false });

export function Notes() {
  const notes = useResource("notes", api.listNotes, "notesChanged");
  const isHidden = useHidden("notes");
  const { part } = useRoute();
  const list = sortNotes((notes.data ?? []).filter((n) => !isHidden(n.id)));
  // On a wide window the newest note is open from the start. On a narrow one the list comes first.
  const openId = part ?? (list[0]?.id || null);
  const open = part === "new" ? fresh() : (list.find((n) => n.id === openId) ?? null);

  // Once a new note is saved it has an id and a row of its own, but the editor must not reopen.
  const [made, setMade] = useState<string | null>(null);
  const [round, setRound] = useState(0);
  const start = useCallback(() => {
    setMade(null);
    setRound((n) => n + 1);
    go("notes/new");
  }, []);
  const current = part === "new" ? made : openId;
  const editor = part === "new" ? `new ${round}` : (open?.id ?? null);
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
    <div className="notes" data-open={part ? true : undefined}>
      <aside aria-label="All notes">
        <div className="notes-head">
          <h1>Notes</h1>
          <Button small onClick={start}>
            <PlusIcon /> New
          </Button>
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
            {list.map((n) => (
              <li key={n.id}>
                <a href={`#/notes/${encodeURIComponent(n.id)}`} aria-current={n.id === current ? "true" : undefined}>
                  <b dir="auto">
                    {n.pinned && (
                      <>
                        <PinIcon on />
                        <span className="sr">Pinned. </span>
                      </>
                    )}
                    {noteName(n)}
                  </b>
                  <span className="mono muted">{ago(n.updatedAt)}</span>
                </a>
              </li>
            ))}
          </ul>
        )}
      </aside>
      {notes.data && open && <Editor key={editor} way={way} note={open} onSaved={notes.set} onMade={setMade} />}
      {notes.data && !open && (
        <div className="note-none">
          <p>{part ? "That note is not here any more." : "Nothing written yet."}</p>
          <Button look="primary" onClick={start}>
            Start a note
          </Button>
        </div>
      )}
    </div>
  );
}

const SAVING: Record<SaveState, string> = { saved: "Saved", waiting: "Saving", saving: "Saving", failed: "Not saved. Trying again" };

function Editor({ way, note, onSaved, onMade }: { way: number; note: Note; onSaved: (notes: Note[]) => void; onMade: (id: string) => void }) {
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

  // The page grows with the text, so there is one scroll bar and not two.
  useLayoutEffect(() => {
    const el = body.current;
    if (!el) return;
    const y = window.scrollY;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight}px`;
    if (window.scrollY !== y) window.scrollTo(0, y);
  }, [draft.body]);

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
    const id = saver.note.id;
    if (id) {
      void saver.flush();
      deleteWithUndo("notes", [id], `“${noteName(saver.note)}” deleted.`, () => api.deleteNote(id));
    }
    go("notes");
  };

  const slowSave = useDelayed(state === "saving" || state === "waiting", 700);
  const words = wordCount(draft.body);

  return (
    <article className="editor" data-way={way || undefined} aria-label={noteName(draft)}>
      <div className="editor-bar">
        <button type="button" className="icon-btn editor-back" aria-label="All notes" onClick={() => go("notes")}>
          <BackIcon />
        </button>
        {/* Pressing the button must not take the cursor out of the note. */}
        <Button small look={listening ? "primary" : "plain"} onMouseDown={(ev) => ev.preventDefault()} onClick={dictate}>
          {listening ? <StopIcon /> : <MicIcon />} {listening ? "Finish" : "Dictate"}
        </Button>
        <span className="mono muted editor-state" role="status">
          {touched || state === "failed" ? (state === "saved" ? SAVING.saved : slowSave || state === "failed" ? SAVING[state] : "") : ""}
        </span>
        <span className="mono muted editor-count">{plural(words, "word")}</span>
        <button type="button" className="icon-btn" aria-pressed={draft.pinned} aria-label="Keep at the top" title={draft.pinned ? "Stop keeping at the top" : "Keep at the top"} onClick={() => edit({ pinned: !draft.pinned })}>
          <PinIcon on={draft.pinned} />
        </button>
        <Button small look="quiet" onClick={remove}>
          Delete
        </Button>
      </div>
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
      <textarea ref={body} className="editor-body" aria-label="Note" placeholder="Write, or press Dictate and talk" dir="auto" autoFocus={!note.id} value={draft.body} onChange={(ev) => edit({ body: ev.target.value })} />
    </article>
  );
}
