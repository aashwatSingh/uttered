import { useId, useMemo, useRef, useState, type FormEvent } from "react";
import { api, errorMessage } from "../lib/api";
import { useCollection } from "../lib/collection";
import { count, plural } from "../lib/format";
import { toast } from "../lib/toast";
import type { DictionaryEntry } from "../lib/types";
import { Button, Field, Ghosts, Problem } from "../ui/controls";
import { Dialog } from "../ui/Dialog";
import { SearchIcon, StarIcon } from "../ui/Icons";

const LIMIT = 60;
const blank: DictionaryEntry = { id: "", word: "", soundsLike: [], starred: false, source: "manual", createdAt: 0 };
export const splitForms = (text: string) => [...new Set(text.split(/[,;\n]/).map((s) => s.trim()).filter(Boolean))];

export function Dictionary() {
  const words = useCollection<DictionaryEntry>({
    kind: "dictionary",
    event: "dictionaryChanged",
    load: api.listDictionary,
    save: api.saveDictionaryEntry,
    remove: api.deleteDictionaryEntry,
  });
  const [query, setQuery] = useState("");
  const [editing, setEditing] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);

  const shown = useMemo(() => {
    const q = query.trim().toLowerCase();
    return words.items
      .filter((w) => !q || [w.word, ...w.soundsLike].some((s) => s.toLowerCase().includes(q)))
      .sort((a, b) => Number(b.starred) - Number(a.starred) || a.word.localeCompare(b.word));
  }, [words.items, query]);

  return (
    <>
      <h1>Dictionary</h1>
      <p className="lede">Names and terms that should always be spelled your way.</p>
      <WordForm entry={blank} onSave={words.save} />
      {words.error && !words.data ? (
        <Problem title="Your dictionary did not load" message={words.error} onRetry={words.reload} />
      ) : (
        <section className="panel" aria-label="Your words">
          <div className="panel-head">
            <h2>{words.data ? plural(words.items.length, "word") : "Words"}</h2>
            <div className="head-tools">
              {words.items.length > 5 && (
                <div className="search">
                  <SearchIcon />
                  <input data-search type="search" className="input" placeholder="Search" aria-label="Search your dictionary" value={query} spellCheck={false} onChange={(ev) => setQuery(ev.target.value)} />
                </div>
              )}
              <Button small look="quiet" onClick={() => setImporting(true)}>
                Import
              </Button>
            </div>
          </div>
          {!words.data ? (
            <Ghosts rows={4} what="your dictionary" />
          ) : !words.items.length ? (
            <p className="none">No words yet. Start with the name people get wrong most often.</p>
          ) : !shown.length ? (
            <p className="none">Nothing matches “{query.trim()}”.</p>
          ) : (
            <ul className="lines">
              {shown.map((w) =>
                editing === w.id ? (
                  <li key={w.id} className="line-edit">
                    <WordForm entry={w} onSave={words.save} onClose={() => setEditing(null)} />
                  </li>
                ) : (
                  <li key={w.id} className="line">
                    <button
                      type="button"
                      className="icon-btn"
                      aria-pressed={w.starred}
                      aria-label={`Keep ${w.word} at the top`}
                      title={w.starred ? "Stop keeping at the top" : "Keep at the top"}
                      onClick={() => words.saveQuietly({ ...w, starred: !w.starred })}
                    >
                      <StarIcon on={w.starred} />
                    </button>
                    <div className="line-main">
                      <b>{w.word}</b>
                      {w.soundsLike.length > 0 && (
                        <span className="heard">
                          <span className="sr">Also when it hears </span>
                          {w.soundsLike.map((s) => (
                            <span key={s} className="heard-as">
                              {s}
                            </span>
                          ))}
                        </span>
                      )}
                    </div>
                    {w.source === "learned" && <span className="chip chip-faint">learned</span>}
                    <div className="line-tools">
                      <Button small look="quiet" aria-label={`Edit ${w.word}`} onClick={() => setEditing(w.id)}>
                        Edit
                      </Button>
                      <Button small look="quiet" aria-label={`Delete ${w.word}`} onClick={() => words.remove(w, `“${w.word}” deleted.`)}>
                        Delete
                      </Button>
                    </div>
                  </li>
                ),
              )}
            </ul>
          )}
        </section>
      )}
      {importing && <Import onClose={() => setImporting(false)} />}
    </>
  );
}

function WordForm({ entry, onSave, onClose }: { entry: DictionaryEntry; onSave: (e: DictionaryEntry) => Promise<string | null>; onClose?: () => void }) {
  const [word, setWord] = useState(entry.word);
  const [heard, setHeard] = useState(entry.soundsLike.join(", "));
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const form = useRef<HTMLFormElement>(null);

  const submit = async (ev: FormEvent) => {
    ev.preventDefault();
    if (busy) return;
    const clean = word.trim();
    if (!/[\p{L}\p{N}]/u.test(clean)) {
      setError(clean ? "Use at least one letter or number." : "Type a word first.");
      form.current?.querySelector("input")?.focus();
      return;
    }
    const forms = splitForms(heard).filter((s) => s.toLowerCase() !== clean.toLowerCase() || s !== clean);
    if (forms.some((s) => s.length > LIMIT)) return setError(`Keep each spelling under ${LIMIT} characters.`);
    setBusy(true);
    const problem = await onSave({ ...entry, word: clean, soundsLike: forms, createdAt: entry.createdAt || Date.now() });
    setBusy(false);
    setError(problem);
    if (problem) return;
    if (onClose) return onClose();
    setWord("");
    setHeard("");
    form.current?.querySelector("input")?.focus();
  };

  return (
    <form
      ref={form}
      className="word-form"
      onSubmit={(ev) => void submit(ev)}
      onKeyDown={(ev) => {
        if (ev.key === "Escape" && onClose) onClose();
      }}
    >
      <Field label="Write" value={word} maxLength={LIMIT} autoFocus={Boolean(onClose)} spellCheck={false} placeholder="Siobhan" error={error} onChange={(ev) => (setWord(ev.target.value), setError(null))} />
      <Field label="When it hears" value={heard} maxLength={400} spellCheck={false} placeholder="shivorn, she vaughn" onChange={(ev) => (setHeard(ev.target.value), setError(null))} />
      <div className="form-tools">
        <Button type="submit" look="primary" busy={busy}>
          {onClose ? "Save" : "Add"}
        </Button>
        {onClose && (
          <Button look="quiet" onClick={onClose}>
            Cancel
          </Button>
        )}
      </div>
    </form>
  );
}

function Import({ onClose }: { onClose: () => void }) {
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const area = useId();
  const file = useRef<HTMLInputElement>(null);
  const lines = text.split(/\r?\n/).filter((l) => l.trim()).length;

  const send = async () => {
    setBusy(true);
    try {
      const { added, skipped } = await api.importWords(text);
      toast({ text: `${plural(added, "word")} added.${skipped ? ` ${count(skipped)} skipped because you had them already or they were not words.` : ""}` });
      onClose();
    } catch (reason) {
      setError(errorMessage(reason));
      setBusy(false);
    }
  };

  return (
    <Dialog title="Import words" onClose={onClose}>
      <div className="field">
        <label htmlFor={area}>One word on each line. To fix a mishearing, write what it hears, a comma, then the right word.</label>
        <textarea id={area} data-first className="input input-mono" rows={8} spellCheck={false} placeholder={"Wellington\ncastrol bay, Kestrel Bay"} value={text} onChange={(ev) => setText(ev.target.value)} />
      </div>
      {error && (
        <p className="wrong" role="alert">
          {error}
        </p>
      )}
      <div className="dialog-actions">
        <input
          ref={file}
          type="file"
          accept=".txt,.csv,text/plain,text/csv"
          hidden
          onChange={(ev) => {
            const picked = ev.target.files?.[0];
            if (!picked) return;
            if (picked.size > 5_000_000) return setError("That file is over 5 MB. Split it into smaller ones.");
            picked.text().then(setText, () => setError("That file could not be read."));
            ev.target.value = "";
          }}
        />
        <Button look="quiet" onClick={() => file.current?.click()}>
          Open a file
        </Button>
        <Button look="primary" busy={busy} disabled={!lines} onClick={() => void send()}>
          {lines ? `Import ${plural(lines, "line")}` : "Import"}
        </Button>
      </div>
    </Dialog>
  );
}
