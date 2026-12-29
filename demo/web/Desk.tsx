import { useEffect, useLayoutEffect, useRef, type ReactNode } from "react";
import { useWay } from "../../src/ui/Glide";
import type { AppId, Dictation, View } from "./dictation";

interface PadProps {
  d: Dictation;
  view: View;
  app: AppId;
  label: string;
  placeholder: string;
}

/** A text box with a picture of itself behind: it marks what was just written, and shows the cursor also while the focus is elsewhere. */
function Pad({ d, view, app, label, placeholder }: PadProps) {
  const box = useRef<HTMLTextAreaElement>(null);
  const caret = useRef<HTMLElement>(null);
  const text = view.texts[app];
  const [from, to] = view.carets[app];
  const { last } = view;
  const mark = last?.placed && last.app === app ? ([last.at, last.at + last.put.length] as const) : null;

  // The page moved the cursor while the box did not have the focus.
  const moved = useRef(false);
  useLayoutEffect(() => {
    const el = box.current!;
    if (el.selectionStart === from && el.selectionEnd === to) return;
    if (document.activeElement === el) el.setSelectionRange(from, to);
    else moved.current = true;
  }, [text, from, to]);
  useEffect(() => {
    const el = box.current!;
    const read = () => document.activeElement === el && d.caret(app, el.selectionStart, el.selectionEnd);
    el.addEventListener("selectionchange", read);
    return () => el.removeEventListener("selectionchange", read);
  }, [d, app]);
  useLayoutEffect(() => {
    const line = caret.current;
    const scroller = line?.closest<HTMLElement>(".win-scroll");
    if (!line || !scroller) return;
    const a = line.getBoundingClientRect();
    const b = scroller.getBoundingClientRect();
    if (a.bottom > b.bottom - 12) scroller.scrollTop += a.bottom - b.bottom + 12;
    else if (a.top < b.top + 4) scroller.scrollTop -= b.top - a.top + 4;
  }, [text, to]);

  // Cut the text at the mark and at the cursor.
  const cuts = [...new Set([0, to, ...(mark ?? []), text.length])].filter((n) => n <= text.length).sort((a, b) => a - b);
  const pieces: ReactNode[] = [];
  const cursor = <i key="caret" className="pad-caret" ref={caret} />;
  cuts.forEach((at, i) => {
    if (at === to) pieces.push(cursor);
    const next = cuts[i + 1];
    if (next === undefined) return;
    const part = text.slice(at, next);
    pieces.push(mark && at >= mark[0] && next <= mark[1] ? <mark key={at}>{part}</mark> : part);
  });
  return (
    <div className="pad">
      <div className="pad-back" aria-hidden="true">
        {pieces}
        {"\u200b"}
      </div>
      <textarea
        ref={box}
        rows={1}
        data-app={app}
        aria-label={label}
        placeholder={placeholder}
        value={text}
        spellCheck={false}
        onChange={(ev) => d.edit(app, ev.target.value, [ev.target.selectionStart, ev.target.selectionEnd])}
        onSelect={(ev) => d.caret(app, ev.currentTarget.selectionStart, ev.currentTarget.selectionEnd)}
        onFocus={(ev) => {
          // Coming in with Tab: back to where the cursor was. A click puts it somewhere itself.
          if (moved.current && !ev.currentTarget.matches(":active")) ev.currentTarget.setSelectionRange(from, to);
          moved.current = false;
        }}
        onKeyDown={(ev) => {
          if (ev.key === "z" && (ev.ctrlKey || ev.metaKey) && !ev.shiftKey && mark) {
            ev.preventDefault();
            d.undo();
          }
          if (app === "chat" && ev.key === "Enter" && !ev.shiftKey && !ev.nativeEvent.isComposing) {
            ev.preventDefault();
            d.send();
          }
        }}
      />
    </div>
  );
}

function Win({ d, view, app, title, children }: { d: Dictation; view: View; app: AppId; title: string; children: ReactNode }) {
  const on = view.app === app;
  const ref = useRef<HTMLElement>(null);
  return (
    <section
      ref={ref}
      className={`win win-${app}`}
      data-on={on || undefined}
      aria-label={`${title}${on ? ", your words go here" : ""}`}
      onFocus={() => d.select(app)}
      onPointerDown={(ev) => {
        d.select(app);
        const target = ev.target as Element;
        if (ev.pointerType === "mouse" && ev.button === 0 && !target.closest("textarea, button")) {
          ev.preventDefault();
          ref.current?.querySelector("textarea")?.focus({ preventScroll: true });
        }
      }}
    >
      <header className="win-bar" aria-hidden="true">
        <b>{title}</b>
        <span className="win-dots">
          <i />
          <i />
          <i />
        </span>
      </header>
      {children}
    </section>
  );
}

export function Desk({ d, view }: { d: Dictation; view: View }) {
  const way = useWay(view.app, ["chat", "email", "notes"].indexOf(view.app));
  const talk = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (talk.current) talk.current.scrollTop = talk.current.scrollHeight;
  }, [view.sent, view.texts.chat, view.app]);
  return (
    <div className="desk" data-came={way || undefined}>
      <Win d={d} view={view} app="chat" title="Chat">
        <div className="chat-log" ref={talk} role="log" aria-label="Messages" tabIndex={0}>
          <p className="chat-who">Maya</p>
          <p className="chat-in">Are we still on for tomorrow?</p>
          <p className="chat-in">When do we ship?</p>
          {view.sent.map((text, i) => (
            <p key={i} className="chat-out">
              {text}
            </p>
          ))}
        </div>
        <div className="chat-write">
          <div className="win-scroll">
            <Pad d={d} view={view} app="chat" label="Message to Maya" placeholder="Write a message" />
          </div>
          <button type="button" className="btn btn-small" disabled={!view.texts.chat.trim()} onClick={() => d.send()}>
            Send
          </button>
        </div>
      </Win>
      <Win d={d} view={view} app="email" title="Email">
        <dl className="mail-head">
          <div>
            <dt>To</dt>
            <dd>Priya</dd>
          </div>
          <div>
            <dt>Subject</dt>
            <dd>The draft</dd>
          </div>
        </dl>
        <div className="win-scroll win-fill">
          <Pad d={d} view={view} app="email" label="Email to Priya" placeholder="Write your email" />
        </div>
      </Win>
      <Win d={d} view={view} app="notes" title="Notes">
        <p className="note-title">This week</p>
        <div className="win-scroll win-fill">
          <Pad d={d} view={view} app="notes" label="Note" placeholder="Write a note" />
        </div>
      </Win>
    </div>
  );
}
