import { useId, useRef, useState, type FormEvent } from "react";
import { api } from "../lib/api";
import { useCollection } from "../lib/collection";
import { count } from "../lib/format";
import type { Snippet } from "../lib/types";
import { Button, Ghosts, Problem } from "../ui/controls";

const LIMIT = 4000;
const blank: Snippet = { id: "", trigger: "", expansion: "", createdAt: 0 };

export function Snippets() {
  const snippets = useCollection<Snippet>({
    kind: "snippets",
    event: "snippetsChanged",
    load: api.listSnippets,
    save: api.saveSnippet,
    remove: api.deleteSnippet,
  });
  const [editing, setEditing] = useState<string | null>(null);
  const items = [...snippets.items].sort((a, b) => a.trigger.localeCompare(b.trigger));

  return (
    <>
      <h1>Snippets</h1>
      <p className="lede">Say a few words and have something longer written.</p>
      <SnippetForm entry={blank} onSave={snippets.save} />
      {snippets.error && !snippets.data ? (
        <Problem title="Your snippets did not load" message={snippets.error} onRetry={snippets.reload} />
      ) : !snippets.data ? (
        <Ghosts rows={3} what="your snippets" />
      ) : !items.length ? (
        <p className="none loose">No snippets yet. An address, a booking link or a sign-off is a good first one.</p>
      ) : (
        <ul className="snips">
          {items.map((s) => (
            <li key={s.id}>
              {editing === s.id ? (
                <SnippetForm entry={s} onSave={snippets.save} onClose={() => setEditing(null)} />
              ) : (
                <article className="pair snip" aria-label={s.trigger}>
                  <div className="sheet said">
                    <p>{s.trigger}</p>
                  </div>
                  <div className="sheet written">
                    <p className="snip-text" dir="auto">
                      {s.expansion}
                    </p>
                    <div className="snip-tools">
                      <Button small look="quiet" aria-label={`Edit ${s.trigger}`} onClick={() => setEditing(s.id)}>
                        Edit
                      </Button>
                      <Button small look="quiet" aria-label={`Delete ${s.trigger}`} onClick={() => snippets.remove(s, `“${s.trigger}” deleted.`)}>
                        Delete
                      </Button>
                    </div>
                  </div>
                </article>
              )}
            </li>
          ))}
        </ul>
      )}
    </>
  );
}

function SnippetForm({ entry, onSave, onClose }: { entry: Snippet; onSave: (s: Snippet) => Promise<string | null>; onClose?: () => void }) {
  const [trigger, setTrigger] = useState(entry.trigger);
  const [expansion, setExpansion] = useState(entry.expansion);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const id = useId();
  const say = useRef<HTMLInputElement>(null);
  const write = useRef<HTMLTextAreaElement>(null);

  const submit = async (ev?: FormEvent) => {
    ev?.preventDefault();
    if (busy) return;
    if (!/[\p{L}\p{N}]/u.test(trigger)) {
      setError("Add the words you will say.");
      return say.current?.focus();
    }
    if (!expansion.trim()) {
      setError("Add the text it should write.");
      return write.current?.focus();
    }
    setBusy(true);
    const problem = await onSave({ ...entry, trigger: trigger.trim(), expansion, createdAt: entry.createdAt || Date.now() });
    setBusy(false);
    setError(problem);
    if (problem) return;
    if (onClose) return onClose();
    setTrigger("");
    setExpansion("");
    say.current?.focus();
  };

  return (
    <form
      className="snip-form"
      onSubmit={(ev) => void submit(ev)}
      onKeyDown={(ev) => {
        if (ev.key === "Escape" && onClose) onClose();
        if (ev.key === "Enter" && (ev.ctrlKey || ev.metaKey)) void submit();
      }}
    >
      <div className="pair">
        <div className="sheet said">
          <label htmlFor={`${id}-say`}>When you say</label>
          <input id={`${id}-say`} ref={say} className="bare" value={trigger} maxLength={60} autoFocus={Boolean(onClose)} autoComplete="off" placeholder="my address" onChange={(ev) => (setTrigger(ev.target.value), setError(null))} />
        </div>
        <div className="sheet written">
          <label htmlFor={`${id}-write`}>It writes</label>
          <textarea id={`${id}-write`} ref={write} className="bare" rows={entry.id ? Math.min(10, entry.expansion.split("\n").length + 1) : 2} value={expansion} maxLength={LIMIT} placeholder="12 Harbour Street, Wellington 6011" onChange={(ev) => (setExpansion(ev.target.value), setError(null))} />
        </div>
      </div>
      <div className="form-tools">
        {error ? (
          <p className="wrong" role="alert">
            {error}
          </p>
        ) : (
          <p className="hint">{expansion.length > LIMIT - 500 ? `${count(LIMIT - expansion.length)} characters left.` : "Line breaks are kept. The text is written exactly as it is here."}</p>
        )}
        {onClose && (
          <Button look="quiet" onClick={onClose}>
            Cancel
          </Button>
        )}
        <Button type="submit" look="primary" busy={busy}>
          {onClose ? "Save" : "Add snippet"}
        </Button>
      </div>
    </form>
  );
}
