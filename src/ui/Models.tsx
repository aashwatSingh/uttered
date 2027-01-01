import { useState } from "react";
import { api, errorMessage } from "../lib/api";
import { useApp, type DownloadProgress } from "../lib/store";
import { bytes, languageName } from "../lib/format";
import { mismatch } from "../lib/language";
import { toast } from "../lib/toast";
import type { ModelInfo } from "../lib/types";
import { Button, Ghosts, Problem, Progress } from "./controls";
import { Confirm } from "./Dialog";

const PIPS = [1, 2, 3, 4, 5];
const Score = ({ name, value }: { name: string; value: number }) => (
  <span className="score">
    <span>{name}</span>
    <span className="sr">{value} of 5</span>
    <span className="pips" aria-hidden="true">
      {PIPS.map((p) => (
        <i key={p} data-on={p <= value || undefined} />
      ))}
    </span>
  </span>
);

export function timeLeft(p: Pick<DownloadProgress, "receivedBytes" | "totalBytes" | "speed">): string | null {
  if (!p.speed || p.speed < 1000) return null;
  const seconds = (p.totalBytes - p.receivedBytes) / p.speed;
  if (seconds < 10) return "a few seconds left";
  if (seconds < 90) return `about ${Math.ceil(seconds / 10) * 10} seconds left`;
  if (seconds < 5400) return `about ${Math.round(seconds / 60)} minutes left`;
  return "over an hour left";
}

export function downloadText(p: DownloadProgress | undefined, model: Pick<ModelInfo, "downloadBytes">): string {
  if (p?.phase === "verifying") return "Checking that it arrived in one piece";
  if (p?.phase === "unpacking") return "Unpacking";
  const received = p?.receivedBytes ?? 0;
  const total = p?.totalBytes || model.downloadBytes;
  const bits = [`${bytes(received)} of ${bytes(total)}`];
  if (p?.speed) bits.push(`${bytes(p.speed)} a second`);
  const left = p && timeLeft(p);
  if (left) bits.push(left);
  return bits.join(", ");
}

export function useModelActions() {
  const { setModels, reloadModels } = useApp();
  const [busy, setBusy] = useState<string | null>(null);
  const run = async (id: string, action: () => Promise<ModelInfo[]>) => {
    setBusy(id);
    try {
      setModels(await action());
      return true;
    } catch (error) {
      toast({ text: errorMessage(error), tone: "problem" });
      reloadModels();
      return false;
    } finally {
      setBusy(null);
    }
  };
  return {
    busy,
    download: (id: string) => run(id, () => api.downloadModel(id)),
    cancel: (id: string) => run(id, () => api.cancelDownload(id)),
    remove: (id: string) => run(id, () => api.deleteModel(id)),
    activate: (id: string) => run(id, () => api.activateModel(id)),
  };
}

export function Models() {
  const { models, modelsError, progress, reloadModels } = useApp();
  const actions = useModelActions();
  const [deleting, setDeleting] = useState<ModelInfo | null>(null);

  if (!models) return modelsError ? <Problem title="The list of models did not load" message={modelsError} onRetry={reloadModels} /> : <Ghosts rows={3} what="the speech models" />;
  return (
    <ul className="models">
      {models.map((m) => {
        const p = progress[m.id];
        const downloading = m.state === "downloading";
        const checking = p?.phase === "verifying" || p?.phase === "unpacking";
        const partial = m.state === "absent" && p && (p.phase === "cancelled" || p.phase === "failed") && p.receivedBytes > 0;
        const busy = actions.busy === m.id;
        return (
          <li key={m.id} className="model" data-active={m.active || undefined}>
            <div className="model-say">
              <h3>
                {m.name}
                {m.active && m.state === "ready" && <span className="chip chip-strong">In use</span>}
                {!m.active && m.recommended && <span className="chip chip-faint">Suggested</span>}
                {m.state === "broken" && <span className="chip chip-out">Damaged</span>}
              </h3>
              <p className="hint">{m.description}</p>
              <p className="model-facts">
                <Score name="Speed" value={m.speed} />
                <Score name="Accuracy" value={m.accuracy} />
                <span className="mono muted">{m.languages.length > 1 && `${m.languages.length} languages, `}
                  {m.state === "ready" ? `${bytes(m.diskBytes)} on disk` : `${bytes(m.downloadBytes)} to download`}</span>
              </p>
              {downloading && (
                <div className="model-progress">
                  <Progress label={`${m.name} download`} value={(p?.receivedBytes ?? 0) / (p?.totalBytes || m.downloadBytes)} busy={checking} />
                  <span className="mono muted">{downloadText(p, m)}</span>
                </div>
              )}
              {!downloading && p?.phase === "failed" && m.state !== "ready" && (
                <p className="wrong" role="alert">
                  {p.error || "The download stopped."}
                </p>
              )}
              {partial && p.phase === "cancelled" && <p className="mono muted">{bytes(p.receivedBytes)} is already here.</p>}
              {m.state === "broken" && <p className="wrong">Some of its files are missing or changed. Download it again.</p>}
            </div>
            <div className="model-do">
              {downloading ? (
                !checking && (
                  <Button small onClick={() => void actions.cancel(m.id)} aria-label={`Stop downloading ${m.name}`}>
                    Stop
                  </Button>
                )
              ) : m.state === "ready" ? (
                <>
                  {!m.active && (
                    <Button small look="primary" busy={busy} aria-label={`Use this: ${m.name}`} onClick={() => void actions.activate(m.id)}>
                      Use this
                    </Button>
                  )}
                  <Button small look="quiet" aria-label={`Delete ${m.name}`} onClick={() => setDeleting(m)}>
                    Delete
                  </Button>
                </>
              ) : (
                <Button small look={m.recommended ? "primary" : "plain"} busy={busy} aria-label={`${partial ? "Carry on downloading" : m.state === "broken" ? "Download again:" : "Download"} ${m.name}`} onClick={() => void actions.download(m.id)}>
                  {partial ? "Carry on" : m.state === "broken" ? "Download again" : "Download"}
                </Button>
              )}
            </div>
          </li>
        );
      })}
      {deleting && (
        <Confirm
          title={`Delete ${deleting.name}?`}
          text={
            deleting.active
              ? `It is the model in use. Dictation will stop working until you pick another one. This frees ${bytes(deleting.diskBytes)}.`
              : `This frees ${bytes(deleting.diskBytes)}. You can download it again at any time.`
          }
          confirm="Delete"
          onClose={() => setDeleting(null)}
          onConfirm={() => {
            void actions.remove(deleting.id);
            setDeleting(null);
          }}
        />
      )}
    </ul>
  );
}

/** The chosen language and the model in use do not go together: say so and offer the one that does. */
export function WrongLanguage() {
  const { models, settings, progress } = useApp();
  const actions = useModelActions();
  const wrong = mismatch(models, settings.language);
  if (!wrong) return null;
  const { active, better } = wrong;
  const language = languageName(settings.language);
  const p = better && progress[better.id];
  return (
    <div className="setting wrong-language" role="status">
      <div className="setting-say">
        <h3>
          {active.name} does not know {language}
        </h3>
        <p className="hint">
          {!better
            ? "None of the models does yet."
            : better.state === "ready"
              ? `${better.name} does, and it is on this computer already.`
              : better.state === "downloading"
                ? `${better.name} is on its way. ${downloadText(p ?? undefined, better)}`
                : `${better.name} does. It is a ${bytes(better.downloadBytes)} download.`}
        </p>
      </div>
      {better && better.state !== "downloading" && (
        <div className="setting-do">
          <Button small look="primary" busy={actions.busy === better.id} onClick={() => void (better.state === "ready" ? actions.activate(better.id) : actions.download(better.id))}>
            {better.state === "ready" ? `Use ${better.name}` : `Download ${better.name}`}
          </Button>
        </div>
      )}
    </div>
  );
}
