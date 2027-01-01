import { useCallback, useState } from "react";
import { api, errorMessage } from "../lib/api";
import { bytes } from "../lib/format";
import { useApp, useEvent, useResource } from "../lib/store";
import { toast } from "../lib/toast";
import type { MeetingSettings, Writer } from "../lib/types";
import { Button, Ghosts, Problem, Progress } from "../ui/controls";
import { Confirm } from "../ui/Dialog";
import { downloadText } from "../ui/Models";

/** The list of models is empty: too little memory, too old a processor, or the program that writes is not there. */
export const CANNOT_WRITE = "Uttered cannot write summaries on this computer, so its meetings have a transcript and no summary.";

/** The models that can write a summary, and what can be done with them. */
export function useWriters() {
  const list = useResource("writers", api.listWriters);
  const [busy, setBusy] = useState<string | null>(null);
  const { set, reload } = list;
  useEvent("modelProgress", (p) => {
    if (["done", "failed", "cancelled"].includes(p.phase)) reload();
  });
  // Sent once the list says what became of a download.
  useEvent("settingsChanged", reload);
  const run = useCallback(
    async (id: string, action: (id: string) => Promise<Writer[]>) => {
      setBusy(id);
      try {
        set(await action(id));
      } catch (error) {
        toast({ text: errorMessage(error), tone: "problem" });
        reload();
      } finally {
        setBusy(null);
      }
    },
    [set, reload],
  );
  return {
    writers: list.data,
    error: list.error,
    reload,
    busy,
    download: (id: string) => void run(id, api.downloadWriter),
    cancel: (id: string) => void run(id, api.cancelWriter),
    remove: (id: string) => void run(id, api.deleteWriter),
  };
}

/** The one that would write now. */
export function writerInUse(writers: readonly Writer[] | undefined, settings: MeetingSettings): Writer | undefined {
  const there = writers?.filter((w) => w.state === "ready") ?? [];
  return there.find((w) => w.id === settings.writer) ?? there.find((w) => w.recommended) ?? there[0];
}

/** Every writing model, for the settings page. */
export function WriterList({ settings, onUse }: { settings: MeetingSettings; onUse: (id: string) => void }) {
  const state = useWriters();
  const { progress } = useApp();
  const [deleting, setDeleting] = useState<Writer | null>(null);
  const { writers, busy } = state;
  if (!writers) return state.error ? <Problem title="The list of writing models did not load" message={state.error} onRetry={state.reload} /> : <Ghosts rows={2} what="the writing models" />;
  const used = writerInUse(writers, settings);
  if (!writers.length) return <p className="hint writers-none">{CANNOT_WRITE}</p>;
  return (
    <ul className="models">
      {writers.map((w) => {
        const p = progress[w.id];
        const coming = w.state === "downloading";
        const checking = p?.phase === "verifying" || p?.phase === "unpacking";
        const part = w.state === "absent" && (p?.phase === "cancelled" || p?.phase === "failed") ? p.receivedBytes : 0;
        return (
          <li key={w.id} className="model">
            <div className="model-say">
              <h3>
                {w.name}
                {w === used && <span className="chip chip-strong">In use</span>}
                {w !== used && w.recommended && <span className="chip chip-faint">Suggested</span>}
                {w.state === "broken" && <span className="chip chip-out">Damaged</span>}
              </h3>
              <p className="hint">{w.description}</p>
              <p className="model-facts mono muted">{w.state === "ready" ? `${bytes(w.diskBytes)} on disk` : `${bytes(w.downloadBytes)} to download`}</p>
              {coming && (
                <div className="model-progress">
                  <Progress label={`${w.name} download`} value={(p?.receivedBytes ?? 0) / w.downloadBytes} busy={checking} />
                  <span className="mono muted">{downloadText(p, w)}</span>
                </div>
              )}
              {!coming && w.state !== "ready" && p?.phase === "failed" && (
                <p className="wrong" role="alert">
                  {p.error || "The download stopped."}
                </p>
              )}
              {w.state === "broken" && <p className="wrong">Some of it is missing or changed. Download it again.</p>}
            </div>
            <div className="model-do">
              {coming ? (
                !checking && (
                  <Button small aria-label={`Stop downloading ${w.name}`} onClick={() => state.cancel(w.id)}>
                    Stop
                  </Button>
                )
              ) : w.state === "ready" ? (
                <>
                  {w !== used && (
                    <Button small look="primary" aria-label={`Use this: ${w.name}`} onClick={() => onUse(w.id)}>
                      Use this
                    </Button>
                  )}
                  <Button small look="quiet" busy={busy === w.id} aria-label={`Delete ${w.name}`} onClick={() => setDeleting(w)}>
                    Delete
                  </Button>
                </>
              ) : (
                <Button small look={w.recommended && !used ? "primary" : "plain"} busy={busy === w.id} aria-label={`${part ? "Carry on downloading" : "Download"} ${w.name}`} onClick={() => state.download(w.id)}>
                  {part ? "Carry on" : w.state === "broken" ? "Download again" : "Download"}
                </Button>
              )}
            </div>
          </li>
        );
      })}
      {deleting && (
        <Confirm
          title={`Delete ${deleting.name}?`}
          text={`This frees ${bytes(deleting.diskBytes)}. Summaries you have stay. ${writers.some((w) => w !== deleting && w.state === "ready") ? "The other model writes the next ones." : "New meetings then have a transcript and no summary."}`}
          confirm="Delete"
          onClose={() => setDeleting(null)}
          onConfirm={() => {
            state.remove(deleting.id);
            setDeleting(null);
          }}
        />
      )}
    </ul>
  );
}

/** Without a model there is no summary. Says what it takes, and gets it. */
export function WriterOffer({ state }: { state: ReturnType<typeof useWriters> }) {
  const { progress } = useApp();
  const model = state.writers?.find((w) => w.state === "downloading") ?? state.writers?.find((w) => w.recommended) ?? state.writers?.[0];
  if (!model) return null;
  const p = progress[model.id];
  if (model.state === "downloading") {
    const checking = p?.phase === "verifying" || p?.phase === "unpacking";
    return (
      <div className="offer">
        <div className="offer-say">
          <p>The writing model is on its way.</p>
          <Progress label="Writing model download" value={(p?.receivedBytes ?? 0) / model.downloadBytes} busy={checking} />
          <p className="mono muted">{downloadText(p, model)}</p>
        </div>
        {!checking && (
          <Button small onClick={() => state.cancel(model.id)}>
            Stop
          </Button>
        )}
      </div>
    );
  }
  const part = p?.receivedBytes && (p.phase === "failed" || p.phase === "cancelled");
  return (
    <div className="offer">
      <div className="offer-say">
        <p>A summary needs a writing model. It is downloaded once and then works on this computer, without the internet.</p>
        <p className="hint offer-more">{model.description} Writing takes some minutes, and longer after a long meeting.</p>
        {p?.phase === "failed" && (
          <p className="wrong" role="alert">
            {p.error || "The download stopped."}
          </p>
        )}
      </div>
      <Button small look="primary" busy={state.busy === model.id} onClick={() => state.download(model.id)}>
        {part ? "Carry on" : "Download"}, {bytes(model.downloadBytes - (part ? p.receivedBytes : 0))}
      </Button>
    </div>
  );
}
