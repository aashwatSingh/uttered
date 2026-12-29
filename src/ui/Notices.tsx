import type { ReactNode } from "react";
import { api, errorMessage } from "../lib/api";
import { useApp } from "../lib/store";
import { bytes, languageName } from "../lib/format";
import { mismatch } from "../lib/language";
import { go } from "../lib/route";
import { toast } from "../lib/toast";
import { Button, Progress } from "./controls";
import { CloseIcon } from "./Icons";

/** Anything that stops dictation from working, most important first, then quiet news. */
export function Notices() {
  const { permissions, settings, models, progress, update, dismissUpdate } = useApp();
  const items: ReactNode[] = [];

  if (permissions.microphone === "denied") {
    items.push(
      <Notice key="mic" action={<Button small onClick={() => go("settings/microphone")}>Show me how</Button>}>
        <b>The microphone is switched off for Uttered.</b> Nothing can be heard until your system allows it.
      </Notice>,
    );
  }
  if (permissions.accessibility === "denied") {
    items.push(
      <Notice key="access" action={<Button small onClick={() => go("settings/microphone")}>Show me how</Button>}>
        <b>Uttered may not type for you yet.</b> Your words will be copied instead until you allow it.
      </Notice>,
    );
  }

  const active = models?.find((m) => m.active) ?? null;
  const coming = models?.find((m) => m.state === "downloading") ?? null;
  const usable = active?.state === "ready";
  if (models && !usable) {
    const p = coming ? progress[coming.id] : undefined;
    if (coming) {
      const received = p?.receivedBytes ?? 0;
      const total = p?.totalBytes || coming.downloadBytes;
      const unpacking = p?.phase === "verifying" || p?.phase === "unpacking";
      items.push(
        <Notice key="model">
          <b>{unpacking ? "Almost ready." : "Getting the speech model."}</b>{" "}
          {unpacking ? "Checking and unpacking it now." : `${bytes(received)} of ${bytes(total)}. You can dictate as soon as it is here.`}
          <Progress label="Speech model download" value={received / total} busy={unpacking} />
        </Notice>,
      );
    } else {
      items.push(
        <Notice key="model" action={<Button small look="primary" onClick={() => go("settings/models")}>Choose a model</Button>}>
          <b>{active?.state === "broken" ? "The speech model is damaged." : "Uttered needs a speech model."}</b>{" "}
          {active?.state === "broken" ? "Download it again to carry on dictating." : "It is downloaded once and then works without the internet."}
        </Notice>,
      );
    }
  }

  const wrong = mismatch(models, settings.language);
  if (wrong) {
    items.push(
      <Notice key="language" action={<Button small onClick={() => go("settings/models")}>Fix it</Button>}>
        <b>
          {wrong.active.name} does not know {languageName(settings.language)}.
        </b>{" "}
        {wrong.better ? `${wrong.better.name} does.` : "Pick another language or model."}
      </Notice>,
    );
  }

  if (update?.newer) {
    items.push(
      <Notice
        key="update"
        action={
          <>
            <Button small onClick={() => api.openExternal(update.url).catch((error) => toast({ text: errorMessage(error), tone: "problem" }))}>
              See what is new
            </Button>
            <button type="button" className="icon-btn" aria-label="Dismiss" onClick={dismissUpdate}>
              <CloseIcon />
            </button>
          </>
        }
      >
        Version {update.latest} is out. You have {update.current}.
      </Notice>,
    );
  }

  if (!items.length) return null;
  return <div className="notices">{items}</div>;
}

export function Notice({ children, action }: { children: ReactNode; action?: ReactNode }) {
  return (
    <div className="notice" role="status">
      <div className="notice-say">{children}</div>
      {action && <div className="notice-act">{action}</div>}
    </div>
  );
}
