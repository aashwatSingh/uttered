//! Telling English from other languages, so that English rules never touch anything else.
//! "um" is "a" in Portuguese and "at" in German; "er" is "he". Those must survive.

use crate::token::Tok;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    De,
    Fr,
    Es,
    It,
    Pt,
    Nl,
    /// Swedish, Danish, Norwegian.
    Nordic,
    Slavic,
    Ja,
    Zh,
    Ko,
    Tr,
    Other,
}

fn from_tag(tag: &str) -> Option<Lang> {
    let main = tag.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
    Some(match main.as_str() {
        "" | "auto" | "und" | "mul" => return None,
        "en" => Lang::En,
        "de" => Lang::De,
        "fr" => Lang::Fr,
        "es" => Lang::Es,
        "it" => Lang::It,
        "pt" => Lang::Pt,
        "nl" => Lang::Nl,
        "sv" | "da" | "no" | "nb" | "nn" => Lang::Nordic,
        "pl" | "cs" | "sk" | "ru" | "uk" | "bg" | "hr" | "sr" | "sl" => Lang::Slavic,
        "ja" => Lang::Ja,
        "zh" | "yue" => Lang::Zh,
        "ko" => Lang::Ko,
        "tr" | "az" => Lang::Tr,
        _ => Lang::Other,
    })
}

const EN: u16 = 1;
const DE: u16 = 1 << 1;
const FR: u16 = 1 << 2;
const ES: u16 = 1 << 3;
const IT: u16 = 1 << 4;
const PT: u16 = 1 << 5;
const NL: u16 = 1 << 6;
const NO: u16 = 1 << 7;
const SL: u16 = 1 << 8;
const TR: u16 = 1 << 9;
const FI: u16 = 1 << 10;

/// The languages in which this is a very common word. Words shared by two languages vote for
/// both, so they cancel out.
fn votes(w: &str) -> u16 {
    let mut v = 0;
    let mut add = |hit: bool, l: u16| {
        if hit {
            v |= l;
        }
    };
    add(
        matches!(
            w,
            "the" | "and" | "of" | "to" | "is" | "in" | "it" | "you" | "that" | "was" | "for" | "on" | "are" | "with" | "as" | "i" | "his" | "they" | "be" | "at" | "one" | "have"
                | "this" | "from" | "or" | "had" | "by" | "but" | "what" | "some" | "we" | "can" | "out" | "other" | "were" | "all" | "there" | "when" | "up" | "your" | "how" | "said"
                | "an" | "each" | "she" | "which" | "do" | "their" | "if" | "will" | "about" | "many" | "then" | "them" | "would" | "like" | "so" | "these" | "her" | "him" | "has"
                | "my" | "i'm" | "it's" | "don't" | "me" | "not" | "just" | "know" | "please" | "let's" | "want" | "need" | "yes" | "hello" | "thanks" | "actually" | "could" | "should"
                | "a" | "no" | "he" | "am" | "hey" | "okay" | "ok" | "our" | "us" | "go" | "going" | "that's" | "can't" | "i'll" | "got" | "get" | "see" | "new" | "really" | "think" | "yeah" | "dot" | "com" | "slash" | "comma" | "period" | "well" | "right" | "good" | "time" | "more" | "been" | "because" | "make" | "uh" | "umm" | "uhh" | "erm" | "where" | "who" | "why" | "let" | "there's" | "didn't" | "doesn't" | "send" | "call" | "here" | "now" | "today" | "tomorrow" | "after" | "before" | "over" | "very" | "much" | "into" | "than" | "its" | "did" | "does" | "i've" | "i'd" | "we're" | "you're" | "they're"
        ),
        EN,
    );
    add(
        matches!(
            w,
            "der" | "die" | "das" | "und" | "ist" | "nicht" | "ich" | "du" | "er" | "sie" | "wir" | "ihr" | "es" | "ein" | "eine" | "einen" | "einem" | "einer" | "zu" | "den" | "dem"
                | "des" | "mit" | "auf" | "für" | "von" | "im" | "um" | "an" | "auch" | "aber" | "wie" | "was" | "wenn" | "so" | "noch" | "nur" | "uhr" | "bitte" | "danke" | "haben"
                | "habe" | "hat" | "sind" | "bin" | "war" | "kann" | "wird" | "heute" | "morgen" | "drei" | "zwei" | "zum" | "zur" | "bei" | "nach" | "aus" | "dass" | "ja" | "nein" | "treffen"
                | "will" | "in" | "am" | "mein" | "meine" | "uns" | "euch" | "mir" | "dir" | "dich" | "mich" | "sich" | "oder" | "über" | "geht" | "gut" | "guten" | "tag"
        ),
        DE,
    );
    add(
        matches!(
            w,
            "le" | "la" | "les" | "un" | "une" | "des" | "du" | "de" | "et" | "est" | "je" | "tu" | "il" | "elle" | "nous" | "vous" | "ils" | "elles" | "ne" | "pas" | "que" | "qui"
                | "dans" | "pour" | "sur" | "avec" | "ce" | "cette" | "au" | "aux" | "en" | "mais" | "ou" | "où" | "oui" | "non" | "bonjour" | "merci" | "suis" | "c'est" | "j'ai"
                | "très" | "bien" | "plus" | "tout" | "faire" | "être" | "avoir" | "à" | "son" | "sa" | "ses" | "mon" | "ma" | "mes" | "sont" | "on" | "se" | "me" | "si" | "y" | "demain"
                | "voudrais" | "peut" | "fait" | "comme"
        ),
        FR,
    );
    add(
        matches!(
            w,
            "el" | "la" | "los" | "las" | "un" | "una" | "de" | "del" | "y" | "que" | "es" | "en" | "no" | "por" | "para" | "con" | "su" | "sus" | "se" | "lo" | "como" | "más" | "pero"
                | "yo" | "tú" | "él" | "ella" | "nosotros" | "está" | "esta" | "este" | "eso" | "muy" | "sí" | "hola" | "gracias" | "mañana" | "hoy" | "qué" | "cómo" | "tengo" | "quiero"
                | "me" | "mi" | "te" | "le" | "al" | "si" | "ya" | "favor" | "son" | "soy" | "hay" | "todo" | "cuando" | "bueno" | "vamos" | "tres" | "dos" | "uno" | "a" | "o"
        ),
        ES,
    );
    add(
        matches!(
            w,
            "il" | "lo" | "la" | "gli" | "le" | "un" | "una" | "uno" | "di" | "del" | "della" | "che" | "è" | "e" | "non" | "per" | "con" | "sono" | "io" | "tu" | "lui" | "lei" | "noi"
                | "voi" | "ma" | "come" | "anche" | "questo" | "questa" | "ciao" | "grazie" | "si" | "sì" | "mi" | "ti" | "ci" | "da" | "nel" | "alla" | "al" | "ho" | "hai" | "ha" | "molto"
                | "bene" | "domani" | "oggi" | "a" | "o" | "se" | "più" | "perché" | "buongiorno"
        ),
        IT,
    );
    add(
        matches!(
            w,
            "o" | "a" | "os" | "as" | "um" | "uma" | "de" | "do" | "da" | "dos" | "das" | "e" | "que" | "não" | "em" | "no" | "na" | "por" | "para" | "com" | "se" | "eu" | "tu" | "ele" | "ela"
                | "você" | "nós" | "mais" | "mas" | "como" | "muito" | "sim" | "obrigado" | "obrigada" | "olá" | "é" | "está" | "isso" | "esta" | "este" | "meu" | "minha" | "bom" | "dia" | "hoje"
                | "amanhã" | "tenho" | "quero" | "favor" | "foi" | "ser" | "ao" | "são" | "preciso" | "momento"
        ),
        PT,
    );
    add(
        matches!(
            w,
            "de" | "het" | "een" | "en" | "van" | "is" | "dat" | "niet" | "ik" | "je" | "jij" | "hij" | "zij" | "wij" | "we" | "op" | "te" | "met" | "voor" | "zijn" | "was" | "er" | "maar" | "om"
                | "ook" | "als" | "dan" | "naar" | "bij" | "nog" | "wel" | "geen" | "ja" | "nee" | "heb" | "heeft" | "kan" | "in" | "aan" | "dit" | "deze" | "mijn" | "wat" | "hoe" | "bedankt" | "goed"
                | "morgen" | "vandaag" | "hebben" | "uur"
        ),
        NL,
    );
    add(
        matches!(
            w,
            "och" | "og" | "det" | "är" | "er" | "en" | "ett" | "et" | "på" | "jag" | "jeg" | "inte" | "ikke" | "som" | "att" | "at" | "med" | "för" | "for" | "till" | "til" | "av" | "af" | "vi" | "du"
                | "han" | "hon" | "hun" | "den" | "de" | "har" | "kan" | "om" | "men" | "så" | "tack" | "tak" | "hej" | "hei" | "god" | "ska" | "skal" | "var" | "mig" | "meg" | "i" | "imorgen" | "klockan"
        ),
        NO,
    );
    add(
        matches!(
            w,
            "nie" | "się" | "jest" | "na" | "do" | "że" | "z" | "w" | "i" | "to" | "co" | "jak" | "tak" | "ale" | "dla" | "od" | "po" | "je" | "se" | "že" | "si" | "ne" | "ano" | "jsem" | "jestem" | "mam"
                | "dzień" | "dobry" | "dziękuję" | "proszę" | "děkuji" | "dobrý" | "sam" | "za" | "u" | "su" | "bardzo" | "jutro"
        ),
        SL,
    );
    add(
        matches!(
            w,
            "ve" | "bir" | "bu" | "da" | "de" | "için" | "çok" | "ile" | "ne" | "var" | "yok" | "ben" | "sen" | "değil" | "evet" | "hayır" | "merhaba" | "teşekkürler" | "nasıl" | "iyi" | "gün" | "ama" | "mi"
        ),
        TR,
    );
    add(
        matches!(
            w,
            "ja" | "on" | "ei" | "se" | "hän" | "että" | "olen" | "minä" | "sinä" | "mutta" | "kun" | "niin" | "kuin" | "kiitos" | "hei" | "huomenta" | "nem" | "és" | "egy" | "az" | "hogy" | "van" | "igen"
                | "köszönöm" | "nu" | "și" | "este" | "sunt" | "pentru" | "cu" | "mulțumesc" | "bună" | "yra" | "ir" | "ar" | "un" | "ma" | "tere" | "kas" | "aitäh"
        ),
        FI,
    );
    v
}

const LATIN: [(u16, Lang); 10] = [
    (DE, Lang::De),
    (FR, Lang::Fr),
    (ES, Lang::Es),
    (IT, Lang::It),
    (PT, Lang::Pt),
    (NL, Lang::Nl),
    (NO, Lang::Nordic),
    (SL, Lang::Slavic),
    (TR, Lang::Tr),
    (FI, Lang::Other),
];

/// The language to use, from the setting or, when that is "auto", from the words.
pub fn detect(tag: &str, toks: &[Tok]) -> Lang {
    if let Some(l) = from_tag(tag) {
        return l;
    }
    // "um, uh" and nothing else.
    if !toks.is_empty() && toks.iter().take(50).all(|t| is_hesitation(Lang::En, &t.low)) {
        return Lang::En;
    }
    let mut en = 0i32;
    let mut foreign = 0i32;
    let mut tally = [0i32; 10];
    let (mut kana, mut han, mut hangul, mut cyrillic, mut other) = (0, 0, 0, 0, 0);
    let mut chars = 0usize;
    let mut seen = std::collections::HashSet::new();
    for t in toks.iter().take(500) {
        if !seen.insert(t.low.as_str()) {
            continue;
        }
        // One letter proves little: "w" is a Polish word and also half of "www".
        let weight = if t.low.len() == 1 && t.low != "i" { 1 } else { 3 };
        // Hesitations are what we are trying to decide about, so they do not get a vote for English.
        let v = votes(&t.low);
        if v & EN != 0 {
            en += weight;
        } else if v == 0 && t.low.is_ascii() && crate::lexicon::common(&t.low) {
            en += 1;
        }
        for (k, (bit, _)) in LATIN.iter().enumerate() {
            if v & bit != 0 {
                tally[k] += weight;
            }
        }
        if v & EN == 0 && !t.low.is_ascii() && t.low.chars().any(|c| matches!(c, '\u{c0}'..='\u{24f}')) && !crate::lexicon::common(&t.low) {
            foreign += 2;
        }
        for c in t.low.chars() {
            chars += 1;
            if chars > 4000 {
                break;
            }
            match c {
                '\u{3040}'..='\u{30ff}' => kana += 1,
                '\u{3400}'..='\u{9fff}' | '\u{20000}'..='\u{2fa1f}' => han += 1,
                '\u{ac00}'..='\u{d7af}' | '\u{1100}'..='\u{11ff}' => hangul += 1,
                '\u{400}'..='\u{52f}' => cyrillic += 1,
                '\u{250}'..='\u{1fff}' if c.is_alphabetic() => other += 1,
                _ => {}
            }
        }
    }
    let script = kana + han + hangul + cyrillic + other;
    if script > 0 && script * 2 > en {
        return if kana > 0 {
            Lang::Ja
        } else if hangul > 0 {
            Lang::Ko
        } else if han > 0 {
            Lang::Zh
        } else if cyrillic > 0 {
            Lang::Slavic
        } else {
            Lang::Other
        };
    }
    let (best, score) = tally.iter().enumerate().fold((0, 0), |b, (k, &n)| if n > b.1 { (k, n) } else { b });
    if en >= score + foreign && (en > 0 || score + foreign == 0) {
        Lang::En
    } else if score > 0 {
        LATIN[best].1
    } else {
        Lang::Other
    }
}

/// Hesitation sounds that are nothing but hesitation in that language.
pub fn is_hesitation(l: Lang, w: &str) -> bool {
    let sound = |first: char, rest: char, min: usize| {
        // first+ rest{min,}
        let t = w.trim_start_matches(first);
        t.len() < w.len() && t.chars().count() >= min && t.chars().all(|c| c == rest)
    };
    if w.len() > 24 {
        return false;
    }
    let hm = sound('h', 'm', 1);
    match l {
        Lang::En => hm || sound('u', 'm', 1) || sound('u', 'h', 1) || matches!(w, "uhm" | "uhmm" | "erm" | "ermm" | "er" | "err" | "errr" | "mmm" | "mmmm" | "ehm"),
        Lang::De => hm || matches!(w, "äh" | "ähm" | "öh" | "öhm" | "ähh" | "ähmm" | "uhm" | "ehm" | "hmm"),
        Lang::Fr => hm || matches!(w, "euh" | "euhh" | "heu" | "euhm" | "hum" | "uhm"),
        Lang::Es => hm || matches!(w, "ehm" | "emm" | "uhm" | "mmm"),
        Lang::It => hm || matches!(w, "ehm" | "uhm" | "ehmm" | "mmm"),
        Lang::Pt => hm || matches!(w, "ahn" | "hã" | "uhm" | "ehm" | "mmm"),
        Lang::Nl => hm || matches!(w, "uh" | "uhm" | "ehm" | "eh" | "uhh"),
        Lang::Nordic => hm || matches!(w, "öh" | "öhm" | "øh" | "øhm" | "ehm" | "eh" | "uhm"),
        Lang::Slavic => hm || matches!(w, "yyy" | "eee" | "yyyy" | "eeee" | "ээ" | "эээ" | "эм" | "эмм" | "ммм"),
        // Only when a pause follows; the caller checks.
        Lang::Ja => matches!(w, "えーと" | "えっと" | "ええと" | "えー" | "あのー" | "うーん" | "んー"),
        Lang::Zh => matches!(w, "嗯" | "呃" | "额" | "嗯嗯"),
        Lang::Ko => matches!(w, "음" | "어" | "으음"),
        Lang::Tr | Lang::Other => hm,
    }
}

pub fn needs_pause(l: Lang) -> bool {
    matches!(l, Lang::Ja | Lang::Zh | Lang::Ko)
}
