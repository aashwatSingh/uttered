import { useState } from "react";
import { api, errorMessage } from "../lib/api";
import { useApp, usePermissionWatch } from "../lib/store";
import { Button } from "./controls";

const MIC_STEPS = {
  windows: ["Open Windows Settings, then Privacy & security, then Microphone.", "Turn on “Microphone access”.", "Turn on “Let desktop apps access your microphone”. Uttered will be in the list below it."],
  macos: ["Open System Settings, then Privacy & Security, then Microphone.", "Turn on Uttered in the list."],
  linux: ["Open your sound settings and check that an input device is chosen and not muted.", "In a sandboxed package, allow access to audio."],
} as const;

/** What to do when the system will not let Uttered hear or type. It goes away by itself once fixed. */
export function MicHelp() {
  const { permissions } = useApp();
  usePermissionWatch();
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const ask = async (which: "microphone" | "accessibility") => {
    setBusy(true);
    setError(null);
    try {
      await api.requestPermission(which);
    } catch (reason) {
      setError(errorMessage(reason));
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      {permissions.microphone === "denied" && (
        <div className="help panel" role="status">
          <h3>The microphone is switched off for Uttered</h3>
          <ol>
            {MIC_STEPS[permissions.platform].map((s) => (
              <li key={s}>{s}</li>
            ))}
          </ol>
          <p className="hint">This message goes away by itself once it works.</p>
          <Button small look="primary" busy={busy} onClick={() => void ask("microphone")}>
            Open the settings page
          </Button>
        </div>
      )}
      {permissions.accessibility === "denied" && (
        <div className="help panel" role="status">
          <h3>Uttered may not type for you yet</h3>
          <ol>
            <li>Open System Settings, then Privacy & Security, then Accessibility.</li>
            <li>Turn on Uttered. If it is already on, remove it from the list and add it again.</li>
          </ol>
          <Button small look="primary" busy={busy} onClick={() => void ask("accessibility")}>
            Open the settings page
          </Button>
        </div>
      )}
      {error && (
        <p className="wrong" role="alert">
          {error}
        </p>
      )}
    </>
  );
}
