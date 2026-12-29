import { memo, useMemo, type ReactNode } from "react";
import { diffWords, type Segment } from "../lib/diff";
import { EDIT_NAMES } from "../lib/history";
import type { Edit } from "../lib/types";

function Marked({ segments, as: Tag }: { segments: Segment[]; as: "del" | "ins" }) {
  return segments.map((s, i) => (s.changed ? <Tag key={i}>{s.text}</Tag> : s.text));
}

interface PairProps {
  raw: string;
  text: string;
  /** Mark the words that differ. Off when the two are not versions of each other. */
  compare?: boolean;
  saidLabel?: string;
  writtenLabel?: string;
  children?: ReactNode;
}

/** What you said on gold, what was written on silver. */
export const Pair = memo(function Pair({ raw, text, compare = true, saidLabel = "You said", writtenLabel = "Written" }: PairProps) {
  const diff = useMemo(() => (compare ? diffWords(raw, text) : null), [compare, raw, text]);
  return (
    <div className="pair">
      <section className="sheet said" aria-label={saidLabel}>
        <h4>{saidLabel}</h4>
        <p dir="auto">{diff ? <Marked segments={diff.said} as="del" /> : raw}</p>
      </section>
      <section className="sheet written" aria-label={writtenLabel}>
        <h4>{writtenLabel}</h4>
        <p dir="auto">{diff ? <Marked segments={diff.written} as="ins" /> : text}</p>
      </section>
    </div>
  );
});

const short = (s: string) => {
  const line = s.replace(/\n/g, " ↵ ").trim();
  return line.length > 48 ? `${line.slice(0, 47).trimEnd()}…` : line;
};

/** Each change by name, so nothing about the clean-up is a mystery. */
export function Edits({ edits }: { edits: Edit[] }) {
  if (!edits.length) return null;
  return (
    <ul className="edits" aria-label="What changed">
      {edits.slice(0, 24).map((e, i) => (
        <li key={i}>
          <b>{EDIT_NAMES[e.kind] ?? e.kind}</b>
          {e.from && <del>{short(e.from)}</del>}
          {e.to ? (
            <>
              {e.from && <span aria-label="became"> → </span>}
              <ins>{short(e.to)}</ins>
            </>
          ) : (
            <span className="muted"> removed</span>
          )}
        </li>
      ))}
      {edits.length > 24 && <li className="muted">and {edits.length - 24} more</li>}
    </ul>
  );
}
