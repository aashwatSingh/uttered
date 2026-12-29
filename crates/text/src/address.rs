//! Spoken email addresses, web addresses, file names and handles.

use crate::lexicon::*;
use crate::numbers::{cardinal, unit};
use crate::token::*;
use crate::EditKind::Punctuation;

/// Words that cannot be part of an address, so they mark where it begins.
fn stop(w: &str) -> bool {
    det(w)
        || prep(w)
        || aux(w)
        || conj(w)
        || subject(w)
        || be(w)
        || matches!(
            w,
            "" | "me" | "him" | "us" | "them" | "not" | "just" | "please" | "visit" | "check" | "see" | "use" | "try" | "open" | "buy" | "go" | "get" | "find" | "browse" | "search" | "join" | "call"
                | "email" | "contact" | "called" | "website" | "site" | "url" | "link" | "address" | "domain" | "out" | "up" | "online" | "available" | "here" | "there" | "now" | "like" | "is"
                | "file" | "named" | "edit" | "run" | "read" | "send" | "it" | "dot" | "say" | "type" | "delete" | "rename" | "update" | "create" | "add" | "new" | "comma" | "period" | "line"
        )
}

/// The text of a word inside an address, or None if it cannot be there.
fn piece(t: &Tok) -> Option<String> {
    let ok = !t.has(LOCK) && !t.low.is_empty() && t.low.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '+')) && t.low.is_ascii();
    ok.then(|| unit(&t.low).map_or_else(|| t.low.clone(), |u| if t.low == "one" { "1".into() } else { u.to_string() }))
}

fn joiner(w: &str) -> Option<char> {
    Some(match w {
        "dot" => '.',
        "underscore" => '_',
        "dash" | "hyphen" => '-',
        "plus" => '+',
        _ => return None,
    })
}

/// Already an address, path or file name in the raw text: `me@example.com`, `www.example.com/a`,
/// `main.py`, `/usr/bin`.
pub fn written(w: &str) -> bool {
    if w.contains("://") || w.starts_with("www.") || w.starts_with('/') && w.len() > 1 {
        return true;
    }
    let host = w.rsplit_once('@').map_or(w, |p| p.1).split('/').next().unwrap_or("");
    let Some((name, end)) = host.rsplit_once('.') else { return false };
    name.starts_with(|c: char| c.is_ascii_alphanumeric()) && (tld(end) || file_ext(end) || w.contains('@'))
}

/// Most words a spoken address can hold on either side. Keeps repeated "dot dot dot" linear.
const REACH: usize = 16;

struct Host {
    /// First and last token.
    from: usize,
    to: usize,
    text: String,
    ext: bool,
}

/// `example dot com` with the "dot" at token `d`: walk out both ways.
fn host(v: View, d: usize, floor: usize) -> Option<Host> {
    if d == 0 || !v.run(d - 1, 3) {
        return None;
    }
    let first = &v.0[d - 1];
    if stop(&first.low) && !matches!(first.low.as_str(), "me" | "about" | "link" | "contact" | "try" | "see" | "open" | "get" | "go") || first.has(LOCK) {
        return None;
    }
    // Walk right to the last known ending.
    let mut text = piece(first)?;
    let mut k = d;
    let mut good: Option<(usize, usize, bool)> = None;
    while v.w(k) == "dot" && k + 1 < v.0.len() && v.flows(k) && k < d + REACH {
        let label = &v.0[k + 1];
        let p = piece(label)?;
        text.push('.');
        text.push_str(&p);
        if tld(&label.low) && !(label.low == "me" && common(&first.low) && v.flows(k + 1) && v.w(k + 2) != "slash") {
            good = Some((k + 1, text.len(), false));
        } else if file_ext(&label.low) && good.is_none() {
            good = Some((k + 1, text.len(), true));
        }
        if !v.flows(k + 1) {
            break;
        }
        k += 2;
    }
    let (to, len, ext) = good?;
    text.truncate(len);
    // Walk left over more labels: "w w w dot example dot com", "docs dot example dot com",
    // and over "dash" and "underscore": "my dash site dot com".
    let mut from = d - 1;
    let floor = floor.max(d.saturating_sub(REACH));
    while from >= floor + 2 && v.run(from - 2, 3) {
        let Some(j) = joiner(v.w(from - 1)).filter(|c| *c != '+') else { break };
        let t = &v.0[from - 2];
        let Some(p) = piece(t).filter(|_| !stop(&t.low) || j != '.') else { break };
        if stop(&t.low) && matches!(j, '-') {
            break;
        }
        text.insert(0, j);
        text.insert_str(0, &p);
        from -= 2;
    }
    if text.starts_with("w.") && from >= floor + 2 && v.w(from - 1) == "w" && v.w(from - 2) == "w" {
        text.insert_str(0, "ww");
        from -= 2;
    }
    // Two words that make one name: "go to hacker news dot com".
    if !ext && from > floor && v.flows(from - 1) && !text.starts_with("www") {
        let t = &v.0[from - 1];
        let lead = if from >= 2 { v.w(from - 2) } else { "" };
        let clear = matches!(lead, "to" | "visit" | "at" | "on" | "from" | "is");
        if clear && from > floor + 1 && !stop(&t.low) && t.low.chars().all(|c| c.is_ascii_alphanumeric()) && !matches!(t.low.as_str(), "our" | "work" | "look" | "sign" | "buy") {
            text.insert_str(0, &t.low);
            from -= 1;
        }
    }
    Some(Host { from, to, text, ext })
}

/// Everything after the host: "slash pricing slash team dash plan".
fn path(v: View, mut k: usize, text: &mut String) -> usize {
    let end = k + 4 * REACH;
    while k < end && v.run(k, 2) && v.w(k + 1) == "slash" {
        if !v.flows(k + 1) {
            text.push('/');
            return k + 1;
        }
        let Some(p) = piece(&v.0[k + 2]) else { break };
        text.push('/');
        text.push_str(&p);
        k += 2;
        // "v two"
        if p == "v" && v.flows(k) {
            if let Some(u) = unit(v.w(k + 1)) {
                text.push_str(&u.to_string());
                k += 1;
            }
        }
        while k < end && v.run(k, 3) {
            let Some(j) = joiner(v.w(k + 1)).filter(|c| *c != '+') else { break };
            let Some(p) = piece(&v.0[k + 2]) else { break };
            text.push(j);
            text.push_str(&p);
            k += 2;
        }
    }
    k
}

fn mail_host(h: &str) -> bool {
    matches!(h.split('.').next().unwrap_or(""), "gmail" | "outlook" | "hotmail" | "yahoo" | "icloud" | "proton" | "protonmail" | "aol" | "fastmail" | "gmx" | "googlemail" | "live")
}

/// The part before "at", walking left from token `at - 1`: first token and text.
fn local(v: View, at: usize, floor: usize, sure: bool) -> Option<(usize, String, bool)> {
    let floor = floor.max(at.saturating_sub(REACH));
    let mut from = at - 1;
    let mut text;
    let mut strong = false;
    // A number at the end: "john ninety nine at".
    let mut num = None;
    for n in (1..=2).rev() {
        if at > floor + n && v.run(at - n, n) {
            if let Some(c) = cardinal(v, at - n).filter(|c| c.len == n && (c.val >= 10 || c.digits)) {
                num = Some((n, c.val));
                break;
            }
        }
    }
    if let Some((n, val)) = num {
        if at < floor + n + 1 || !v.flows(at - n - 1) || (stop(v.w(at - n - 1)) && joiner(v.w(at - n - 1)).is_none()) {
            return None;
        }
        from = at - n;
        text = val.to_string();
        strong = true;
    } else {
        let t = &v.0[from];
        if stop(&t.low) {
            return None;
        }
        text = piece(t)?;
        strong |= text.contains(['.', '_']) || text.chars().any(|c| c.is_ascii_digit());
    }
    loop {
        if from >= floor + 2 && v.run(from - 2, 3) {
            if let Some(j) = joiner(v.w(from - 1)) {
                let p = piece(&v.0[from - 2])?;
                text.insert(0, j);
                text.insert_str(0, &p);
                from -= 2;
                strong = true;
                continue;
            }
        }
        if from > floor && v.flows(from - 1) {
            let t = &v.0[from - 1];
            let letter = t.low.len() == 1 && t.low.as_bytes()[0].is_ascii_alphabetic() && !matches!(t.low.as_str(), "a" | "i");
            let digit = unit(&t.low).is_some() || t.low.len() <= 2 && t.low.bytes().all(|b| b.is_ascii_digit());
            let tail_is_digits = text.bytes().all(|b| b.is_ascii_digit());
            // Spelled letters, "mark two two", and "john 99".
            if letter || (digit && text.as_bytes()[0].is_ascii_digit()) || (tail_is_digits && num.is_some() && !stop(&t.low)) || (tail_is_digits && num.is_none() && !stop(&t.low) && piece(t).is_some()) {
                text.insert_str(0, &piece(t)?);
                from -= 1;
                strong = true;
                continue;
            }
            // "my address is john smith at gmail dot com"
            let intro = from >= 2 && matches!(v.w(from - 2), "is" | "address") && !stop(&t.low);
            if sure && intro && !text.contains(['.', '_', '-']) && from > floor + 1 {
                text.insert_str(0, &piece(t)?);
                from -= 1;
            }
        }
        break;
    }
    Some((from, text, strong))
}

fn mail_talk(v: View, i: usize) -> bool {
    (1..=5).any(|k| matches!(v.back(i, k), "email" | "e-mail" | "mail" | "address" | "cc" | "bcc" | "emails"))
}

pub fn apply(doc: &mut Doc) {
    let busy = doc.toks.iter().any(|t| matches!(t.low.as_str(), "dot" | "at" | "hashtag" | "@" | "sign"));
    if !busy {
        return;
    }
    let toks = std::mem::take(&mut doc.toks);
    let v = View(&toks);
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    // Tokens before `done` are already in `out`, one for one from `base`.
    let mut done = 0;
    let mut i = 0;
    let emit = |out: &mut Vec<Tok>, done: &mut usize, from: usize, to: usize, text: String| {
        out.extend(toks[*done..from].iter().cloned());
        let mut t = Doc::merge(&toks, from, to + 1 - from, text, Punctuation);
        t.flags |= NOCAP;
        out.push(t);
        *done = to + 1;
    };
    while i < toks.len() {
        let w = toks[i].low.as_str();
        let found: Option<(usize, usize, String)> = match w {
            "dot" => spoken_host(v, i, done),
            // "at sign john"
            "at" if v.run(i, 3) && v.w(i + 1) == "sign" && !stop(v.w(i + 2)) && v.w(i + 3) != "dot" => piece(&toks[i + 2]).map(|_| (i, i + 2, format!("@{}", toks[i + 2].text))),
            // "john.smith at gmail.com", where the recogniser wrote the dots itself.
            "at" | "@" if i > done && v.run(i - 1, 3) => {
                let h = &toks[i + 1];
                let (name, end) = h.low.rsplit_once('.').unwrap_or(("", ""));
                if !name.is_empty() && tld(end) && !h.has(LOCK) {
                    local(v, i, done, mail_host(&h.low)).filter(|(from, _, strong)| *strong || mail_host(&h.low) || mail_talk(v, *from) || w == "@").map(|(from, l, _)| (from, i + 1, format!("{l}@{}", h.low)))
                } else {
                    None
                }
            }
            "hashtag" if v.run(i, 2) && !det(v.back(i, 1)) && !stop(v.w(i + 1)) && !matches!(v.back(i, 1), "use" | "using" | "with" | "of") => piece(&toks[i + 1]).map(|_| (i, i + 1, format!("#{}", toks[i + 1].text))),
            _ => None,
        };
        if let Some((from, to, text)) = found.filter(|f| f.0 >= done) {
            emit(&mut out, &mut done, from, to, text);
            i = to + 1;
        } else {
            i += 1;
        }
    }
    out.extend(toks[done..].iter().cloned());
    doc.toks = out;
}

fn spoken_host(v: View, d: usize, floor: usize) -> Option<(usize, usize, String)> {
    // ".NET" and friends: "a dot net developer"
    if d >= 1 && v.w(d + 1) == "net" && v.flows(d) && stop(v.w(d - 1)) && d > floor {
        return Some((d, d + 1, ".NET".to_string()));
    }
    // Hidden files: "the dot env file"
    if v.w(d + 1) == "env" && v.flows(d) && (d == 0 || stop(v.w(d - 1))) {
        return Some((d, d + 1, ".env".to_string()));
    }
    let h = host(v, d, floor)?;
    if h.ext {
        return Some((h.from, h.to, h.text));
    }
    // An address with a person in front of it?
    if h.from > floor + 1 {
        let (at, sign) = match (v.w(h.from - 1), v.back(h.from, 2)) {
            ("at", _) | ("@", _) => (h.from - 1, false),
            ("sign", "at") => (h.from - 2, true),
            _ => (0, false),
        };
        if at > floor && v.run(at - 1, h.from - at + 2) {
            let mail = mail_host(&h.text);
            if let Some((from, l, strong)) = local(v, at, floor, mail || mail_talk(v, at)) {
                let role = matches!(l.as_str(), "info" | "support" | "hello" | "contact" | "sales" | "admin" | "team" | "jobs" | "careers" | "help" | "billing" | "press" | "office" | "legal" | "finance" | "hr" | "accounts" | "security" | "feedback" | "orders" | "bookings" | "marketing" | "service" | "enquiries" | "inquiries" | "media" | "partners");
                let person = proper(&l).is_some() || matches!(v.back(from, 1), "contact" | "cc" | "message" | "ping" | "write" | "bcc")
                    || v.back(from, 1) == "to" && (2..=6).any(|k| matches!(v.back(from, k), "send" | "sent" | "forward" | "reply" | "write" | "copy"));
                if strong || mail || sign || role || mail_talk(v, from) || person {
                    return Some((from, h.to, format!("{l}@{}", h.text)));
                }
            }
        }
    }
    let mut text = h.text;
    let mut from = h.from;
    // "https colon slash slash"
    if from >= floor + 4 && v.w(from - 1) == "slash" && v.w(from - 2) == "slash" && v.w(from - 3) == "colon" {
        if matches!(v.w(from - 4), "https" | "http") {
            text = format!("{}://{text}", v.w(from - 4));
            from -= 4;
        } else if from >= floor + 8 && v.is(from - 8, &["h", "t", "t", "p"]) && v.w(from - 4) == "s" {
            text = format!("https://{text}");
            from -= 8;
        }
    }
    let to = path(v, h.to, &mut text);
    Some((from, to, text))
}
