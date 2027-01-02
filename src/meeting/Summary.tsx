import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { api, errorMessage } from "../lib/api";
import { clockTime } from "../lib/format";
import { toast } from "../lib/toast";
import type { Meeting, Written, WrittenItem } from "../lib/types";
import { Button, Progress } from "../ui/controls";
import { CloseIcon, EditIcon } from "../ui/Icons";
import { liveNote, useMeetingState } from "./data";
import { addItem, changeItem, placeOf, putBack, sectionsOf, type SectionKey } from "./written";

/** A line that someone is working on. It is kept outside the list, because the list can be written again meanwhile. */
export interface Editing {
  key: SectionKey;
  at: number;
  item: WrittenItem;
  draft: { text: string; owner: string; due: string };
}

interface SummaryProps {
  noteId: string;
  /** Null for the moment in which it is written again. */
  written: Written | null;
  /** When each line that is still there was said, so nothing leads nowhere. */
  there: ReadonlyMap<number, number>;
  editing: Editing | null;
  onEdit: (editing: Editing | null) => void;
  onOpen: (from: number[]) => void;
  onSaved: (meeting: Meeting) => void;
}

/** What was written, on silver. Each line leads to where it was said, and can be changed or taken out. */
export function Summary({ noteId, written, there, editing, onEdit, onOpen, onSaved }: SummaryProps) {
  // One change after the other, each to the summary as it is by then.
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const change = (make: (now: Written) => Written | null): Promise<boolean> => {
    const job = queue.current.then(async () => {
      try {
        const now = (await api.getMeeting(noteId))?.written;
        const next = now ? make(now) : null;
        if (!next) {
          toast({ text: "That line is not in the summary any more.", tone: "problem" });
          return false;
        }
        onSaved(await api.saveWritten(noteId, next));
        return true;
      } catch (error) {
        toast({ text: `${errorMessage(error)} Your change was not kept.`, tone: "problem" });
        return false;
      }
    });
    queue.current = job;
    return job;
  };
  const remove = async (key: SectionKey, at: number, item: WrittenItem) => {
    const before = written!;
    if (await change((now) => changeItem(now, key, item, at, null))) toast({ text: "Line removed.", action: { label: "Undo", run: () => void change((now) => putBack(now, key, at, before)) } });
  };

  const place = editing && written ? placeOf(written, editing.key, editing.item, editing.at) : -1;
  const form = editing && (
    <Edit
      draft={editing.draft}
      who={editing.key === "actions"}
      ready={written !== null}
      onDraft={(draft) => onEdit({ ...editing, draft })}
      onClose={() => onEdit(null)}
      onSave={async (next) => {
        // If it was written again meanwhile, the line is one more in the new summary.
        if (await change((now) => changeItem(now, editing.key, editing.item, editing.at, next) ?? addItem(now, editing.key, { ...next, from: [] }))) onEdit(null);
      }}
      item={editing.item}
    />
  );
  return (
    <div className="summary">
      {editing && place < 0 && (
        <section className="sum-kept" aria-label="The line you were changing">
          <p className="hint">{written ? "The summary was written again while you were changing this line. Save it to add it to the new one." : "The summary is being written again. You can save this line when it is there."}</p>
          {form}
        </section>
      )}
      {(written ? sectionsOf(written) : []).map((s) => (
        <section key={s.key} data-key={s.key} aria-label={s.title ?? "Short summary"}>
          {s.title && <h2>{s.title}</h2>}
          <ul>
            {s.items.map((item, at) => (
              <li key={at} className="sum-line">
                {editing?.key === s.key && place === at ? (
                  form
                ) : (
                  <>
                    <Said item={item} there={there} onOpen={onOpen} />
                    <span className="sum-tools">
                      <button
                        type="button"
                        className="icon-btn"
                        aria-label={`Change: ${item.text}`}
                        title="Change"
                        onClick={() => onEdit({ key: s.key, at, item, draft: { text: item.text, owner: item.owner ?? "", due: item.due ?? "" } })}
                      >
                        <EditIcon />
                      </button>
                      <button type="button" className="icon-btn" aria-label={`Remove: ${item.text}`} title="Remove" onClick={() => void remove(s.key, at, item)}>
                        <CloseIcon />
                      </button>
                    </span>
                  </>
                )}
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}

function Said({ item, there, onOpen }: { item: WrittenItem; there: ReadonlyMap<number, number>; onOpen: (from: number[]) => void }) {
  const from = item.from.filter((n) => there.has(n));
  const who = [item.owner, item.due].filter(Boolean).join(", ");
  const words = (
    <>
      <span dir="auto">{item.text}</span>
      {who && <span className="sum-who mono">{who}</span>}
    </>
  );
  if (!from.length) return <p className="sum-say">{words}</p>;
  // The time is there to be seen without a mouse: this line leads to a place in the transcript.
  const at = clockTime(Math.min(...from.map((n) => there.get(n)!)));
  return (
    <button type="button" className="sum-say" title="Show where this was said" onClick={() => onOpen(from)}>
      {words}
      <span className="sr">Said at {at}. Show it in the transcript</span>
      <span className="sum-at mono" aria-hidden="true">
        {at}
      </span>
    </button>
  );
}

interface EditProps {
  item: WrittenItem;
  draft: Editing["draft"];
  who: boolean;
  /** There is a summary to put it in. */
  ready: boolean;
  onDraft: (draft: Editing["draft"]) => void;
  onSave: (item: WrittenItem) => Promise<void>;
  onClose: () => void;
}

function Edit({ item, draft, who, ready, onDraft, onSave, onClose }: EditProps) {
  const { text, owner, due } = draft;
  const [busy, setBusy] = useState(false);
  const area = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    const el = area.current!;
    // It can come back in another place while the person is busy elsewhere in the note.
    const at = document.activeElement;
    if (at && at !== document.body && !el.closest(".summary")?.contains(at)) return;
    el.focus();
    el.setSelectionRange(el.value.length, el.value.length);
  }, []);
  useEffect(() => {
    const el = area.current!;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight}px`;
  }, [text]);
  const save = async () => {
    // A second press while it is being saved would add the line once more.
    if (busy || !text.trim() || !ready) return;
    setBusy(true);
    await onSave({ ...item, text: text.trim(), owner: owner.trim() || null, due: due.trim() || null });
    setBusy(false);
  };
  const keys = (ev: KeyboardEvent) => {
    if (ev.key === "Escape") {
      ev.stopPropagation();
      onClose();
    } else if (ev.key === "Enter" && !ev.shiftKey && !ev.nativeEvent.isComposing) {
      ev.preventDefault();
      void save();
    }
  };
  return (
    <form
      className="sum-edit"
      onKeyDown={keys}
      onSubmit={(ev) => {
        ev.preventDefault();
        void save();
      }}
    >
      <textarea ref={area} className="bare" aria-label="Line" rows={1} dir="auto" value={text} onChange={(ev) => onDraft({ ...draft, text: ev.target.value })} />
      <div className="sum-edit-row">
        {who && (
          <>
            <input className="bare mono" aria-label="Who" placeholder="Who" value={owner} onChange={(ev) => onDraft({ ...draft, owner: ev.target.value })} />
            <input className="bare mono" aria-label="When" placeholder="When" value={due} onChange={(ev) => onDraft({ ...draft, due: ev.target.value })} />
          </>
        )}
        <span className="sum-edit-do">
          <Button small look="quiet" onClick={onClose}>
            Cancel
          </Button>
          <Button small look="primary" type="submit" busy={busy} disabled={!text.trim() || !ready} onClick={undefined}>
            Save
          </Button>
        </span>
      </div>
    </form>
  );
}

/** Something is being finished. The rest of the note can be used meanwhile. */
export function Working({ meeting, lastWords, onStop }: { meeting: Meeting; lastWords: number | null; onStop: () => void }) {
  const words = lastWords !== null || meeting.status === "transcribing";
  const value = words ? (lastWords ?? meeting.progress) : meeting.progress;
  const other = useMeetingState((s) => liveNote(s) !== null);
  return (
    <div className="offer" role="status">
      <div className="offer-say">
        <p>
          {words
            ? "Writing down the last words."
            : meeting.status === "waiting"
              ? other
                ? "The summary is written once the meeting that is being recorded now has ended."
                : "The summary is next. You can go on with something else."
              : "Writing the summary. You can go on with something else."}
        </p>
        {(words || meeting.status === "writing") && <Progress label={words ? "Last words" : "Summary"} value={value ?? 0} busy={value === null} />}
      </div>
      {!words && (
        <Button small onClick={onStop}>
          Stop
        </Button>
      )}
    </div>
  );
}
