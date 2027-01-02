import { useCallback, useRef, useState, type ReactNode } from "react";
import { api, errorMessage } from "../lib/api";
import { bytes, languageName } from "../lib/format";
import { useApp } from "../lib/store";
import { go } from "../lib/route";
import { toast } from "../lib/toast";
import type { AppError, ModelInfo } from "../lib/types";
import { Button, Progress } from "../ui/controls";
import { CopyButton } from "../ui/CopyButton";
import { Dialog } from "../ui/Dialog";
import { downloadText, useModelActions } from "../ui/Models";
import { meetingSettings } from "./data";
import { NOTICE } from "./words";

/** Only these give the time of each word, which a meeting cannot do without. */
const canListen = (m: ModelInfo) => m.id.startsWith("parakeet");

const WHERE: Record<string, { label: string; page: string }> = {
  micMissing: { label: "Microphone", page: "settings/microphone" },
  micBlocked: { label: "Show me", page: "settings/microphone" },
};

type Target = () => Promise<string | null>;
const aNewNote: Target = async () => null;

/**
 * The way into a recording: first a speech model that can do it, then once the words about telling
 * the others, then the recording itself. `started` gets the id of its note.
 */
export function useRecord(started: (noteId: string) => void): { record: (into?: Target) => void; explain: () => void; dialog: ReactNode; busy: boolean } {
  const { settings, models, change } = useApp();
  const [ask, setAsk] = useState<"model" | "told" | null>(null);
  const [busy, setBusy] = useState(false);
  const target = useRef<Target>(aNewNote);
  const { told } = meetingSettings(settings);
  const able = !models || models.some((m) => canListen(m) && m.state === "ready");

  const start = useCallback(async () => {
    setBusy(true);
    // Opening both sides can take seconds. The note is there before that, and has Stop.
    let opened = "";
    let fresh = false;
    const off = api.on("meeting", (state) => {
      if (state.kind !== "starting" || opened) return;
      opened = state.noteId;
      setAsk(null);
      started(opened);
    });
    try {
      const into = await target.current();
      fresh = into === null;
      const noteId = await api.startMeeting(into);
      setAsk(null);
      if (!opened) started(noteId);
    } catch (error) {
      const { code } = error as AppError;
      // The note that was made for it is gone again.
      if (opened && fresh) go("notes");
      if (code === "meetingNoModel") return setAsk("model");
      setAsk(null);
      // Stop was pressed before it began.
      if (code === "cancelled") return;
      const where = WHERE[code];
      toast({ text: errorMessage(error), tone: "problem", action: where && { label: where.label, run: () => go(where.page) }, ms: 9000 });
    } finally {
      off();
      setBusy(false);
    }
  }, [started]);

  const record = useCallback(
    (into: Target = aNewNote) => {
      target.current = into;
      if (!able) setAsk("model");
      else if (!told) setAsk("told");
      else void start();
    },
    [able, told, start],
  );
  /** From the tray: says what there is to know, and starts nothing by itself. */
  const explain = useCallback(() => {
    target.current = aNewNote;
    setAsk(able ? "told" : "model");
  }, [able]);

  const dialog =
    ask === "told" ? (
      <Told
        busy={busy}
        onClose={() => setAsk(null)}
        onStart={async () => {
          if (told || (await change({ meetings: { told: true } }))) await start();
        }}
      />
    ) : ask === "model" ? (
      <NeedsModel onClose={() => setAsk(null)} onReady={() => (told ? void start() : setAsk("told"))} />
    ) : null;
  return { record, explain, dialog, busy };
}

function Told({ busy, onClose, onStart }: { busy: boolean; onClose: () => void; onStart: () => Promise<void> }) {
  return (
    <Dialog title="Before you record" onClose={onClose}>
      <div className="told-say">
        <p>Uttered records both sides of the call: your microphone, and everything this computer plays. It all stays on this computer.</p>
        <p>
          <b>Tell the others first.</b> Some places require that everyone agrees. You can paste this into the chat of the call:
        </p>
      </div>
      <div className="told-notice sheet written">
        <p>{NOTICE}</p>
        <CopyButton copy={() => api.copyText(NOTICE)}>Copy</CopyButton>
      </div>
      <div className="dialog-actions">
        <Button onClick={onClose}>Not now</Button>
        <Button look="primary" busy={busy} data-first onClick={() => void onStart()}>
          Start recording
        </Button>
      </div>
    </Dialog>
  );
}

function NeedsModel({ onClose, onReady }: { onClose: () => void; onReady: () => void }) {
  const { models, progress, settings } = useApp();
  const actions = useModelActions();
  const able = (models ?? []).filter(canListen);
  const { language } = settings;
  const knows = (m: ModelInfo) => language === "auto" || m.languages.includes(language.split(/[-_]/)[0]!);
  const best = able.find((m) => m.state === "ready") ?? able.find((m) => m.state === "downloading") ?? able.find((m) => m.recommended) ?? able.find(knows);
  const active = models?.find((m) => m.active);
  const p = best && progress[best.id];
  const checking = p?.phase === "verifying" || p?.phase === "unpacking";
  const ready = best?.state === "ready";
  const has = models?.some((m) => m.state === "ready" && !canListen(m));
  return (
    <Dialog title={has ? "Meetings need another speech model" : "Meetings need a speech model"} onClose={onClose}>
      {!best ? (
        <p>None of the models that can write down a meeting knows {languageName(language)} yet.</p>
      ) : (
        <div className="told-say">
          <p>
            {active?.state === "ready" && !canListen(active) ? `${active.name} cannot tell when each word was said, and a meeting needs that. ` : "A meeting needs a model that can tell when each word was said. "}
            {ready ? `${best.name} can, and it is here now.` : `${best.name} can.`}
            {active?.state === "ready" && !canListen(active) && ` You can go on dictating with ${active.name}.`}
          </p>
          {best.state === "downloading" && (
            <>
              <Progress label={`${best.name} download`} value={(p?.receivedBytes ?? 0) / (p?.totalBytes || best.downloadBytes)} busy={checking} />
              <p className="mono muted">{downloadText(p, best)}</p>
            </>
          )}
          {best.state !== "downloading" && p?.phase === "failed" && !ready && (
            <p className="wrong" role="alert">
              {p.error || "The download stopped."}
            </p>
          )}
        </div>
      )}
      <div className="dialog-actions">
        <Button onClick={onClose}>{best?.state === "downloading" ? "Close" : "Not now"}</Button>
        {best && best.state !== "downloading" && (
          <Button look="primary" busy={actions.busy === best.id} onClick={() => (ready ? onReady() : void actions.download(best.id))}>
            {ready ? "Go on" : `Download, ${bytes(best.downloadBytes)}`}
          </Button>
        )}
      </div>
    </Dialog>
  );
}
