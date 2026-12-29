//! "First ... second ... third" and "one ... two ..." as numbered lists.

use crate::lexicon::*;
use crate::token::*;
use crate::EditKind::List;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Style {
    Ordinal,
    /// one, two / 1. 2.
    Count,
    /// number one, number two
    Numbered,
}

#[derive(Clone, Copy, Debug)]
struct Marker {
    at: usize,
    len: usize,
    n: u32,
    /// Starts its clause.
    clear: bool,
    /// Followed by a pause of its own.
    paused: bool,
    /// Already written as `1.` at the start of a line.
    written: bool,
}

fn marker(v: View, i: usize) -> Option<(Style, Marker)> {
    let t = &v.0[i];
    if t.has(LOCK) {
        return None;
    }
    let next = v.w(i + 1);
    let mut len = 1;
    let (style, n) = match t.low.as_str() {
        "first" | "firstly" => (Style::Ordinal, 1),
        "second" | "secondly" => (Style::Ordinal, 2),
        "third" | "thirdly" => (Style::Ordinal, 3),
        "fourth" | "fourthly" => (Style::Ordinal, 4),
        "fifth" | "fifthly" => (Style::Ordinal, 5),
        "sixth" => (Style::Ordinal, 6),
        "seventh" => (Style::Ordinal, 7),
        "eighth" => (Style::Ordinal, 8),
        "ninth" => (Style::Ordinal, 9),
        "tenth" => (Style::Ordinal, 10),
        "lastly" | "finally" => (Style::Ordinal, 0),
        "number" if v.flows(i) => {
            len = 2;
            (Style::Numbered, small(next)?)
        }
        w => (Style::Count, small(w)?),
    };
    if style == Style::Ordinal && n > 0 && next == "of" && v.w(i + 2) == "all" {
        len = 3;
    }
    if style == Style::Ordinal && n == 1 && next == "off" {
        len = 2;
    }
    let last = v.0.get(i + len - 1)?;
    let prev = v.back(i, 1);
    let clear = v.at_break(i) || matches!(prev, "and" | "then") && i >= 1 && v.at_break(i - 1);
    // "the first time", "a second", "one of them"
    let after = v.w(i + len);
    if !last.breaks() {
        let trap = match style {
            Style::Ordinal => {
                len == 1
                    && (matches!(after, "time" | "place" | "one" | "person" | "thing" | "half" | "name" | "class" | "day" | "week" | "year" | "month" | "quarter" | "floor" | "page" | "chapter" | "grade" | "round" | "draft" | "version" | "part" | "and" | "or" | "quarter's" | "step" | "date" | "aid" | "lady" | "hand" | "grader" | "party" | "but")
                        || !v.at_break(i) && (det(prev) && prev != "that" || prep(prev) || matches!(prev, "came" | "finished" | "ranked" | "placed" | "one" | "split" | "very" | "is" | "was" | "at")))
            }
            Style::Count => matches!(after, "of" | "or" | "and" | "to" | "more" | "day" | "by" | "hundred" | "thousand" | "million" | "point" | "percent" | "pm" | "am" | "o'clock" | "another" | "thing") || !v.at_break(i) && (det(prev) || matches!(prev, "at" | "of" | "in" | "by" | "to" | "or" | "than" | "only" | "about" | "from")),
            Style::Numbered => false,
        };
        if trap {
            return None;
        }
    }
    let written = style == Style::Count && t.gap.is_break() && t.text.bytes().all(|b| b.is_ascii_digit()) && t.post == ".";
    Some((style, Marker { at: i, len, n, clear, paused: last.breaks(), written }))
}

fn small(w: &str) -> Option<u32> {
    crate::numbers::unit(w).map(|n| n as u32).or(if w == "ten" { Some(10) } else { None }).or_else(|| (w.len() <= 2).then(|| crate::numbers::digits(w)).flatten().map(|n| n as u32)).filter(|n| (1..=30).contains(n))
}

/// "three things", "my list", "the steps are": the number promised, or 0 when only a list is.
fn intro(v: View, first: usize) -> Option<u32> {
    let lo = first.saturating_sub(9);
    let mut found = None;
    for k in lo..first {
        if v.0[k].ends_sentence() && k + 1 < first {
            found = None;
            continue;
        }
        let w = v.w(k);
        if matches!(
            w,
            "things" | "items" | "reasons" | "points" | "steps" | "tasks" | "options" | "goals" | "priorities" | "questions" | "ideas" | "changes" | "issues" | "problems" | "topics" | "rules" | "parts"
                | "requirements" | "updates" | "bugs" | "features" | "stages" | "phases" | "ingredients" | "errands" | "chores" | "takeaways"
        ) {
            // "two quick things"
            let promised = (1..=3).filter_map(|b| (k >= b).then(|| small(v.w(k - b))).flatten()).next();
            found = Some(promised.unwrap_or(0));
        } else if matches!(w, "list" | "agenda" | "following" | "todo" | "to-do" | "plan" | "groceries") {
            found = found.or(Some(0));
        }
    }
    found
}

pub fn apply(doc: &mut Doc) {
    let v = View(&doc.toks);
    let mut runs: Vec<(Style, Vec<Marker>)> = Vec::new();
    // One open run per style.
    let mut open: [Vec<Marker>; 3] = Default::default();
    let slot = |s: Style| match s {
        Style::Ordinal => 0,
        Style::Count => 1,
        Style::Numbered => 2,
    };
    let styles = [Style::Ordinal, Style::Count, Style::Numbered];
    let mut i = 0;
    while i < v.0.len() {
        let Some((s, mut m)) = marker(v, i) else {
            i += 1;
            continue;
        };
        let run = &mut open[slot(s)];
        let expected = run.last().map_or(1, |l| l.n + 1);
        if m.n == 0 {
            // "finally" closes a list that already has two items.
            if run.len() >= 2 && m.clear {
                m.n = expected;
            } else {
                i += 1;
                continue;
            }
        }
        let room = run.last().is_none_or(|l| (1..=80).contains(&(m.at as i64 - (l.at + l.len) as i64)));
        if m.n == expected && room {
            run.push(m);
        } else if m.n == 1 {
            if run.len() >= 2 {
                runs.push((s, std::mem::take(run)));
            }
            *run = vec![m];
        }
        i += m.len;
    }
    for s in styles {
        let r = std::mem::take(&mut open[slot(s)]);
        if r.len() >= 2 {
            runs.push((s, r));
        }
    }
    runs.retain(|(s, r)| convincing(v, *s, r));
    runs.sort_by_key(|(_, r)| r[0].at);
    if runs.is_empty() {
        return bullets_only(doc);
    }
    // Overlapping runs: the first one wins.
    let mut end = 0;
    let mut chosen: Vec<Vec<Marker>> = Vec::new();
    for (_, r) in runs {
        if r[0].at >= end {
            end = r[r.len() - 1].at + 1;
            chosen.push(r);
        }
    }
    write(doc, &chosen);
    bullets_only(doc);
}

fn convincing(v: View, style: Style, r: &[Marker]) -> bool {
    let last = &r[r.len() - 1];
    // Every item needs words, the last one too.
    if last.at + last.len >= v.0.len() {
        return false;
    }
    if r.iter().all(|m| m.written) {
        return true;
    }
    let all_clear = r.iter().all(|m| m.clear);
    let all_paused = r.iter().all(|m| m.paused);
    let intro = intro(v, r[0].at);
    let promised = intro.is_some_and(|n| n as usize == r.len());
    match style {
        Style::Numbered => all_clear || r.len() >= 3 || intro.is_some() || r[0].at == 0,
        Style::Ordinal => (all_clear && (all_paused || r.len() >= 3 || intro.is_some())) || promised || (r.len() >= 3 && (r[0].at == 0 || intro.is_some())),
        Style::Count => {
            if all_clear && all_paused {
                return true;
            }
            // The recogniser wrote "1. eggs 2. milk 3. bread".
            if all_paused && (r.len() >= 3 || intro.is_some()) && r[0].clear {
                return true;
            }
            if intro.is_none() || !(r[0].clear || v.0[r[0].at - 1].post.is_empty()) {
                return false;
            }
            // "one apple two bananas three oranges" counts fruit.
            let head = |m: &Marker| v.w(m.at + m.len);
            let plural = |w: &str| w.len() > 3 && w.ends_with('s') && !w.ends_with("ss") && !matches!(w, "this" | "always" | "yes");
            let fruit = !plural(head(&r[0])) && !stop_word(head(&r[0])) && r[1..].iter().all(|m| plural(head(m)));
            !fruit && (promised || r.len() >= 3 || all_clear)
        }
    }
}

fn stop_word(w: &str) -> bool {
    det(w) || prep(w) || aux(w) || subject(w)
}

/// Where the last item stops: the end of its sentence, or a line break.
fn item_end(v: View, from: usize) -> usize {
    let mut k = from;
    while k < v.0.len() {
        if k > from && v.0[k].gap.is_break() {
            return k;
        }
        if v.0[k].ends_sentence() {
            return k + 1;
        }
        k += 1;
    }
    k
}

fn write(doc: &mut Doc, lists: &[Vec<Marker>]) {
    let toks = std::mem::take(&mut doc.toks);
    let v = View(&toks);
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    let mut done = 0;
    for r in lists {
        out.extend(toks[done..r[0].at].iter().cloned());
        trim_link(doc, &mut out);
        if let Some(p) = out.last_mut() {
            // The words that introduce the list end in a colon.
            let intro = intro(v, r[0].at).is_some();
            if !p.has(SNIP) && (matches!(p.post.as_str(), "" | "," | ":" | ";" | "–") || p.post == "." && intro && !p.has(SPOKEN)) {
                p.post = ":".into();
            }
        }
        for (x, m) in r.iter().enumerate() {
            let mut t = Doc::merge(&toks, m.at, m.len, format!("{}.", m.n), List);
            t.post.clear();
            t.pre.clear();
            t.flags |= ITEM | SYM;
            t.gap = if out.is_empty() { Gap::None } else { Gap::Line };
            out.push(t);
            let a = m.at + m.len;
            let last = x + 1 == r.len();
            let z = if last { item_end(v, a) } else { r[x + 1].at };
            let begin = out.len();
            out.extend(toks[a..z].iter().cloned());
            if let Some(f) = out.get_mut(begin) {
                f.gap = Gap::Space;
                f.flags |= RAWSTART;
            }
            if !last {
                trim_link(doc, &mut out);
            }
            close_item(&mut out, begin);
            done = z;
        }
        if done < toks.len() {
            out.extend(toks[done..=done].iter().cloned());
            if let Some(n) = out.last_mut() {
                n.gap = Gap::Para;
            }
            done += 1;
        }
    }
    out.extend(toks[done..].iter().cloned());
    doc.toks = out;
}

/// "... and second": the "and" belongs to the marker.
fn trim_link(doc: &mut Doc, out: &mut Vec<Tok>) {
    while out.last().is_some_and(|t| matches!(t.low.as_str(), "and" | "then") && !t.has(LOCK) && t.post.chars().all(|c| c == ',')) && out.len() > 1 && out[out.len() - 2].breaks() {
        if let Some(t) = out.pop() {
            doc.cut(&t, List);
        }
    }
}

/// Items carry no full stop unless they hold several sentences.
fn close_item(out: &mut [Tok], begin: usize) {
    let Some((p, rest)) = out[begin..].split_last_mut() else { return };
    let long = rest.iter().any(Tok::ends_sentence);
    if matches!(p.post.as_str(), "," | ";") || p.post == "." && !long && !p.has(SNIP) {
        p.post.clear();
    }
}

/// Finish lists made by the spoken word "bullet".
fn bullets_only(doc: &mut Doc) {
    if !doc.toks.iter().any(|t| t.has(ITEM) && t.text == "-") {
        return;
    }
    let n = doc.toks.len();
    let at: Vec<usize> = (0..n).filter(|&i| doc.toks[i].has(ITEM) && doc.toks[i].text == "-").collect();
    if at[0] > 0 {
        let p = &mut doc.toks[at[0] - 1];
        if matches!(p.post.as_str(), "" | "," | ";") && !p.has(SNIP | ITEM) {
            p.post = ":".into();
        }
    } else {
        doc.toks[0].gap = Gap::None;
    }
    for (x, &i) in at.iter().enumerate() {
        let end = match at.get(x + 1) {
            Some(&e) => e,
            None => item_end(View(&doc.toks), i + 1),
        };
        if i + 1 < end {
            doc.toks[i + 1].gap = Gap::Space;
            doc.toks[i + 1].flags |= RAWSTART;
            close_item(&mut doc.toks[..end], i + 1);
        }
        if x + 1 == at.len() && end < n && !doc.toks[end].gap.is_break() {
            doc.toks[end].gap = Gap::Para;
        }
    }
}
