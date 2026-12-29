import { useCallback, useEffect, useRef, useState } from "react";
import { api, errorMessage } from "../lib/api";
import { useApp, useEvent } from "../lib/store";
import { spokenShortcut } from "../lib/keys";
import type { ShortcutSlot } from "../lib/types";
import { Button, Keys } from "./controls";

interface Props {
  slot: ShortcutSlot;
  label: string;
  /** Leave the current keys out, where they are already shown next to it. */
  hideKeys?: boolean;
}

/** Shows a shortcut and lets the person press a new one. */
export function ShortcutField({ slot, label, hideKeys }: Props) {
  const { settings, permissions, change } = useApp();
  const [recording, setRecording] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [tried, setTried] = useState<string | null>(null);
  const [said, setSaid] = useState("");
  const live = useRef(false);
  live.current = recording;
  const current = settings.shortcuts[slot];
  const { platform } = permissions;

  const stop = useCallback(() => {
    setRecording(false);
    void api.stopShortcutCapture().catch(() => undefined);
  }, []);

  const start = async () => {
    setProblem(null);
    setTried(null);
    setSaid("");
    try {
      await api.startShortcutCapture();
      setRecording(true);
    } catch (error) {
      setProblem(errorMessage(error));
    }
  };

  useEffect(() => {
    if (!recording) return;
    const key = (ev: KeyboardEvent) => {
      // The keys belong to the shortcut now, not to the page.
      ev.preventDefault();
      ev.stopPropagation();
      if (ev.key === "Escape" && slot !== "cancel") stop();
    };
    const away = () => stop();
    window.addEventListener("keydown", key, true);
    window.addEventListener("keyup", key, true);
    window.addEventListener("blur", away);
    window.addEventListener("pointerdown", away);
    const timer = setTimeout(stop, 15_000);
    return () => {
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("keyup", key, true);
      window.removeEventListener("blur", away);
      window.removeEventListener("pointerdown", away);
      clearTimeout(timer);
    };
  }, [recording, slot, stop]);
  useEffect(
    () => () => {
      if (live.current) void api.stopShortcutCapture().catch(() => undefined);
    },
    [],
  );

  useEvent("shortcutCaptured", ({ shortcut }) => {
    if (!live.current) return;
    if (shortcut === "Escape" && slot !== "cancel") return stop();
    stop();
    setTried(shortcut);
    void (async () => {
      try {
        const verdict = await api.validateShortcut(shortcut, slot);
        if (!verdict.ok) return setProblem(verdict.message ?? "That one cannot be used. Try another.");
        if (await change({ shortcuts: { [slot]: shortcut } })) setSaid(`${label} is now ${spokenShortcut(shortcut, platform)}`);
        setTried(null);
      } catch (error) {
        setProblem(errorMessage(error));
      }
    })();
  });

  return (
    <div className="capture">
      <div className="capture-now" data-recording={recording || undefined}>
        {recording ? <span className="capture-ask">Press the keys</span> : hideKeys && !problem ? null : <Keys shortcut={problem && tried ? tried : current} platform={platform} />}
        <Button
          small
          look="quiet"
          aria-label={`${recording ? "Cancel changing" : hideKeys ? "Choose" : "Change"} ${label}`}
          onPointerDown={(ev) => ev.stopPropagation()}
          onClick={() => (recording ? stop() : void start())}
        >
          {recording ? "Cancel" : hideKeys ? "Choose" : "Change"}
        </Button>
      </div>
      {problem && (
        <p className="wrong" role="alert">
          {problem} {tried && <>Still using {spokenShortcut(current, platform)}.</>}
        </p>
      )}
      <span className="sr" role="status">
        {recording ? "Press the keys you want" : said}
      </span>
    </div>
  );
}
