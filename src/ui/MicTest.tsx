import { useCallback, useEffect, useRef, useState } from "react";
import { api, errorMessage } from "../lib/api";
import { useEvent } from "../lib/store";
import { Button } from "./controls";
import { VoiceMeter } from "./VoiceMeter";

const LOUD = 0.12;
const PATIENCE = 4000;
const LONGEST = 60_000;

export type Heard = "waiting" | "heard" | "quiet";

/** Opens the microphone and shows what it hears. `micId` restarts the test when the choice changes. */
export function MicTest({ micId, auto, onHeard }: { micId: string | null; auto?: boolean; onHeard?: () => void }) {
  const [on, setOn] = useState(false);
  const [heard, setHeard] = useState<Heard>("waiting");
  const [error, setError] = useState<string | null>(null);
  const loud = useRef(0);
  const running = useRef(false);

  const stop = useCallback(() => {
    if (!running.current) return;
    running.current = false;
    setOn(false);
    void api.stopMicTest().catch(() => undefined);
  }, []);
  const start = useCallback(async () => {
    setError(null);
    setHeard("waiting");
    loud.current = 0;
    try {
      await api.startMicTest();
      running.current = true;
      setOn(true);
    } catch (reason) {
      setError(errorMessage(reason));
    }
  }, []);

  useEffect(() => {
    if (auto) void start();
    return stop;
  }, [auto, start, stop]);

  const first = useRef(true);
  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    if (running.current || auto) {
      stop();
      void start();
    }
  }, [micId, auto, start, stop]);

  useEffect(() => {
    if (!on) return;
    const quiet = setTimeout(() => setHeard((h) => (h === "waiting" ? "quiet" : h)), PATIENCE);
    // An open microphone nobody is watching is not a nice thing to leave behind.
    const enough = setTimeout(stop, LONGEST);
    const hide = () => document.hidden && stop();
    document.addEventListener("visibilitychange", hide);
    return () => {
      clearTimeout(quiet);
      clearTimeout(enough);
      document.removeEventListener("visibilitychange", hide);
    };
  }, [on, stop]);

  useEvent("level", (level) => {
    if (!running.current || level.rms < LOUD) return;
    // A few loud moments, so a single click or knock is not taken for a voice.
    if (++loud.current === 5) {
      setHeard("heard");
      onHeard?.();
    }
  });

  return (
    <div className="mic-test">
      <div className="mic-line" data-on={on || undefined}>
        <VoiceMeter mode={on ? "voice" : "rest"} width={300} height={44} />
      </div>
      <p className={error ? "wrong" : "hint"} role={error ? "alert" : "status"}>
        {error ??
          (!on
            ? heard === "heard"
              ? "That worked."
              : "Say something and watch the line move."
            : heard === "heard"
              ? auto
                ? ""
                : "It hears you."
              : heard === "quiet"
                ? "Nothing so far. Check that it is not muted, or pick another one."
                : "Say something.")}
      </p>
      {!(auto && on) && (
        <Button small onClick={() => (on ? stop() : void start())}>
          {on ? "Stop" : error ? "Try again" : "Test it"}
        </Button>
      )}
    </div>
  );
}
