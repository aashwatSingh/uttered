import { useMemo, useState, type CSSProperties, type KeyboardEvent, type PointerEvent } from "react";
import { api } from "../lib/api";
import { useApp, useDelayed, useResource } from "../lib/store";
import { axisTop, fillDays, monthLabels, type DayWords } from "../lib/chart";
import { count, fromDayKey, hoursAndMinutes, plural, spokenHours } from "../lib/format";
import { Button, Keys, Problem } from "../ui/controls";
import type { Stats } from "../lib/types";

const DAYS = 84;
const longDay = (key: string) => fromDayKey(key).toLocaleDateString("en-US", { weekday: "long", month: "long", day: "numeric" });

export function Insights() {
  const stats = useResource("stats", api.getStats, "historyChanged");
  const slow = useDelayed(!stats.data && !stats.error);
  if (stats.error && !stats.data) {
    return (
      <>
        <h1>Insights</h1>
        <Problem title="Your numbers did not load" message={stats.error} onRetry={stats.reload} />
      </>
    );
  }
  return (
    <>
      <h1>Insights</h1>
      {stats.data ? (
        <Numbers stats={stats.data} />
      ) : (
        <p className="lede" role="status">
          {slow ? "Counting your words…" : "\u00a0"}
        </p>
      )}
    </>
  );
}

function Numbers({ stats }: { stats: Stats }) {
  const { settings, permissions } = useApp();
  const days = useMemo(() => fillDays(stats.perDay, DAYS), [stats.perDay]);
  if (stats.totalWords === 0) {
    return (
      <div className="panel empty">
        <h2>Nothing to count yet</h2>
        <p>
          Hold <Keys shortcut={settings.shortcuts.hold} platform={permissions.platform} /> and say something. Your words, your speed and the time you save will add up here. The counting happens on this computer.
        </p>
      </div>
    );
  }
  const used = days.filter((d) => d.words > 0);
  const best = used.reduce<DayWords | null>((top, d) => (!top || d.words > top.words ? d : top), null);
  const usual = used.length ? used.reduce((sum, d) => sum + d.words, 0) / used.length : 0;
  return (
    <>
      <p className="lede">
        You have written {plural(stats.totalWords, "word")} by talking.
        {stats.minutesSaved >= 5 && <> Typing them would have taken about {spokenHours(stats.minutesSaved)} longer.</>}
      </p>
      <div className="ledger panel">
        <dl>
          <Line term="Today" value={plural(stats.wordsToday, "word")} />
          <Line term="In a row" value={plural(stats.dayStreak, "day")} />
          <Line term="Speaking speed" value={stats.averageWpm ? `${count(stats.averageWpm)} words a minute` : "Not known yet"} />
        </dl>
        <dl>
          <Line term="Time saved" value={hoursAndMinutes(stats.minutesSaved)} />
          <Line term="A usual day" value={plural(usual, "word")} />
          <Line term="Best day" value={best ? plural(best.words, "word") : "None yet"} />
        </dl>
      </div>
      <Chart days={days} />
      <p className="hint">Time saved compares your speaking speed with typing at 40 words a minute. All of this is counted on your computer and stays there.</p>
    </>
  );
}

const Line = ({ term, value }: { term: string; value: string }) => (
  <div>
    <dt>{term}</dt>
    <dd>{value}</dd>
  </div>
);

function Chart({ days }: { days: DayWords[] }) {
  const [active, setActive] = useState<number | null>(null);
  const [table, setTable] = useState(false);
  const top = axisTop(Math.max(...days.map((d) => d.words)));
  const labels = useMemo(() => monthLabels(days), [days]);
  const shown = active === null ? null : days[active]!;
  const at = active ?? days.length - 1;

  const keys = (ev: KeyboardEvent) => {
    const step = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1, PageUp: -7, PageDown: 7 }[ev.key];
    let next = step ? at + step : ev.key === "Home" ? 0 : ev.key === "End" ? days.length - 1 : null;
    if (ev.key === "Escape") return setActive(null);
    if (next === null) return;
    ev.preventDefault();
    next = Math.min(days.length - 1, Math.max(0, next));
    setActive(next);
  };
  const point = (ev: PointerEvent) => {
    const cell = (ev.target as Element).closest<HTMLElement>("[data-i]");
    if (cell) setActive(Number(cell.dataset.i));
  };

  return (
    <figure className="panel chart">
      <figcaption>
        <h2>Words written each day</h2>
        <Button small look="quiet" aria-pressed={table} onClick={() => setTable(!table)}>
          {table ? "Show the chart" : "Show as a table"}
        </Button>
      </figcaption>
      {table ? (
        <div className="chart-table" tabIndex={0} role="group" aria-label="Words written each day, as a table">
          <table>
            <thead>
              <tr>
                <th scope="col">Day</th>
                <th scope="col">Words</th>
              </tr>
            </thead>
            <tbody>
              {[...days].reverse().map((d) => (
                <tr key={d.day}>
                  <th scope="row">{longDay(d.day)}</th>
                  <td>{count(d.words)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : (
        <div className="plot">
          <div className="plot-axis" aria-hidden="true">
            <span>{count(top)}</span>
            <span>{count(top / 2)}</span>
            <span>0</span>
          </div>
          <div
            className="plot-bars"
            role="slider"
            tabIndex={0}
            aria-label="Words written each day, last 12 weeks"
            aria-valuemin={0}
            aria-valuemax={days.length - 1}
            aria-valuenow={at}
            aria-valuetext={`${longDay(days[at]!.day)}: ${plural(days[at]!.words, "word")}`}
            onKeyDown={keys}
            onFocus={(ev) => ev.target.matches(":focus-visible") && setActive(at)}
            onBlur={() => setActive(null)}
            onPointerMove={point}
            onPointerDown={point}
            onPointerLeave={() => setActive(null)}
          >
            {days.map((d, i) => (
              <span key={d.day} data-i={i} data-on={i === active || undefined} data-old={i < DAYS / 2 || undefined}>
                {d.words > 0 && <i style={{ height: `${Math.max(1.2, (d.words / top) * 100)}%` }} />}
              </span>
            ))}
            {shown && (
              <div className="tip" style={{ "--at": (active! + 0.5) / days.length } as CSSProperties}>
                <b>{plural(shown.words, "word")}</b>
                <span>{longDay(shown.day)}</span>
              </div>
            )}
          </div>
          <div className="plot-months" aria-hidden="true">
            {labels.map((l) => (
              <span key={l.at} style={{ left: `${(l.at / days.length) * 100}%` }} data-old={l.at < DAYS / 2 || undefined}>
                {l.text}
              </span>
            ))}
          </div>
        </div>
      )}
    </figure>
  );
}
