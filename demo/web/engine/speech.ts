/**
 * The browser's speech recognition, held open for as long as the talk button is.
 *
 * After `stop()` exactly one `final` or `error` arrives, after `cancel()` nothing does. One of the
 * two can also arrive before `stop()`, when listening cannot go on (refused, no microphone, the
 * page hidden); later `stop()` calls then do nothing.
 */
export type Heard =
  | { kind: "partial" | "final"; text: string }
  | { kind: "level"; value: number /* 0..1 */ }
  | { kind: "error"; reason: Reason; message: string };

type Reason = "denied" | "noMic" | "network" | "unsupported" | "nothing";

const MESSAGES: Record<Reason, string> = {
  denied: "The microphone is blocked. Allow it for this page, or type instead.",
  noMic: "No microphone was found. Plug one in, or type instead.",
  network: "The browser's speech service could not be reached. Check your connection, or type instead.",
  unsupported: "This browser cannot turn speech into text. Type instead, or pick an example.",
  nothing: "Nothing was heard. Hold the button while you talk.",
};

interface Result {
  isFinal: boolean;
  0: { transcript: string };
}

interface Recognition {
  continuous: boolean;
  interimResults: boolean;
  lang: string;
  onstart: (() => void) | null;
  onresult: ((e: { results: ArrayLike<Result> }) => void) | null;
  onerror: ((e: { error: string }) => void) | null;
  onend: (() => void) | null;
  start(): void;
  stop(): void;
  abort(): void;
}

function recognition(): (new () => Recognition) | undefined {
  const w = globalThis as unknown as Record<string, (new () => Recognition) | undefined>;
  return w.SpeechRecognition ?? w.webkitSpeechRecognition;
}

export function speechSupported(): boolean {
  return recognition() !== undefined;
}

/** How long to wait for the browser to finish after `stop()` before using what we have. */
const STOP_WAIT_MS = 3000;

const userAgent = () => globalThis.navigator?.userAgent ?? "";

/** On phones a second use of the microphone can starve the recogniser, so there is no meter. */
const canMeter = () =>
  !/Android|iPhone|iPad|iPod|Mobile/.test(userAgent()) &&
  !(/Macintosh/.test(userAgent()) && globalThis.navigator.maxTouchPoints > 1);

const join = (...parts: string[]) => parts.join(" ").replace(/\s+/g, " ").trim();

/** Ends the session before this one: browsers allow only one recognition at a time. */
let finishPrevious: (() => void) | undefined;

export function listen(on: (h: Heard) => void): { stop(): void; cancel(): void } {
  finishPrevious?.();

  let done = false;
  let stopping = false;
  let current: Recognition | undefined;
  let kept = ""; // From recognitions that have ended.
  let heard = ""; // From the running one.
  let quickEnds = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let stopMeter: (() => void) | undefined;
  let metering = false;

  function release() {
    done = true;
    clearTimeout(timer);
    stopMeter?.();
    globalThis.document?.removeEventListener("visibilitychange", hidden);
    globalThis.removeEventListener?.("pagehide", cancel);
    if (finishPrevious === finish) finishPrevious = undefined;
    const r = current;
    current = undefined;
    if (r) {
      r.onstart = r.onresult = r.onerror = r.onend = null;
      try {
        r.abort();
      } catch {
        // Already gone.
      }
    }
  }

  /** Text that was heard is never thrown away: it wins over the error. */
  function finish(reason: Reason = "nothing") {
    if (done) return;
    const text = join(kept, heard);
    release();
    if (text) on({ kind: "final", text });
    else on({ kind: "error", reason, message: MESSAGES[reason] });
  }

  function stop() {
    if (done || stopping) return;
    stopping = true;
    stopMeter?.();
    if (!current) return; // The pending start reports for itself.
    timer = setTimeout(() => finish(), STOP_WAIT_MS);
    try {
      current.stop();
    } catch {
      finish();
    }
  }

  function cancel() {
    if (!done) release();
  }

  function hidden() {
    if (globalThis.document.visibilityState === "hidden") finish();
  }

  function begin(Recognizer: new () => Recognition) {
    const startedAt = Date.now();
    let spoke = false;
    try {
      const r = new Recognizer();
      current = r;
      r.continuous = true;
      r.interimResults = true;
      r.lang = "en-US";
      r.onstart = () => {
        if (!metering && !stopping && canMeter()) {
          metering = true;
          stopMeter = meter((value) => on({ kind: "level", value }));
        }
      };
      r.onresult = (e) => {
        const finals: string[] = [];
        let interim = "";
        for (const result of Array.from(e.results)) {
          const t = result[0].transcript;
          if (!result.isFinal) {
            interim += t;
            continue;
          }
          // Android Chrome repeats everything so far in each new final result.
          const last = finals[finals.length - 1];
          if (last !== undefined && /Android/.test(userAgent()) && t.trim().startsWith(last.trim())) finals.pop();
          finals.push(t);
        }
        heard = join(...finals, interim);
        spoke = true;
        quickEnds = 0;
        const text = join(kept, heard);
        if (text) on({ kind: "partial", text });
      };
      r.onerror = ({ error }) => {
        // Silence and aborts are followed by `onend`, which decides what to do.
        if (error === "no-speech") spoke = true;
        else if (error === "not-allowed" || error === "service-not-allowed") finish("denied");
        else if (error === "audio-capture") finish("noMic");
        else if (error === "network") finish("network");
        else if (error === "language-not-supported") finish("unsupported");
      };
      r.onend = () => {
        kept = join(kept, heard);
        heard = "";
        current = undefined;
        if (stopping) return finish();
        // Browsers end recognition by themselves after a pause. The button is still held: go on,
        // but not for ever if it ends at once every time.
        quickEnds = !spoke && Date.now() - startedAt < 1000 ? quickEnds + 1 : 0;
        if (quickEnds >= 5) return finish();
        begin(Recognizer);
      };
      r.start();
    } catch (e) {
      finish((e as Error)?.name === "NotAllowedError" ? "denied" : "unsupported");
    }
  }

  const Recognizer = recognition();
  finishPrevious = finish;
  if (!Recognizer) {
    // Later, so that the caller has its handle first.
    queueMicrotask(() => finish("unsupported"));
    return { stop: () => {}, cancel };
  }
  globalThis.document?.addEventListener("visibilitychange", hidden);
  globalThis.addEventListener?.("pagehide", cancel);
  begin(Recognizer);
  return { stop, cancel };
}

/** Loudness from the microphone, about twenty times a second. Returns how to let go of it. */
function meter(on: (value: number) => void): () => void {
  let stopped = false;
  let release = () => {};
  const media = globalThis.navigator?.mediaDevices;
  if (media?.getUserMedia && typeof AudioContext !== "undefined") {
    media
      .getUserMedia({ audio: true })
      .then((stream) => {
        const drop = () => stream.getTracks().forEach((t) => t.stop());
        if (stopped) return drop();
        release = drop;
        const context = new AudioContext();
        let every: ReturnType<typeof setInterval> | undefined;
        release = () => {
          clearInterval(every);
          drop();
          void context.close().catch(() => {});
        };
        const analyser = context.createAnalyser();
        analyser.fftSize = 1024;
        context.createMediaStreamSource(stream).connect(analyser);
        void context.resume().catch(() => {});
        const samples = new Float32Array(analyser.fftSize);
        every = setInterval(() => {
          analyser.getFloatTimeDomainData(samples);
          const rms = Math.sqrt(samples.reduce((sum, s) => sum + s * s, 0) / samples.length);
          on(Math.min(1, rms * 5));
        }, 50);
      })
      // The meter is decoration: recognition reports the real problems.
      .catch(() => release());
  }
  return () => {
    stopped = true;
    release();
    release = () => {};
  };
}
