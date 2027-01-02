import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, errorMessage } from "../lib/api";
import { useApp, useDelayed, useEvent, useResource } from "../lib/store";
import { clock, count, dayHeading, fromDayKey, greeting, plural, spokenDuration } from "../lib/format";
import { appendPage, groupByDay, mergeHead, oneLine } from "../lib/history";
import { deleteWithUndo, useHidden } from "../lib/undo";
import { toast } from "../lib/toast";
import { hrefFor } from "../lib/route";
import type { HistoryEntry, ModelInfo, Platform } from "../lib/types";
import { Button, Fold, Ghosts, Keys, Problem } from "../ui/controls";
import { SearchIcon } from "../ui/Icons";
import { Edits, Pair } from "../ui/Said";
import { Notices } from "../ui/Notices";

const PAGE_SIZE = 50;

export function Home() {
  const { settings, permissions } = useApp();
  const stats = useResource("stats", api.getStats, "historyChanged");
  const hello = greeting();
  const today = stats.data?.wordsToday ?? 0;
  const streak = stats.data?.dayStreak ?? 0;
  return (
    <>
      <div className="hero">
        <h1>{hello}</h1>
        <p className="lede">
          Hold <Keys shortcut={settings.shortcuts.hold} platform={permissions.platform} /> in any app and talk. Let go, and your words appear at the cursor.
        </p>
        <p className="tally" data-shown={stats.data ? true : undefined}>
          {today > 0 ? (
            <>
              <a href={hrefFor("insights")}>{plural(today, "word")} today</a>
              {streak > 1 && <>, {streak} days in a row</>}.
            </>
          ) : (
            <>
              Hands busy? Press <Keys shortcut={settings.shortcuts.handsFree} platform={permissions.platform} /> once to start and again to finish.
            </>
          )}
        </p>
      </div>
      <Notices />
      <History platform={permissions.platform} hold={settings.shortcuts.hold} keep={settings.history.keep} />
    </>
  );
}

function useHistory(query: string) {
  const [entries, setEntries] = useState<HistoryEntry[] | null>(null);
  // The search that the rows on screen answer. It lags behind the one that was typed.
  const [answered, setAnswered] = useState("");
  const [more, setMore] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [paging, setPaging] = useState(false);
  const [pageError, setPageError] = useState<string | null>(null);
  const turn = useRef(0);
  const list = useRef<HistoryEntry[]>([]);
  list.current = entries ?? [];

  const refresh = useCallback(
    (fresh: boolean) => {
      const mine = ++turn.current;
      setLoading(true);
      setPaging(false);
      api.listHistory(query, null, PAGE_SIZE).then(
        (head) => {
          if (mine !== turn.current) return;
          const next = fresh ? { entries: head.entries, more: head.more } : mergeHead(list.current, head);
          setEntries(next.entries);
          setAnswered(query);
          if (next.more !== null) setMore(next.more);
          setError(null);
          setPageError(null);
          setLoading(false);
        },
        (reason) => {
          if (mine !== turn.current) return;
          setError(errorMessage(reason));
          setLoading(false);
        },
      );
    },
    [query],
  );

  useEffect(() => {
    // Wait for a pause in typing, not for each letter.
    const timer = setTimeout(() => refresh(true), query ? 140 : 0);
    return () => {
      clearTimeout(timer);
      turn.current++;
    };
  }, [refresh, query]);
  useEvent("historyChanged", () => refresh(false));

  const loadMore = useCallback(() => {
    const last = list.current[list.current.length - 1];
    if (!last) return;
    const mine = turn.current;
    setPaging(true);
    setPageError(null);
    api.listHistory(query, last.createdAt, PAGE_SIZE).then(
      (page) => {
        if (mine !== turn.current) return;
        setEntries(appendPage(list.current, page));
        setMore(page.more);
        setPaging(false);
      },
      (reason) => {
        if (mine !== turn.current) return;
        setPageError(errorMessage(reason));
        setPaging(false);
      },
    );
  }, [query]);

  return { entries, answered, more, error, loading, paging, pageError, loadMore, reload: () => refresh(true) };
}

function History({ platform, hold, keep }: { platform: Platform; hold: string; keep: string }) {
  const [query, setQuery] = useState("");
  const history = useHistory(query.trim());
  const isHidden = useHidden("history");
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const [picking, setPicking] = useState(false);
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set());
  const { models } = useApp();
  const sentinel = useRef<HTMLDivElement>(null);
  const known = useRef<Set<string> | null>(null);

  const visible = useMemo(() => (history.entries ?? []).filter((e) => !isHidden(e.id)), [history.entries, isHidden]);
  const days = useMemo(() => groupByDay(visible), [visible]);

  // Only what arrives while you watch gets the entrance.
  const arrived = useMemo(() => {
    if (!history.entries) return new Set<string>();
    const before = known.current;
    const ids = new Set(history.entries.map((e) => e.id));
    const fresh = new Set<string>();
    if (before) for (const e of history.entries.slice(0, 5)) if (!before.has(e.id) && Date.now() - e.createdAt < 20_000) fresh.add(e.id);
    known.current = ids;
    return fresh;
  }, [history.entries]);

  const { loadMore, more, paging, pageError } = history;
  // This search was not answered, so whatever is there belongs to another one.
  const failed = history.error !== null && (!history.entries || history.answered !== query.trim());
  useEffect(() => {
    const el = sentinel.current;
    if (!el || !more || paging || pageError) return;
    const near = new IntersectionObserver((seen) => seen.some((s) => s.isIntersecting) && loadMore(), { rootMargin: "600px" });
    near.observe(el);
    return () => near.disconnect();
  }, [more, paging, pageError, loadMore, visible.length, failed]);

  const toggle = useCallback((id: string) => {
    setOpen((set) => {
      const next = new Set(set);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  }, []);
  const pick = useCallback((id: string) => {
    setPicked((set) => {
      const next = new Set(set);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  }, []);
  const remove = useCallback((ids: string[]) => {
    // Move focus on before the row goes, so a keyboard user is not sent back to the top.
    const row = document.getElementById(`entry-${ids[0]}`);
    const next = row?.nextElementSibling ?? row?.previousElementSibling;
    next?.querySelector<HTMLElement>(".row-head, input")?.focus({ preventScroll: true });
    deleteWithUndo("history", ids, ids.length === 1 ? "Deleted, with its recording." : `${count(ids.length)} entries deleted, with their recordings.`, () => api.deleteHistory(ids));
  }, []);
  const stopPicking = () => {
    setPicking(false);
    setPicked(new Set());
  };
  const chosen = visible.filter((e) => picked.has(e.id)).map((e) => e.id);

  const nothing = history.entries !== null && visible.length === 0 && !history.more;
  // Nothing was ever dictated: no search is typed, and none is left on the screen either.
  const untouched = nothing && !query.trim() && !history.answered;

  return (
    <section className="panel history" aria-label="History" onKeyDown={(ev) => moveBetweenRows(ev)}>
      <div className="panel-head">
        <h2>{picking ? (chosen.length ? `${count(chosen.length)} chosen` : "Choose entries") : "History"}</h2>
        {picking ? (
          <div className="head-tools">
            <Button
              small
              look="primary"
              disabled={!chosen.length}
              onClick={() => {
                remove(chosen);
                stopPicking();
              }}
            >
              Delete
            </Button>
            <Button small look="quiet" onClick={stopPicking}>
              Done
            </Button>
          </div>
        ) : (
          !untouched && (
            <div className="head-tools">
              <div className="search">
                <SearchIcon />
                <input
                  data-search
                  type="search"
                  className="input"
                  placeholder="Search"
                  aria-label="Search history"
                  value={query}
                  spellCheck={false}
                  onChange={(ev) => setQuery(ev.target.value)}
                  onKeyDown={(ev) => {
                    if (ev.key === "Escape" && query) {
                      ev.preventDefault();
                      setQuery("");
                    }
                  }}
                />
              </div>
              <Button small look="quiet" disabled={!visible.length || failed} onClick={() => setPicking(true)}>
                Select
              </Button>
            </div>
          )
        )}
      </div>
      <p className="sr" role="status">
        {query.trim() && !history.loading && !failed && history.entries ? (visible.length ? `${count(visible.length)}${history.more ? " or more" : ""} found` : "Nothing found") : ""}
      </p>

      {failed ? (
        <Problem title="Your history did not load" message={history.error!} onRetry={history.reload} />
      ) : !history.entries ? (
        <Ghosts rows={6} what="your history" />
      ) : untouched ? (
        <FirstTry platform={platform} hold={hold} keep={keep} />
      ) : nothing ? (
        <p className="none">
          Nothing matches “{query.trim() || history.answered}”. Search looks at what you said, what was written and the app.
        </p>
      ) : (
        <div data-stale={(history.loading && query) || undefined} className="days">
          {days.map((day) => (
            <section key={day.key} className="day" aria-label={dayHeading(fromDayKey(day.key).getTime())}>
              <h3>{dayHeading(fromDayKey(day.key).getTime())}</h3>
              <ul>
                {day.entries.map((e) => (
                  <Entry
                    key={e.id}
                    entry={e}
                    open={open.has(e.id) && !picking}
                    fresh={arrived.has(e.id)}
                    picking={picking}
                    picked={picked.has(e.id)}
                    models={models}
                    onToggle={toggle}
                    onPick={pick}
                    onDelete={remove}
                  />
                ))}
              </ul>
            </section>
          ))}
          {history.more && (
            <div className="more" ref={sentinel}>
              {pageError ? (
                <p role="alert">
                  {pageError}{" "}
                  <Button small onClick={loadMore}>
                    Try again
                  </Button>
                </p>
              ) : (
                <Button small look="quiet" busy={paging} onClick={loadMore}>
                  Show older
                </Button>
              )}
            </div>
          )}
        </div>
      )}
    </section>
  );
}

function moveBetweenRows(ev: React.KeyboardEvent) {
  if (ev.key !== "ArrowDown" && ev.key !== "ArrowUp") return;
  const rows = [...ev.currentTarget.querySelectorAll<HTMLElement>(".row-head")];
  const at = rows.indexOf(document.activeElement as HTMLElement);
  if (at < 0) return;
  const next = rows[at + (ev.key === "ArrowDown" ? 1 : -1)];
  if (!next) return;
  ev.preventDefault();
  next.focus();
}

function FirstTry({ platform, hold, keep }: { platform: Platform; hold: string; keep: string }) {
  const [text, setText] = useState("");
  return (
    <div className="first">
      <p className="first-say">
        {keep === "never" ? "History is off, so nothing is kept here. " : "What you say will be listed here, next to what was written. "}
        Try it now: click in the box, hold <Keys shortcut={hold} platform={platform} /> and say a sentence.
      </p>
      <textarea className="input" rows={3} aria-label="Try dictating here" placeholder="Your words land here" value={text} onChange={(ev) => setText(ev.target.value)} />
    </div>
  );
}

const STATUS = { failed: "Failed", cancelled: "Cancelled" } as const;

interface EntryProps {
  entry: HistoryEntry;
  open: boolean;
  fresh: boolean;
  picking: boolean;
  picked: boolean;
  models: ModelInfo[] | null;
  onToggle: (id: string) => void;
  onPick: (id: string) => void;
  onDelete: (ids: string[]) => void;
}

const Entry = memo(function Entry({ entry: e, open, fresh, picking, picked, models, onToggle, onPick, onDelete }: EntryProps) {
  const line = oneLine(e.text) || oneLine(e.raw);
  const quiet = e.status === "failed" ? e.error || "This one did not finish." : e.hasAudio ? "The recording is kept, so you can still have the words." : "Nothing was kept.";
  const cells = (
    <>
      <time className="row-time" dateTime={new Date(e.createdAt).toISOString()}>
        {clock(e.createdAt)}
      </time>
      <span className="row-text" dir="auto">
        {e.status !== "ok" && <span className={`chip ${e.status === "failed" ? "chip-out" : "chip-faint"}`}>{STATUS[e.status]}</span>}
        {line ? <span className="row-line">{line}</span> : <span className="row-line muted">{quiet}</span>}
      </span>
      <span className="row-app">{e.app ?? ""}</span>
    </>
  );
  return (
    <li id={`entry-${e.id}`} className="row" data-fresh={fresh || undefined}>
      {picking ? (
        <label className="row-head">
          <input type="checkbox" className="tick" checked={picked} onChange={() => onPick(e.id)} />
          {cells}
        </label>
      ) : (
        <Fold id={`entry-${e.id}`} open={open} onToggle={() => onToggle(e.id)} summary={cells}>
          {() => <EntryBody entry={e} models={models} onDelete={onDelete} quiet={quiet} />}
        </Fold>
      )}
    </li>
  );
});

function EntryBody({ entry: e, models, onDelete, quiet }: { entry: HistoryEntry; models: ModelInfo[] | null; onDelete: (ids: string[]) => void; quiet: string }) {
  const [busy, setBusy] = useState(false);
  const [copied, setCopied] = useState(false);
  const slow = useDelayed(busy);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);

  const copy = async (text: string, what: "text" | "raw") => {
    try {
      await api.copyText(text);
      if (what === "raw") return void toast({ text: "Copied what you said." });
      setCopied(true);
      clearTimeout(timer.current);
      timer.current = setTimeout(() => setCopied(false), 1600);
    } catch (error) {
      toast({ text: errorMessage(error), tone: "problem" });
    }
  };
  const retry = async () => {
    setBusy(true);
    try {
      const again = await api.retryHistory(e.id);
      toast(again.status === "ok" ? { text: `Done, ${plural(again.words, "word")}. Copy it from here.` } : { text: again.error || "It did not work this time either.", tone: "problem" });
    } catch (error) {
      toast({ text: errorMessage(error), tone: "problem" });
    } finally {
      setBusy(false);
    }
  };

  const command = e.mode === "command";
  const speed = e.durationMs > 1500 && e.raw ? Math.round(e.raw.trim().split(/\s+/).length / (e.durationMs / 60_000)) : 0;
  const facts = [
    e.status === "ok" && plural(e.words, "word"),
    spokenDuration(e.durationMs),
    speed > 0 && speed < 400 && `${speed} words a minute`,
    e.mode === "handsFree" && "hands-free",
    command && "command",
    e.polished && !command && "AI polish",
    models?.find((m) => m.id === e.modelId)?.name,
  ].filter(Boolean);

  return (
    <div className="entry">
      {e.text || e.raw ? (
        <>
          <Pair raw={e.raw} text={e.text} compare={!command && Boolean(e.raw && e.text)} saidLabel={command ? "You asked for" : "You said"} />
          <Edits edits={e.edits} />
        </>
      ) : (
        <p className="entry-quiet">{quiet}</p>
      )}
      {e.status === "failed" && Boolean(e.text || e.raw) && <p className="entry-quiet">{quiet}</p>}
      <p className="facts mono">{facts.join(", ")}</p>
      <div className="entry-tools">
        {e.text && (
          <Button small look="primary" className="copy" onClick={() => void copy(e.text, "text")}>
            <span data-off={copied || undefined}>Copy</span>
            <span data-off={!copied || undefined} aria-hidden={!copied}>
              Copied
            </span>
          </Button>
        )}
        {e.raw && e.raw !== e.text && (
          <Button small onClick={() => void copy(e.raw, "raw")}>
            Copy what you said
          </Button>
        )}
        {e.hasAudio && (
          <Button small look={e.text ? "plain" : "primary"} busy={busy} onClick={() => void retry()}>
            {slow ? "Listening again" : e.status === "ok" ? "Transcribe again" : e.status === "cancelled" ? "Write it anyway" : "Try again"}
          </Button>
        )}
        <Button small look="quiet" onClick={() => onDelete([e.id])}>
          Delete
        </Button>
        <span className="sr" role="status">
          {copied ? "Copied" : ""}
        </span>
      </div>
    </div>
  );
}
