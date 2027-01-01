import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode, type RefObject } from "react";
import { api, errorMessage } from "../lib/api";
import { clockTime, plural } from "../lib/format";
import { toast } from "../lib/toast";
import { deleteWithUndo, useHidden } from "../lib/undo";
import type { Line, Meeting, Side } from "../lib/types";
import { Button, Ghosts, Problem } from "../ui/controls";
import { Confirm } from "../ui/Dialog";
import { DownIcon } from "../ui/Icons";
import type { Lines } from "./data";
import { hiddenText, markText, SIDES } from "./words";

/** Long meetings are drawn in blocks, so the browser can skip the ones that are not on screen. */
const BLOCK = 40;

interface BlockProps {
  lines: readonly Line[];
  /** Who spoke last before this block. */
  before: Side | null;
  /** The line whose tools are open, if it is in this block. */
  open: number | null;
  /** The line the Tab key goes to, if it is in this block. */
  stop: number | null;
  marked: ReadonlySet<number> | null;
  onOpen: (n: number) => void;
  tools: (line: Line) => ReactNode;
}

const Block = memo(
  function Block({ lines, before, open, stop, marked, onOpen, tools }: BlockProps) {
    let last = before;
    return (
      <div className="lines-block" role="presentation">
        {lines.map((l) => {
          if (l.side === "mark") {
            return (
              <div key={l.n} className="word-line word-mark" role="listitem">
                <span className="mono">{clockTime(l.startMs)}</span>
                <p>{markText(l)}</p>
              </div>
            );
          }
          const changed = l.side !== last;
          last = l.side;
          return (
            <div key={l.n} className={`word-line ${marked?.has(l.n) ? "said" : ""}`} role="listitem" data-side={l.side} data-changed={changed || undefined} data-echo={l.echo || undefined}>
              <button type="button" className="word-at mono" data-n={l.n} tabIndex={l.n === stop ? 0 : -1} aria-expanded={l.n === open} aria-label={`${clockTime(l.startMs)}, copy or delete`} onClick={() => onOpen(l.n)}>
                {clockTime(l.startMs)}
              </button>
              <span className="word-who">{changed ? SIDES[l.side] : <span className="sr">{SIDES[l.side]}</span>}</span>
              <p dir="auto">{l.text}</p>
              {l.n === open && tools(l)}
            </div>
          );
        })}
      </div>
    );
  },
  (a, b) =>
    a.before === b.before && a.open === b.open && a.stop === b.stop && a.marked === b.marked && a.onOpen === b.onOpen && a.tools === b.tools && a.lines.length === b.lines.length && a.lines.every((l, i) => l === b.lines[i]),
);

interface TranscriptProps {
  noteId: string;
  meeting: Meeting;
  said: Lines;
  /** Lines to show on gold, and to go to. */
  marked?: ReadonlySet<number> | null;
  /** A model is there, so a summary that is out of date is written again. */
  able?: boolean;
  /** Given while the meeting is recorded: the list scrolls by itself and follows the newest line. */
  live?: { talking: Record<Side, boolean> };
}

export function Transcript({ noteId, meeting, said, marked = null, able = false, live }: TranscriptProps) {
  const isHidden = useHidden(`line ${noteId}`);
  const [echoes, setEchoes] = useState(false);
  const [open, setOpen] = useState<number | null>(null);
  const [asking, setAsking] = useState<Line | null>(null);
  const [busy, setBusy] = useState(false);
  const scroller = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);

  const hidden = useMemo(() => (said.lines ?? []).filter((l) => l.echo).length, [said.lines]);
  const lines = useMemo(() => (said.lines ?? []).filter((l) => (echoes || !l.echo) && !isHidden(String(l.n))), [said.lines, echoes, isHidden]);
  const spoken = useMemo(() => lines.filter((l) => l.side !== "mark"), [lines]);

  const loaded = said.lines !== null;

  const toggle = useCallback((n: number) => setOpen((now) => (now === n ? null : n)), []);
  const tools = useCallback(
    (line: Line) => (
      <div className="word-tools">
        <Button small onClick={() => api.copyText(line.text).then(() => toast({ text: "Line copied." }), (error) => toast({ text: errorMessage(error), tone: "problem" }))}>
          Copy
        </Button>
        <Button
          small
          look="quiet"
          onClick={() => {
            setOpen(null);
            deleteWithUndo(`line ${noteId}`, [String(line.n)], `Line deleted.${!meeting.written ? "" : meeting.edited ? " Your summary may still repeat it." : ` The summary ${able ? "is written again" : "goes too"}.`}`, () => api.deleteMeetingLines(noteId, line.n, line.n));
          }}
        >
          Delete this line
        </Button>
        <Button small look="quiet" onClick={() => setAsking(line)}>
          Delete from here to the end
        </Button>
      </div>
    ),
    [noteId, meeting.written, meeting.edited, able],
  );

  // One stop for the Tab key in the whole list. The arrows go from line to line.
  const stop = open ?? (marked && spoken.find((l) => marked.has(l.n))?.n) ?? (live ? spoken.at(-1) : spoken[0])?.n ?? null;
  const keys = (ev: KeyboardEvent) => {
    const n = Number((ev.target as HTMLElement).dataset.n);
    if (!n) return;
    const at = spoken.findIndex((l) => l.n === n);
    const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: spoken.length - 1 }[ev.key];
    if (ev.key === "Escape" && open !== null) setOpen(null);
    const next = to === undefined ? undefined : spoken[to];
    if (!next) return;
    ev.preventDefault();
    lineButton(list.current, next.n)?.focus();
  };

  // A line of the summary was chosen: go to where it was said.
  useLayoutEffect(() => {
    if (!marked) return;
    const first = lines.find((l) => marked.has(l.n));
    const button = first && lineButton(list.current, first.n);
    if (!button) return;
    const go = () => button.parentElement?.scrollIntoView({ block: "center" });
    go();
    button.focus({ preventScroll: true });
    // Blocks above have their true height only once they were near the screen.
    const frame = requestAnimationFrame(go);
    return () => cancelAnimationFrame(frame);
    // Only when something new is marked, not when a line arrives or goes.
  }, [marked, loaded]);

  const follow = useFollow(Boolean(live) && loaded, scroller, list);

  const deleteRest = async () => {
    setBusy(true);
    try {
      await api.deleteMeetingLines(noteId, asking!.n, null);
      setAsking(null);
      setOpen(null);
    } catch (error) {
      toast({ text: `${errorMessage(error)} Nothing was deleted.`, tone: "problem" });
    } finally {
      setBusy(false);
    }
  };

  if (!said.lines) return said.error ? <Problem title="The transcript did not load" message={said.error} onRetry={said.reload} /> : <Ghosts rows={6} what="the transcript" />;

  const blocks: ReactNode[] = [];
  let before: Side | null = null;
  for (let i = 0; i < lines.length; i += BLOCK) {
    const part = lines.slice(i, i + BLOCK);
    const has = (n: number | null) => (n !== null && part.some((l) => l.n === n) ? n : null);
    blocks.push(<Block key={i} lines={part} before={before} open={has(open)} stop={has(stop)} marked={marked} onOpen={toggle} tools={tools} />);
    for (const l of part) if (l.side !== "mark") before = l.side;
  }
  const rest = asking ? lines.filter((l) => l.startMs >= asking.startMs && l.side !== "mark").length : 0;
  const body = (
    <>
      {hidden > 0 && (
        <p className="hint echo-note">
          {hiddenText(hidden)}{" "}
          <button type="button" className="word-link" aria-pressed={echoes} onClick={() => setEchoes(!echoes)}>
            {echoes ? "Hide them" : "Show them"}
          </button>
        </p>
      )}
      <div className="word-list" role="list" aria-label="Transcript" ref={list} onKeyDown={keys}>
        {blocks}
      </div>
      {live && !lines.length && <p className="hint words-none">The words appear here a few seconds after they are said.</p>}
      {asking && (
        <Confirm
          title={`Delete everything from ${clockTime(asking.startMs)}?`}
          text={
            <>
              {plural(rest, "line")} {rest === 1 ? "goes" : "go"}
              {(live || meeting.hasAudio) && ", with the sound"}. What was said before that stays{live && ", and the recording goes on"}.
              {meeting.written && ` The summary ${able ? "is written again" : "goes too"}${meeting.edited ? ", and your changes to it are lost" : ""}.`} This cannot be undone.
            </>
          }
          confirm="Delete"
          busy={busy}
          onConfirm={() => void deleteRest()}
          onClose={() => setAsking(null)}
        />
      )}
    </>
  );
  if (!live) return body;
  return (
    <div className="words-live">
      <div className="words-scroll" ref={scroller} tabIndex={-1}>
        {body}
        <div className="talking" aria-hidden="true">
          {(["them", "you"] as const).map((side) => (
            <span key={side} data-on={live.talking[side] || undefined}>
              {SIDES[side]}
              <i />
              <i />
              <i />
            </span>
          ))}
        </div>
      </div>
      <div className="words-down" data-on={!follow.on || undefined} inert={follow.on}>
        <Button small look="primary" onClick={follow.again}>
          <DownIcon /> Newest words
        </Button>
      </div>
    </div>
  );
}

const lineButton = (list: HTMLElement | null, n: number) => list?.querySelector<HTMLElement>(`[data-n="${n}"]`);

/** Keeps the end of a growing list in view, until the person scrolls up to read. */
function useFollow(live: boolean, scroller: RefObject<HTMLDivElement | null>, list: RefObject<HTMLDivElement | null>) {
  const [on, setOn] = useState(true);
  const following = useRef(true);
  const set = (next: boolean) => {
    following.current = next;
    setOn(next);
  };
  useEffect(() => {
    const el = scroller.current;
    const inner = list.current;
    if (!live || !el || !inner) return;
    let last = el.scrollTop;
    const toEnd = () => {
      const far = el.scrollHeight - el.clientHeight - el.scrollTop;
      const calm = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
      if (far > 1) el.scrollTo({ top: el.scrollHeight, behavior: calm || far > 400 ? "instant" : "smooth" });
    };
    const scrolled = () => {
      const far = el.scrollHeight - el.clientHeight - el.scrollTop;
      if (far < 32) {
        if (!following.current) set(true);
      } else if (el.scrollTop < last - 3 && following.current) set(false);
      last = el.scrollTop;
    };
    el.scrollTo({ top: el.scrollHeight, behavior: "instant" });
    el.addEventListener("scroll", scrolled, { passive: true });
    const grew = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(() => following.current && toEnd());
    grew?.observe(inner);
    grew?.observe(el);
    return () => {
      el.removeEventListener("scroll", scrolled);
      grew?.disconnect();
    };
  }, [live, scroller, list]);
  const again = () => {
    set(true);
    scroller.current?.scrollTo({ top: scroller.current.scrollHeight, behavior: "instant" });
    scroller.current?.focus({ preventScroll: true });
  };
  return { on, again };
}
