//! Which language a meeting was in, and the words that matter to the checks.
//! Languages without a list get the checks that need none.

use crate::turns::Turn;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    English,
    German,
    French,
    Spanish,
    Other,
}

/// All lists are lower case, without marks except the apostrophe.
#[derive(Debug, Default)]
pub struct Cues {
    /// Too common to show that two texts are about the same thing.
    pub common: &'static [&'static str],
    /// Somebody settles something, or goes along with it.
    pub settle: &'static [&'static str],
    /// Somebody takes a task or hands it out.
    pub task: &'static [&'static str],
    /// "I", to tell who took it.
    pub i: &'static [&'static str],
    pub maybe: &'static [&'static str],
    pub put_off: &'static [&'static str],
    pub joke: &'static [&'static str],
    pub done: &'static [&'static str],
    /// Something is not known yet.
    pub open: &'static [&'static str],
    /// What people do during the meeting itself.
    pub now: &'static [&'static str],
    /// Days and months. Wrong ones do harm.
    pub dates: &'static [&'static str],
}

static ENGLISH: Cues = Cues {
    common: &[
        "the", "and", "for", "with", "that", "this", "are", "was", "were", "will", "have", "has", "had", "you", "them", "they",
        "their", "our", "your", "his", "her", "its", "not", "but", "from", "about", "into", "than", "then", "there", "which", "who",
        "what", "when", "where", "how", "should", "would", "could", "can", "may", "must", "does", "did", "new", "more", "only",
        "also", "until", "before", "after", "during", "out", "over", "one", "per", "each", "use", "used", "using", "make", "made",
        "need", "needs", "team", "group", "decision", "decided", "agreed", "meeting", "whether", "some", "any", "all", "just", "been",
    ],
    settle: &[
        "let's", "then we", "then no", "so we", "we'll", "we will", "we're going to", "we are going to", "we're going with", "we go with",
        "go with", "going with", "agreed", "we agree", "decided", "decide", "it is", "settled", "stick with", "stay with", "works for me",
        "fine by me", "i can live with that", "deal", "we launch", "we start", "we stop", "we keep", "we drop", "we take", "we move", "we need to focus",
        "we have to", "we must", "we don't want", "final",
    ],
    task: &[
        "i'll", "i will", "i'm going to", "i am going to", "i'm gonna", "let me", "i can", "can you", "could you", "would you", "will you",
        "you'll", "you will", "you need to", "you have to", "someone has to", "somebody has to", "someone needs to", "somebody needs to",
        "someone should", "somebody should", "has to be done", "needs to be done", "we'll have to", "email me", "send me", "please",
    ],
    i: &["i'll", "i will", "i'm going to", "i am going to", "i'm gonna", "let me", "i can"],
    maybe: &[
        "maybe", "perhaps", "might", "possibly", "if i have time", "if we have time", "can't promise", "not sure", "just a thought",
        "just an idea", "could maybe", "i wonder", "what if",
    ],
    put_off: &[
        "later", "next time", "another time", "some time", "leave that open", "leave it open", "leave this open", "postpone",
        "postponed", "put off", "figure that out", "decide that later", "come back to that", "come back to it", "not now",
    ],
    joke: &["kidding", "joking", "just a joke", "only a joke"],
    done: &["already", "yesterday", "last week", "i've sent", "i have sent", "is done", "was done"],
    open: &[
        "don't know", "do not know", "no idea", "not sure", "find out", "leave that", "leave it", "later", "next time", "question",
        "depends", "unclear", "wonder", "think about", "look into", "still have to", "still need to", "what about", "whether",
    ],
    now: &[
        "supposed to", "you will get", "you'll get", "you will have", "you'll have", "you'll see", "you will see", "introduce", "can you hear", "can you see",
        "next slide", "let me see", "let me think", "say something", "can i just", "talk about", "go over", "show you", "start with", "walk you through", "share my screen", "begin with", "tell you about",
    ],
    dates: &[
        "monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday", "january", "february", "march", "april", "june",
        "july", "august", "september", "october", "november", "december", "tomorrow", "today", "tonight",
    ],
};

static GERMAN: Cues = Cues {
    common: &[
        "der", "die", "das", "den", "dem", "des", "und", "oder", "für", "mit", "von", "vom", "bei", "beim", "auf", "aus", "ist", "sind",
        "war", "wird", "werden", "wir", "ich", "sie", "ihr", "nicht", "ein", "eine", "einen", "einer", "einem", "noch", "auch", "aber",
        "dann", "dass", "wie", "was", "wer", "ob", "soll", "sollen", "hat", "haben", "zum", "zur", "you", "them",
    ],
    settle: &[
        "dann", "also", "nehmen wir", "machen wir", "wir nehmen", "wir machen", "wir kaufen", "lass uns", "lassen wir", "wir bleiben", "bleiben wir",
        "einverstanden", "abgemacht", "beschlossen", "einigen", "okay", "passt", "sehe ich auch so", "ist gut",
    ],
    task: &[
        "ich", "kannst du", "könntest du", "können sie", "könnten sie", "du musst", "jemand muss", "muss", "müssen", "bitte", "wir müssen",
    ],
    i: &["ich"],
    maybe: &["vielleicht", "eventuell", "wenn ich zeit habe", "nicht versprechen", "nicht sicher", "nur eine idee", "könnte man"],
    put_off: &["später", "nächstes mal", "ein andermal", "offen lassen", "lassen wir offen", "verschieben"],
    joke: &["spaß", "scherz", "witz"],
    done: &["schon gemacht", "schon erledigt", "bereits", "gestern", "letzte woche"],
    open: &[
        "weiß nicht", "keine ahnung", "nicht sicher", "klären", "herausfinden", "später", "nächstes mal", "frage", "kommt darauf an", "ob",
        "offen",
    ],
    now: &["fangen wir", "ich zeige", "ich fange an"],
    dates: &[
        "montag", "dienstag", "mittwoch", "donnerstag", "freitag", "samstag", "sonntag", "januar", "februar", "märz", "april", "juni",
        "juli", "august", "september", "oktober", "november", "dezember", "morgen", "heute",
    ],
};

static FRENCH: Cues = Cues {
    common: &[
        "les", "des", "une", "pour", "avec", "que", "qui", "est", "sont", "dans", "sur", "pas", "nous", "vous", "ils", "elle", "aux", "par",
        "plus", "mais", "donc", "son", "ses", "leur", "cette", "you", "them",
    ],
    settle: &[
        "donc", "alors", "on fait", "on va", "on prend", "on garde", "on reste", "d'accord", "c'est décidé", "on est d'accord", "allons", "nous allons", "ça me va",
    ],
    task: &[
        "je vais", "je m'en", "je m'occupe", "j'", "je", "tu peux", "peux tu", "pouvez vous", "vous pouvez", "il faut", "quelqu'un doit",
        "on va", "s'il te plaît", "s'il vous plaît",
    ],
    i: &["je vais", "je m'en", "je m'occupe", "je"],
    maybe: &["peut être", "si j'ai le temps", "pas sûr", "pas sûre", "juste une idée", "on pourrait"],
    put_off: &["plus tard", "la prochaine fois", "une autre fois", "on verra", "reporter"],
    joke: &["je plaisante", "je rigole", "c'est une blague"],
    done: &["déjà", "hier", "la semaine dernière"],
    open: &["je ne sais pas", "sais pas", "aucune idée", "pas sûr", "plus tard", "prochaine fois", "question", "ça dépend", "est ce que", "on verra"],
    now: &["je vous montre", "on commence"],
    dates: &[
        "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche", "janvier", "février", "mars", "avril", "juin", "juillet",
        "août", "septembre", "octobre", "novembre", "décembre", "demain",
    ],
};

static SPANISH: Cues = Cues {
    common: &[
        "los", "las", "una", "del", "para", "con", "que", "por", "son", "está", "están", "pero", "como", "más", "nos", "ellos", "ella", "sus",
        "esta", "este", "esto", "you", "them",
    ],
    settle: &[
        "entonces", "vamos", "de acuerdo", "quedamos", "decidido", "nos quedamos", "lo hacemos", "hacemos", "vale", "me parece bien", "adelante",
    ],
    task: &["voy a", "yo", "me encargo", "puedes", "podrías", "puede", "hay que", "alguien tiene que", "tienes que", "vamos a", "por favor", "mando", "llamo", "envío"],
    i: &["voy a", "yo", "me encargo"],
    maybe: &["quizás", "quizá", "tal vez", "a lo mejor", "si tengo tiempo", "no estoy seguro", "no estoy segura", "podríamos"],
    put_off: &["más tarde", "la próxima vez", "otro día", "ya veremos", "dejar abierto"],
    joke: &["es broma", "era broma", "bromeo"],
    done: &["ya está hecho", "ayer", "la semana pasada", "ya lo"],
    open: &["no sé", "no lo sé", "ni idea", "no estoy", "más tarde", "próxima vez", "pregunta", "depende", "ya veremos"],
    now: &["os enseño", "empezamos"],
    dates: &[
        "lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo", "enero", "febrero", "marzo", "abril", "junio", "julio",
        "agosto", "septiembre", "octubre", "noviembre", "diciembre", "mañana",
    ],
};

static OTHER: Cues = Cues {
    common: &["you", "them"],
    settle: &[],
    task: &[],
    i: &[],
    maybe: &[],
    put_off: &[],
    joke: &[],
    done: &[],
    open: &[],
    now: &[],
    dates: &[],
};

impl Lang {
    pub fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::German => "German",
            Self::French => "French",
            Self::Spanish => "Spanish",
            Self::Other => "the language of the transcript",
        }
    }

    pub fn cues(self) -> &'static Cues {
        match self {
            Self::English => &ENGLISH,
            Self::German => &GERMAN,
            Self::French => &FRENCH,
            Self::Spanish => &SPANISH,
            Self::Other => &OTHER,
        }
    }
}

const MARKERS: &[(Lang, &[&str])] = &[
    (Lang::English, &["the", "and", "you", "that", "was", "for", "with", "have", "this", "we", "it", "is"]),
    (Lang::German, &["der", "die", "das", "und", "ich", "nicht", "ist", "wir", "ein", "mit", "auch", "es"]),
    (Lang::French, &["le", "la", "les", "et", "je", "pas", "est", "nous", "une", "des", "on", "c'est"]),
    (Lang::Spanish, &["el", "los", "que", "y", "no", "una", "por", "con", "es", "las", "lo", "para"]),
    // Only so that they are not taken for one of the above.
    (Lang::Other, &["il", "di", "che", "non", "è", "per", "un", "una", "sono", "ma", "si", "la"]),
    (Lang::Other, &["o", "que", "não", "uma", "é", "para", "um", "os", "com", "do", "eu", "e"]),
    (Lang::Other, &["de", "het", "een", "en", "ik", "niet", "dat", "is", "we", "van", "je", "ook"]),
    (Lang::Other, &["och", "det", "att", "jag", "är", "inte", "en", "som", "på", "vi", "har", "med"]),
    (Lang::Other, &["og", "det", "at", "jeg", "er", "ikke", "en", "som", "på", "vi", "har", "med"]),
    (Lang::Other, &["nie", "się", "to", "na", "jest", "że", "w", "i", "z", "co", "tak", "ja"]),
];

/// The language most of the meeting was in.
pub fn of(turns: &[Turn]) -> Lang {
    let (mut all, mut hits) = (0usize, [0usize; MARKERS.len()]);
    for w in turns.iter().flat_map(|t| t.text.split_whitespace()) {
        let w = w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
        all += 1;
        for (i, (_, list)) in MARKERS.iter().enumerate() {
            hits[i] += usize::from(list.contains(&w.as_str()));
        }
    }
    let best = (0..MARKERS.len()).max_by_key(|i| hits[*i]).unwrap_or(0);
    // Every one of these languages spends more than a tenth of its words on its list.
    if hits[best] * 12 > all { MARKERS[best].0 } else { Lang::Other }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{turns, Line, Side};

    #[test]
    fn tells_languages_apart() {
        for (text, lang) in [
            ("So we move the launch to the seventeenth and that is it, you can tell the press", Lang::English),
            ("Dann nehmen wir den neunzehnten Juli und ich frage noch nach, was das mit Zelt kostet", Lang::German),
            ("Je pense que la réunion est une bonne idée et on va la faire avec les autres", Lang::French),
            ("Creo que la reunión es el martes y los demás no lo saben, yo voy a llamar por la tarde", Lang::Spanish),
            ("Penso che la riunione non è per domani, sono di Milano e il treno è in ritardo", Lang::Other),
            ("Eu acho que não é uma boa ideia, o preço é muito alto para um ano e os clientes", Lang::Other),
            ("Ik denk dat we het niet doen, de prijs van een jaar is ook te hoog", Lang::Other),
            ("Я думаю, что мы не будем этого делать в этом году", Lang::Other),
            ("来週の会議は火曜日にします", Lang::Other),
        ] {
            let line = Line { n: 1, side: Side::You, start_ms: 0, end_ms: 1, text: text.into() };
            assert_eq!(of(&turns::join(&[line])), lang, "{text}");
        }
    }
}
