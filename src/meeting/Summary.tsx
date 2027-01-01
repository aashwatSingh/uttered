import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import { api, errorMessage } from "../lib/api";
import { clockTime } from "../lib/format";
import { toast } from "../lib/toast";
import type { Meeting, Written, WrittenItem } from "../lib/types";
import { Button, Progress } from "../ui/controls";
import { CloseIcon, EditIcon } from "../ui/Icons";
import { liveNote, useMeetingState } from "./data";
import { sectionsOf, withItem, type SectionKey } from "./written";

interface SummaryProps {
  meeting: Meeting;
  /** When each line that is still there was said, so nothing leads nowhere. */
  there: ReadonlyMap<number, number>;
  onOpen: (from: number[]) => void;
  onSaved: (meeting: Meeting) => void;
}

const same = (a: { key: SectionKey; at: number } | null, key: SectionKey, at: number) => a?.key === key && a.at === at;

/** What was written, on silver. Each line leads to where it was said, and can be changed or taken out. */
export function Summary({ meeting, there, onOpen, onSaved }: SummaryProps) {
  const [editing, setEditing] = useState<{ key: SectionKey; at: number } | null>(null);
  const written = meeting.written!;
  // A new summary has other lines in these places.
  useEffect(() => setEditing(null), [meeting.writtenBy, meeting.status]);

  const save = async (next: Written) => {
    try {
      onSaved(await api.saveWritten(meeting.noteId, next));
      return true;
    } catch (error) {
      toast({ text: `${errorMessage(error)} Your change was not kept.`, tone: "problem" });
      return false;
    }
  };
  const remove = async (key: SectionKey, at: number) => {
    const before = written;
    if (await save(withItem(written, key, at, null))) toast({ text: "Line removed.", action: { label: "Undo", run: () => void save(before) } });
  };

  return (
    <div className="summary">
      {sectionsOf(written).map((s) => (
        <section key={s.key} data-key={s.key} aria-label={s.title ?? "Short summary"}>
          {s.title && <h2>{s.title}</h2>}
          <ul>
            {s.items.map((item, at) => (
              <li key={at} className="sum-line">
                {same(editing, s.key, at) ? (
                  <Edit
                    item={item}
                    who={s.key === "actions"}
                    onClose={() => setEditing(null)}
                    onSave={async (next) => {
                      if (await save(withItem(written, s.key, at, next))) setEditing(null);
                    }}
                  />
                ) : (
                  <>
                    <Said item={item} there={there} onOpen={onOpen} />
                    <span className="sum-tools">
                      <button type="button" className="icon-btn" aria-label={`Change: ${item.text}`} title="Change" onClick={() => setEditing({ key: s.key, at })}>
                        <EditIcon />
                      </button>
                      <button type="button" className="icon-btn" aria-label={`Remove: ${item.text}`} title="Remove" onClick={() => void remove(s.key, at)}>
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

function Edit({ item, who, onSave, onClose }: { item: WrittenItem; who: boolean; onSave: (item: WrittenItem) => Promise<void>; onClose: () => void }) {
  const [text, setText] = useState(item.text);
  const [owner, setOwner] = useState(item.owner ?? "");
  const [due, setDue] = useState(item.due ?? "");
  const [busy, setBusy] = useState(false);
  const area = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    const el = area.current!;
    el.focus();
    el.setSelectionRange(el.value.length, el.value.length);
  }, []);
  useEffect(() => {
    const el = area.current!;
    el.style.height = "auto";
    el.style.height = `${el.scrollHeight}px`;
  }, [text]);
  const save = async () => {
    if (!text.trim()) return;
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
      <textarea ref={area} className="bare" aria-label="Line" rows={1} dir="auto" value={text} onChange={(ev) => setText(ev.target.value)} />
      <div className="sum-edit-row">
        {who && (
          <>
            <input className="bare mono" aria-label="Who" placeholder="Who" value={owner} onChange={(ev) => setOwner(ev.target.value)} />
            <input className="bare mono" aria-label="When" placeholder="When" value={due} onChange={(ev) => setDue(ev.target.value)} />
          </>
        )}
        <span className="sum-edit-do">
          <Button small look="quiet" onClick={onClose}>
            Cancel
          </Button>
          <Button small look="primary" type="submit" busy={busy} disabled={!text.trim()} onClick={undefined}>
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
