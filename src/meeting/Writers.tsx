import { useCallback, useState } from "react";
import { api, errorMessage } from "../lib/api";
import { bytes } from "../lib/format";
import { useApp, useEvent, useResource } from "../lib/store";
import { toast } from "../lib/toast";
import type { MeetingSettings, Writer } from "../lib/types";
import { Button, Progress } from "../ui/controls";
import { downloadText } from "../ui/Models";

/** The models that can write a summary, and what can be done with them. */
export function useWriters() {
  const list = useResource("writers", api.listWriters);
  const [busy, setBusy] = useState<string | null>(null);
  const { set, reload } = list;
  useEvent("modelProgress", (p) => {
    if (["done", "failed", "cancelled"].includes(p.phase)) reload();
  });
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
