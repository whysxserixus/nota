//! Відповідник для «Слухати разом». Тут, на відміну від імпорту, помилка нічого не псує в акаунті, тож досить дуже
//! схожого запису: поріг нижчий, назви в різних абетках порівнюються за звучанням, інша версія – останній вихід.
//! Явно іншу пісню, караоке, кавер чи запис помітно іншої довжини не беремо ніколи, хоч би як збіглася назва.

use super::matching::{alike, words, NOISE, VERSIONS};
use super::Song;
use crate::playback::Track;

/// Від скількох балів (назва й артист) пісня та сама.
const SAME: f64 = 0.80;
/// До скількох секунд різниці це той самий запис.
const SAME_LENGTH: f64 = 7.0;
/// Далі за це – вже інший запис: «São Paulo» буває на 2:28 і на 5:02.
const CLOSE_LENGTH: f64 = 20.0;
/// У відео бувають вступ і розмови: майже та сама довжина ще не означає, що музика збігається.
const VIDEO_LENGTH: f64 = 3.0;
/// Чуже виконання: його не беремо, хіба сам хост слухає саме таке.
const FOREIGN: [&str; 2] = ["karaoke", "cover"];
/// Мова виконання: «(Spanish Version)» – інший запис, хоч і того самого артиста.
const LANGUAGES: [(&str, &str); 26] = [
    ("english", "en"), ("англійською", "en"), ("spanish", "es"), ("español", "es"), ("espanol", "es"), ("spanglish", "es"), ("french", "fr"), ("français", "fr"), ("francais", "fr"),
    ("german", "de"), ("deutsch", "de"), ("italian", "it"), ("italiano", "it"), ("portuguese", "pt"), ("português", "pt"), ("japanese", "ja"), ("korean", "ko"), ("chinese", "zh"),
    ("mandarin", "zh"), ("polish", "pl"), ("russian", "ru"), ("русская", "ru"), ("російською", "ru"), ("ukrainian", "uk"), ("українська", "uk"), ("українською", "uk"),
];
const VERSION_WORDS: [&str; 7] = ["version", "ver", "versión", "versao", "версія", "версия", "vers"];
/// Слова, які бувають і в звичайній назві: версію означають, лише коли ними уточнення закінчується або поряд є інша ознака.
const COMMON: [&str; 9] = ["piano", "club", "session", "sessions", "speed", "recorded", "vip", "dub", "cover"];
const GUESTS: [&str; 6] = ["feat", "ft", "featuring", "with", "за", "при"];
/// «за участю виконавців X і Y» – так гостей підписує YouTube Music українською й російською.
const GUEST_FILLER: [&str; 11] = ["участю", "участии", "участием", "виконавців", "виконавця", "виконавиці", "виконавиць", "исполнителей", "исполнителя", "исполнительницы", "артистів"];
/// Що пишуть біля «mix», не маючи на увазі реміксера.
const PLAIN_MIX: [&str; 17] = ["new", "the", "single", "lp", "ep", "main", "full", "final", "long", "short", "inch", "length", "us", "uk", "digital", "vocal", "master"];
/// Такі назви має багато різних треків навіть того самого артиста.
const GENERIC: [&str; 14] = ["intro", "outro", "interlude", "prelude", "skit", "untitled", "intermission", "overture", "epilogue", "prologue", "інтро", "вступ", "интро", "вступление"];

/// Наскільки знайдене годиться; менше – краще.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Fit {
    Same,
    /// Та сама пісня, але довжина чи гості трохи інші.
    Close,
    /// Концерт, ремікс чи інша версія того самого артиста: лише коли самої пісні нема.
    Other,
}

#[derive(Clone, Debug)]
pub(crate) struct Found {
    pub track: Track,
    /// Певний збіг: інакше гостеві кажемо, що версія лише схожа.
    pub sure: bool,
    pub(super) fit: Fit,
    points: f64,
}

/// Чому кандидат не підійшов.
#[derive(Debug, PartialEq)]
pub(super) enum Miss {
    /// Довжини хоста й кандидата в секундах: назва й артист збіглися.
    Length(f64, f64),
    Other(String),
}

impl std::fmt::Display for Miss {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let clock = |s: f64| format!("{}:{:02}", s.round() as u64 / 60, s.round() as u64 % 60);
        match self {
            Self::Length(host, ours) => write!(f, "інша довжина: у хоста {}, тут {}", clock(*host), clock(*ours)),
            Self::Other(why) => f.write_str(why),
        }
    }
}

impl From<String> for Miss {
    fn from(why: String) -> Self {
        Self::Other(why)
    }
}

fn cyrillic(text: &str) -> bool {
    text.chars().any(|c| matches!(c, '\u{400}'..='\u{4ff}'))
}

/// Приблизне звучання латинкою, однакове для різних способів запису: «Ельзи», «Elzy» → `elzi`. `soft` – українське «г».
fn sound(text: &str, soft: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            'а' => out.push('a'), 'б' => out.push('b'), 'в' => out.push('v'), 'г' => out.push(if soft { 'h' } else { 'g' }), 'ґ' => out.push('g'), 'д' => out.push('d'),
            'е' | 'э' | 'ё' => out.push('e'), 'є' => out.push_str("ie"), 'ж' => out.push_str("zh"), 'з' => out.push('z'), 'и' | 'і' | 'ї' | 'й' | 'ы' => out.push('i'),
            'к' => out.push('k'), 'л' => out.push('l'), 'м' => out.push('m'), 'н' => out.push('n'), 'о' => out.push('o'), 'п' => out.push('p'), 'р' => out.push('r'),
            'с' => out.push('s'), 'т' => out.push('t'), 'у' => out.push('u'), 'ф' => out.push('f'), 'х' => out.push('h'), 'ц' => out.push_str("ts"), 'ч' => out.push_str("ch"),
            'ш' | 'щ' => out.push_str("sh"), 'ю' => out.push_str("iu"), 'я' => out.push_str("ia"), 'ь' | 'ъ' => {}
            c => out.push(c),
        }
    }
    for (from, to) in [("shch", "sh"), ("sch", "sh"), ("ch", "4"), ("c", "k"), ("4", "ch"), ("kh", "h"), ("tz", "ts"), ("kk", "k"), ("ph", "f"), ("oo", "u"), ("ou", "u"), ("x", "ks"), ("w", "v"), ("y", "i"), ("j", "i"), ("iie", "ie"), ("ii", "i"), ("ie", "e")] {
        out = out.replace(from, to);
    }
    let mut last = ' ';
    out.retain(|c| std::mem::replace(&mut last, c) != c);
    out
}

/// Схожість назв чи імен (уже зведених `words`), байдуже якою абеткою вони записані.
fn close(a: &str, b: &str) -> f64 {
    let plain = alike(a, b);
    if cyrillic(a) == cyrillic(b) && !cyrillic(a) {
        return plain;
    }
    // Звучання – здогад, тож трохи дешевше за буквальний збіг.
    [true, false].into_iter().map(|soft| alike(&sound(a, soft), &sound(b, soft)) * 0.98).fold(plain, f64::max)
}

/// Стилізовані літери: «A$AP», «P!nk», «Ke$ha». Знак оклику в кінці слова – просто знак оклику.
fn plain(text: &str) -> String {
    let letters: Vec<char> = text.chars().collect();
    let inside = |at: usize| at > 0 && letters.get(at + 1).is_some_and(|c| c.is_alphanumeric()) && letters[at - 1].is_alphanumeric();
    letters.iter().enumerate().map(|(at, c)| match c { '$' if letters.get(at + 1).is_some_and(|c| c.is_alphanumeric()) || inside(at) => 's', '!' if inside(at) => 'i', '@' if inside(at) => 'a', c => *c }).collect()
}

/// «F**k» і «Fuck»: зірочки в одному написанні закриваємо літерами з іншого.
fn uncensor(text: &str, other: &str) -> String {
    if !text.contains('*') {
        return text.to_string();
    }
    let trim = |word: &str| word.trim_matches(|c: char| !c.is_alphanumeric() && c != '*').to_string();
    let hides = |hidden: &str, open: &str| hidden.chars().count() == open.chars().count() && hidden.chars().zip(open.chars()).all(|(a, b)| a == '*' || a.to_lowercase().eq(b.to_lowercase()));
    text.split_whitespace().map(|word| other.split_whitespace().map(trim).find(|open| trim(word).contains('*') && !open.contains('*') && hides(&trim(word), open)).unwrap_or_else(|| word.to_string())).collect::<Vec<_>>().join(" ")
}

/// Слова назви, де «Pt. 2», «Part II» і «Part Two» – те саме.
fn tokens(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let all = words(&plain(text));
    for (at, word) in all.iter().enumerate() {
        let part = matches!(out.last().map(String::as_str), Some("pt"));
        let last = at + 1 == all.len();
        let number = match word.as_str() {
            "i" if part => "1", "v" if part => "5", "x" if part => "10",
            "ii" if part || last => "2", "iii" if part || last => "3", "iv" if part || last => "4", "vi" if part || last => "6", "vii" if part || last => "7", "viii" if part || last => "8", "ix" if part || last => "9",
            "one" | "перша" | "первая" if part => "1", "two" | "друга" | "вторая" if part => "2", "three" | "третя" | "третья" if part => "3", "four" if part => "4", "five" if part => "5",
            "part" | "pt" | "частина" | "часть" | "ч" => "pt",
            word => word,
        };
        out.push(number.to_string());
    }
    out
}

fn numbers(title: &str) -> Vec<&str> {
    title.split(' ').filter(|w| w.chars().any(|c| c.is_ascii_digit())).collect()
}

/// «A & B», «A x B», «A, B» – кілька артистів в одному полі; ціле ім'я теж лишаємо.
fn people(name: &str) -> Vec<String> {
    let tidy = |name: &str| {
        let all = words(&plain(name));
        let from = usize::from(all.len() > 1 && all[0] == "the");
        all[from..].join(" ")
    };
    let mut parts = vec![name.to_string()];
    for mark in [", ", " & ", " x ", " X ", " and ", " і ", " та ", " и ", " feat. ", " ft. ", " / ", " • ", " + "] {
        parts = parts.iter().flat_map(|part| part.split(mark)).map(str::to_string).collect();
    }
    let mut out = vec![tidy(name)];
    out.extend(parts.iter().map(|part| tidy(part)));
    out.retain(|name| !name.is_empty());
    out.dedup();
    out
}

/// Імена схожі, коли одне – початок іншого: «KALUSH» і «Kalush Orchestra».
fn same_name(a: &str, b: &str) -> f64 {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let starts = short.chars().count() >= 5 && long.strip_prefix(short).is_some_and(|rest| rest.starts_with(' '));
    close(a, b).max(if starts { 0.85 } else { 0.0 })
}

/// Назва, розкладена на пісню та уточнення.
#[derive(Default)]
struct Title {
    core: String,
    /// Без жодних дужок: «Stefania (Kalush Orchestra)» → `stefania`.
    bare: String,
    /// Позначки версії й мови.
    kinds: Vec<&'static str>,
    remixer: String,
    guests: Vec<String>,
    /// Уточнення без гостей, як є.
    asides: Vec<String>,
}

/// Уточнення з дужок чи після тире. `false` – це частина назви.
fn aside(text: &str, title: &mut Title) -> bool {
    let lower = words(&plain(text));
    let guests = lower.iter().position(|w| GUESTS.contains(&w.as_str())).filter(|at| *at == 0 || matches!(lower[*at].as_str(), "feat" | "ft" | "featuring"));
    if guests.is_some() {
        let list = text.split_whitespace().filter(|w| !words(w).iter().any(|w| GUEST_FILLER.contains(&w.as_str()) || GUESTS.contains(&w.as_str()))).collect::<Vec<_>>().join(" ");
        title.guests.extend(people(&list));
    }
    let own = &lower[..guests.unwrap_or(lower.len())];
    let noise = |w: &String| NOISE.contains(&w.as_str()) || VERSION_WORDS.contains(&w.as_str());
    let kind = |w: &String| VERSIONS.iter().find(|(name, _)| name == w).map(|(_, kind)| *kind);
    let noisy = own.iter().any(noise);
    let mut kinds: Vec<&'static str> = Vec::new();
    for (at, word) in own.iter().enumerate() {
        let Some(kind) = kind(word) else { continue };
        if !COMMON.contains(&word.as_str()) || noisy || at + 1 == own.len() || matches!(word.as_str(), "cover" | "recorded") {
            kinds.push(kind);
        }
    }
    let named = |w: &&String| !noise(w) && kind(w).is_none() && !PLAIN_MIX.contains(&w.as_str()) && !w.chars().any(|c| c.is_ascii_digit());
    if own.iter().any(|w| w == "mix") && kinds.is_empty() && own.iter().any(|w| named(&w)) && !own.iter().any(|w| w == "original") {
        kinds.push("remix");
    }
    if kinds.contains(&"remix") {
        title.remixer = own.iter().filter(named).cloned().collect::<Vec<_>>().join(" ");
    }
    if own.iter().any(|w| VERSION_WORDS.contains(&w.as_str())) || own.len() == 1 || own.len() == 2 && matches!(own[0].as_str(), "in" | "en" | "auf") {
        kinds.extend(own.iter().filter_map(|w| LANGUAGES.iter().find(|(name, _)| name == w).map(|(_, code)| *code)));
    }
    let known = guests.is_some() || noisy || !kinds.is_empty();
    if known {
        title.asides.push(own.join(" "));
    }
    // Про «extended» точніше каже довжина.
    title.kinds.extend(kinds.into_iter().filter(|kind| *kind != "extended"));
    known
}

fn parse(text: &str) -> Title {
    let mut title = Title::default();
    let (mut core, mut bare, mut rest) = (String::new(), String::new(), text);
    while let Some(open) = rest.find(['(', '[', '{']) {
        let Some(shut) = rest[open..].find([')', ']', '}']).map(|at| open + at) else { break };
        let inner = &rest[open + 1..shut];
        let known = aside(inner, &mut title);
        for (out, keep) in [(&mut core, !known), (&mut bare, !known && !numbers(&tokens(inner).join(" ")).is_empty())] {
            out.push_str(&rest[..open]);
            out.push(' ');
            if keep {
                out.push_str(inner);
                out.push(' ');
            }
        }
        rest = &rest[shut + 1..];
    }
    for (out, whole) in [(core, true), (bare, false)] {
        let mut left = format!("{out}{rest}");
        while let Some((head, tail)) = [" - ", " – ", " | ", " / "].iter().filter_map(|dash| left.rsplit_once(dash)).max_by_key(|(head, _)| head.len()) {
            let mut seen = Title::default();
            if head.trim().is_empty() || !aside(tail, &mut seen) {
                break;
            }
            if whole {
                title.kinds.append(&mut seen.kinds);
                title.guests.append(&mut seen.guests);
                title.asides.append(&mut seen.asides);
                if title.remixer.is_empty() { title.remixer = seen.remixer; }
            }
            left = head.to_string();
        }
        // «Назва feat. Гість» без дужок.
        let lower = left.to_lowercase();
        if lower.len() == left.len() {
            if let Some((at, mark)) = [" feat. ", " feat ", " ft. ", " ft ", " featuring "].iter().filter_map(|mark| lower.find(mark).map(|at| (at, mark))).min() {
                if whole { title.guests.extend(people(&left[at + mark.len()..])); }
                left.truncate(at);
            }
        }
        let clean = tokens(&left).join(" ");
        // Назва з самих знаків: «?», «❤».
        let clean = if clean.is_empty() { left.split_whitespace().collect::<String>().to_lowercase() } else { clean };
        if whole { title.core = clean } else { title.bare = clean }
    }
    title.kinds.sort_unstable();
    title.kinds.dedup();
    title
}

/// Версія, названа лише в альбомі: «Live at Wembley», «Piano Tribute». «Live Forever» нею не є.
fn album_kinds(album: &str) -> Vec<&'static str> {
    let all = words(album);
    // Збірки реміксів і «sped up» не рахуємо: поруч у них лежить і сама пісня.
    let mut kinds: Vec<&'static str> = parse(album).kinds.into_iter().filter(|kind| matches!(*kind, "live" | "acoustic" | "karaoke" | "cover" | "rerecorded")).collect();
    for (at, word) in all.iter().enumerate() {
        let next = all.get(at + 1).map(String::as_str).unwrap_or_default();
        match word.as_str() {
            "live" if matches!(next, "at" | "in" | "from" | "on") => kinds.push("live"),
            "unplugged" | "acoustic" => kinds.push("acoustic"),
            "karaoke" | "караоке" => kinds.push("karaoke"),
            "tribute" | "триб'ют" => kinds.push("cover"),
            _ => {}
        }
    }
    kinds
}

fn names(track: &Track) -> Vec<String> {
    let mut all: Vec<String> = track.artists.iter().flat_map(|a| people(&a.name)).chain(people(&track.artist)).collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// Назва часом починається з артиста чи композитора: «Гурт - Пісня», «Einaudi: Nuvole Bianche».
fn without_artist<'a>(title: &'a str, artists: &[String]) -> &'a str {
    match [" - ", " – ", ": "].iter().find_map(|mark| title.split_once(mark)) {
        Some((head, tail)) if artists.iter().any(|name| close(&words(head).join(" "), name) > 0.85 || name.rsplit(' ').next() == Some(&words(head).join(" "))) => tail,
        _ => title,
    }
}

/// Чи всіх гостей, названих в одній назві, видно і з іншого боку.
fn knows(guests: &[String], names: &[String]) -> bool {
    guests.iter().all(|guest| names.iter().any(|name| same_name(guest, name) > 0.7))
}

pub(super) fn consider(song: &Song, track: Track) -> Result<Found, Miss> {
    let ours: Vec<Vec<String>> = song.artists.iter().map(|name| people(name)).filter(|names| !names.is_empty()).collect();
    let all: Vec<String> = ours.iter().flatten().cloned().collect();
    let theirs = names(&track);
    let shown = without_artist(&track.title, &all);
    let (host, mut found) = (parse(&uncensor(&song.title, shown)), parse(&uncensor(shown, &song.title)));
    let ours_too = |name: &str| all.iter().any(|our| same_name(our, name) > 0.7);
    // «2026 CJ Mars Version»: переробив той, кого в хоста нема.
    if let Some(name) = theirs.iter().find(|name| !ours_too(name) && !knows(std::slice::from_ref(name), &host.guests) && found.asides.iter().any(|text| text.contains(name.as_str()))) {
        found.kinds.push("remix");
        found.remixer.clone_from(name);
    }

    let (own_album, album) = (song.album.as_str(), track.album_name());
    let mut kinds = host.kinds.clone();
    // Про версію часом каже лише альбом: з нього доповнюємо той бік, де назва мовчить.
    if kinds.is_empty() { kinds = album_kinds(own_album) }
    if found.kinds.is_empty() { found.kinds = album_kinds(&album) }
    let foreign = |text: &str| words(text).iter().filter_map(|w| VERSIONS.iter().find(|(name, _)| name == w).map(|(_, kind)| *kind)).filter(|kind| FOREIGN.contains(kind)).collect::<Vec<_>>();
    let known = foreign(&format!("{} {} {own_album}", song.title, song.artists.join(" ")));
    if let Some(kind) = foreign(&format!("{} {} {album}", track.title, track.artist)).into_iter().chain(found.kinds.iter().copied().filter(|k| FOREIGN.contains(k))).find(|kind| !known.contains(kind)) {
        return Err(kind.to_string().into());
    }

    let mut same_title = close(&host.core, &found.core);
    if !host.bare.is_empty() && !found.bare.is_empty() {
        same_title = same_title.max(close(&host.bare, &found.bare) * 0.97);
    }
    if same_title < 0.8 {
        return Err(format!("інша назва ({same_title:.2})").into());
    }
    let apart = (song.duration > 0.0 && track.duration > 0.0).then(|| (song.duration - track.duration).abs());
    let (part, their_part) = (numbers(&host.core), numbers(&found.core));
    let unnumbered = part != their_part;
    if unnumbered && !((part.is_empty() || their_part.is_empty()) && apart.is_some_and(|s| s <= 2.0)) {
        return Err("інша частина чи номер".to_string().into());
    }

    let mut same_artist = ours.iter().enumerate().map(|(i, names)| names.iter().flat_map(|our| theirs.iter().map(move |their| same_name(our, their))).fold(0.0, f64::max) * if i == 0 { 1.0 } else { 0.9 }).fold(0.0, f64::max);
    let same_album = !own_album.is_empty() && !album.is_empty() && close(&parse(own_album).bare, &parse(&album).bare) > 0.8;
    // «Сплин» і «Splean» за звучанням не звести. Коли абетки різні, а решта збігається до секунди, артист, певно, той самий.
    let unlike = same_artist < 0.7 && !all.is_empty() && !theirs.is_empty() && all.iter().all(|our| cyrillic(our)) != theirs.iter().all(|their| cyrillic(their));
    if unlike && same_title > 0.95 && apart.is_some_and(|s| s <= 2.0) && (same_album || host.core.contains(' ') && (cyrillic(&host.core) || cyrillic(&found.core))) {
        same_artist = 0.75;
    }
    if same_artist < 0.7 {
        return Err(format!("інший артист ({same_artist:.2})").into());
    }
    if GENERIC.contains(&host.bare.as_str()) && !same_album {
        return Err("така назва є в багатьох альбомах, а альбом інший".to_string().into());
    }
    // Кавер, де автора вписали другим артистом.
    let lead = track.artists.first().map(|a| people(&a.name)).unwrap_or_default();
    let led = lead.is_empty() || unlike || lead.iter().take(2).any(|name| ours_too(name));
    if !led && !apart.is_some_and(|s| s <= 2.0) {
        return Err(format!("інший виконавець ({})", lead[0]).into());
    }
    let score = (0.6 * same_title + 0.4 * same_artist).min(0.35 + 0.65 * same_title).min(0.45 + 0.55 * same_artist);
    if score < SAME {
        return Err(format!("замало балів ({score:.2})").into());
    }

    let mixes = host.kinds.contains(&"remix") && found.kinds.contains(&"remix");
    if mixes && !host.remixer.is_empty() && !found.remixer.is_empty() && close(&host.remixer, &found.remixer) < 0.6 {
        return Err(format!("інший ремікс ({})", found.remixer).into());
    }
    let same_kind = if kinds.is_empty() || found.kinds.is_empty() { kinds == found.kinds } else { kinds.iter().any(|kind| found.kinds.contains(kind)) };
    let same_kind = same_kind && !(mixes && host.remixer.is_empty() != found.remixer.is_empty());
    let video = track.source != crate::playback::Source::Spotify && album.is_empty();
    let other_guests = !same_album && (!led || !knows(&found.guests, &all.iter().chain(&host.guests).cloned().collect::<Vec<_>>()) || !knows(&host.guests, &theirs.iter().chain(&found.guests).cloned().collect::<Vec<_>>()));
    let limit = if video || other_guests { VIDEO_LENGTH } else { SAME_LENGTH };
    let fit = match apart {
        _ if !same_kind => Fit::Other,
        // Концерт іншої довжини – то вже інший концерт.
        Some(apart) if apart > VIDEO_LENGTH && !kinds.is_empty() => Fit::Other,
        Some(apart) if apart > limit => Fit::Close,
        _ => Fit::Same,
    };
    if fit == Fit::Other && (same_artist < 0.9 || same_title < 0.9) {
        return Err(format!("інша версія ({})", found.kinds.join(", ")).into());
    }
    match apart {
        None if song.duration > 0.0 => return Err("довжина тут невідома".to_string().into()),
        Some(apart) if apart > if fit == Fit::Other { SAME_LENGTH } else { CLOSE_LENGTH } => return Err(Miss::Length(song.duration, track.duration)),
        None if fit != Fit::Same || same_title < 0.95 || same_artist < 0.95 => return Err("довжина невідома, а назва чи артист не точні".to_string().into()),
        _ => {}
    }
    let mut points = score - 0.02 * apart.unwrap_or(0.0);
    for (when, by) in [(video, -0.1), (other_guests, -0.08), (same_album, 0.03), (song.explicit && !track.explicit, -0.005)] {
        if when { points += by }
    }
    Ok(Found { sure: fit == Fit::Same && score > 0.88 && !video && !other_guests && !unnumbered, track, fit, points })
}

/// Найкращі спереду: спершу та сама версія, а серед таких ближча довжина важить більше за дрібниці в написанні.
pub(super) fn rank(found: &mut [Found]) {
    found.sort_by(|a, b| a.fit.cmp(&b.fit).then(b.points.total_cmp(&a.points)));
}

/// Запити від найточнішого до найширшого: далі йдемо, лише поки нічого доброго не знайшлося.
pub(super) fn queries(song: &Song) -> Vec<String> {
    let artist = song.artists.first().map(String::as_str).unwrap_or_default();
    let title = parse(&song.title);
    let short = if title.bare.is_empty() { &title.core } else { &title.bare };
    let mut out: Vec<String> = Vec::new();
    for query in [format!("{artist} {}", song.title), format!("{artist} {} {} {}", title.core, title.remixer, title.kinds.join(" ")), short.clone(), format!("{artist} {short} {}", parse(&song.album).bare)] {
        let query: String = query.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
        if !query.is_empty() && !out.iter().any(|known| words(known) == words(&query)) {
            out.push(query);
        }
    }
    if cyrillic(&format!("{artist}{short}")) {
        out.push(format!("{} {}", romanized(&words(artist).join(" ")), romanized(short)));
    }
    out
}

/// Знайшлася лише інша довжина: шукаємо саме довшу чи коротшу версію.
pub(super) fn longer_or_shorter(song: &Song, host: f64, ours: f64) -> String {
    let artist = song.artists.first().map(String::as_str).unwrap_or_default();
    format!("{artist} {} {}", parse(&song.title).core, if host > ours { "extended" } else { "radio edit" })
}

/// Збирає кандидатів із кількох пошуків і вирішує, чи шукати ще.
pub(super) struct Hunt<'a> {
    song: &'a Song,
    queries: std::collections::VecDeque<String>,
    asked: usize,
    by_length: bool,
    seen: std::collections::HashSet<String>,
    found: Vec<Found>,
    missed: Vec<(Track, Miss)>,
}

/// Більше запитів за пісню не робимо: гість чекає, а квота не безмежна.
const MOST: usize = 5;

impl<'a> Hunt<'a> {
    pub(super) fn new(song: &'a Song, skip: &[String]) -> Self {
        Self { song, queries: queries(song).into(), asked: 0, by_length: false, seen: skip.iter().cloned().collect(), found: Vec::new(), missed: Vec::new() }
    }

    /// Наступний запит; `None` – досить: або пісню знайдено, або далі шукати нема сенсу.
    pub(super) fn next(&mut self) -> Option<String> {
        let enough = self.found.first().is_some_and(|best| best.fit == Fit::Same && (best.sure || self.asked >= 3));
        if enough || self.asked >= MOST {
            return None;
        }
        self.asked += 1;
        self.queries.pop_front()
    }

    pub(super) fn add(&mut self, tracks: impl Iterator<Item = Track>) {
        for track in tracks {
            if !self.seen.insert(track.video_id.clone()) {
                continue;
            }
            match consider(self.song, track.clone()) {
                Ok(found) => self.found.push(found),
                Err(miss) => {
                    if let (Miss::Length(host, ours), false) = (&miss, self.by_length) {
                        self.by_length = true;
                        self.queries.push_front(longer_or_shorter(self.song, *host, *ours));
                    }
                    self.missed.push((track, miss));
                }
            }
        }
        rank(&mut self.found);
    }

    pub(super) fn any(&self) -> bool {
        !self.found.is_empty()
    }

    /// Найкращі спереду; порожньо – причина в журналі.
    pub(super) fn done(mut self) -> Vec<Found> {
        if self.found.is_empty() {
            log::info!("«Слухати разом»: нічого не підійшло для {}", self.why());
        }
        self.found.truncate(8);
        self.found
    }

    fn why(&mut self) -> String {
        // Перше – найближче: та сама пісня іншої довжини цікавіша за чужі треки з видачі.
        self.missed.sort_by_key(|(_, miss)| !matches!(miss, Miss::Length(..)));
        let near = self.missed.iter().take(3).map(|(track, miss)| format!("«{} – {}» – {miss}", track.title, track.artist)).collect::<Vec<_>>().join("; ");
        format!("«{} – {}» ({:.0} с, запитів {}): {}", self.song.title, self.song.artists.join(", "), self.song.duration, self.asked, if near.is_empty() { "порожня видача" } else { &near })
    }
}

/// Звичне написання латинкою, яким шукають люди.
fn romanized(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            'х' => out.push_str("kh"), 'щ' => out.push_str("shch"), 'я' => out.push_str("ya"), 'ю' => out.push_str("yu"), 'є' => out.push_str("ye"), 'ї' => out.push_str("yi"), 'и' | 'й' | 'ы' => out.push('y'),
            'і' => out.push('i'), 'ж' => out.push_str("zh"), 'ц' => out.push_str("ts"), 'ч' => out.push_str("ch"), 'ш' => out.push_str("sh"), 'ь' | 'ъ' => {}
            c if cyrillic(&c.to_string()) => out.push_str(&sound(&c.to_string(), true)),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::Ref;

    /// `(артисти через «; », назва, альбом, секунди)`.
    type Entry = (&'static str, &'static str, &'static str, f64);

    fn song((artists, title, album, duration): Entry) -> Song {
        Song { title: title.into(), artists: artists.split("; ").map(Into::into).collect(), album: album.into(), duration, ..Default::default() }
    }

    fn track((artists, title, album, duration): Entry) -> Track {
        let artists: Vec<Ref> = artists.split("; ").map(|name| Ref { name: name.into(), id: String::new() }).collect();
        Track {
            video_id: format!("{title}|{album}|{duration}"),
            title: title.into(),
            artist: artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "),
            artists,
            album: (!album.is_empty()).then(|| Ref { name: album.into(), id: String::new() }),
            duration,
            ..Default::default()
        }
    }

    fn fit(host: Entry, ours: Entry) -> Option<Fit> {
        consider(&song(host), track(ours)).ok().map(|found| found.fit)
    }

    /// Що зіграє гість, коли пошук дав саме це.
    fn best(host: Entry, ours: &[Entry]) -> Option<String> {
        let host = song(host);
        let mut hunt = Hunt::new(&host, &[]);
        hunt.add(ours.iter().map(|entry| track(*entry)));
        hunt.done().first().map(|found| found.track.video_id.clone())
    }

    const LONG: Entry = ("The Weeknd; Anitta", "São Paulo", "Hurry Up Tomorrow", 302.0);
    const SHORT: Entry = ("The Weeknd; Anitta", "São Paulo", "São Paulo", 148.0);

    #[test]
    fn length_decides_between_two_recordings_of_the_same_song() {
        assert_eq!(best(LONG, &[SHORT, LONG]), Some(track(LONG).video_id));
        assert_eq!(best(SHORT, &[LONG, SHORT]), Some(track(SHORT).video_id));
        let miss = consider(&song(LONG), track(SHORT)).unwrap_err();
        assert_eq!(miss.to_string(), "інша довжина: у хоста 5:02, тут 2:28");
        assert_eq!(consider(&song(SHORT), track(LONG)).unwrap_err().to_string(), "інша довжина: у хоста 2:28, тут 5:02");
        // Ремастер, радіоверсія й альбомна – лише в межах довжини.
        assert_eq!(fit(("Faithless", "Insomnia", "Reverence", 527.0), ("Faithless", "Insomnia (Radio Edit)", "Reverence", 215.0)), None);
        assert_eq!(fit(("Queen", "Bohemian Rhapsody - Remastered 2011", "", 354.0), ("Queen", "Bohemian Rhapsody", "Greatest Hits", 358.0)), Some(Fit::Same));
        assert_eq!(fit(("Queen", "Bohemian Rhapsody", "", 354.0), ("Queen", "Bohemian Rhapsody", "Greatest Hits", 369.0)), Some(Fit::Close));
    }

    #[test]
    fn only_the_other_length_makes_it_search_on() {
        let host = song(LONG);
        let mut hunt = Hunt::new(&host, &[]);
        hunt.next().unwrap();
        hunt.add([track(SHORT)].into_iter());
        assert!(hunt.next().unwrap().ends_with("extended"));
        hunt.add([track(LONG)].into_iter());
        assert_eq!(hunt.next(), None);
    }

    #[test]
    fn unknown_length_needs_an_exact_name() {
        assert_eq!(fit(("Гурт", "Довга назва пісні", "", 0.0), ("Гурт", "Довга Назва Пісні", "Альбом", 200.0)), Some(Fit::Same));
        assert_eq!(fit(("Гурт", "Довга назва пісні", "", 0.0), ("Гурт", "Довга назва пісень", "Альбом", 200.0)), None);
        assert_eq!(fit(("Гурт", "Довга назва пісні", "", 200.0), ("Гурт", "Довга назва пісні", "Альбом", 0.0)), None);
    }

    #[test]
    fn closer_length_beats_spelling_but_not_a_marked_version() {
        let host = ("Гурт", "Довга назва пісні", "", 200.0);
        assert_eq!(best(host, &[("Гурт", "Довга назва пісні", "А", 206.0), ("Гурт", "Довга назва пісні!", "Б", 200.0)]), Some("Довга назва пісні!|Б|200".into()));
        assert_eq!(best(host, &[("Гурт", "Довга назва пісні (Live)", "А", 200.0), ("Гурт", "Довга назва пісні", "Б", 206.0)]), Some("Довга назва пісні|Б|206".into()));
    }

    #[test]
    fn names_in_another_script_are_the_same_names() {
        for (host, ours) in [
            (("Okean Elzy", "Обійми", "", 224.0), ("Океан Ельзи", "Обійми", "Земля", 225.0)),
            (("Okean Elzy", "Bez boyu", "", 258.0), ("Океан Ельзи", "Без бою", "Gloria", 260.0)),
            (("Skryabin", "Місця щасливих людей", "", 330.0), ("Скрябін", "Місця щасливих людей", "А", 330.0)),
            (("Boombox", "Vakhteram", "", 240.0), ("БумБокс", "Вахтерам", "А", 241.0)),
            (("Mumiy Troll", "Утекай", "", 141.0), ("Мумий Тролль", "Утекай", "А", 142.0)),
            // Артиста не звести, але назва й довжина точні.
            (("Splean", "Выхода нет", "", 227.0), ("Сплин", "Выхода нет", "А", 228.0)),
        ] {
            assert_eq!(fit(host, ours), Some(Fit::Same), "{host:?} / {ours:?}");
        }
        assert_eq!(fit(("Splean", "Выхода нет", "", 227.0), ("Сплин", "Выхода нет", "А", 232.0)), None);
        // YouTube Music пише кирилицею й закордонних артистів: сама інша абетка ще нічого не каже.
        assert_eq!(fit(("Ludovico Einaudi", "Nuvole Bianche", "", 357.0), ("Уріель", "Nuvole Bianche", "А", 357.0)), None);
        assert_eq!(fit(("Ludovico Einaudi", "Nuvole Bianche", "", 357.0), ("Людовіко Ейнауді", "Nuvole Bianche", "А", 357.0)), Some(Fit::Same));
        assert_eq!(fit(("Кино", "Группа крови", "", 284.0), ("Сплин", "Группа крови", "А", 284.0)), None);
    }

    #[test]
    fn another_song_never_passes() {
        for (host, ours) in [
            (("Radiohead", "Creep", "", 238.0), ("Radiohead", "Karma Police", "А", 238.0)),
            (("Radiohead", "Creep", "", 238.0), ("Stone Temple Pilots", "Creep", "А", 238.0)),
            (("Radiohead", "Creep", "", 238.0), ("Karaoke Hits", "Creep", "А", 238.0)),
            (("Radiohead", "Creep", "", 238.0), ("Radiohead", "Creep", "Piano Tribute to Radiohead", 238.0)),
            (("Radiohead", "Creep", "", 238.0), ("Radiohead", "Creep (cover)", "", 238.0)),
            // Автора вписали другим артистом.
            (("Ludovico Einaudi", "Nuvole Bianche", "", 357.0), ("Renato Ferrari, Ludovico Einaudi", "Nuvole Bianche", "А", 361.0)),
            // Та сама назва на іншому альбомі.
            (("Mo3", "Intro", "Shottaz Reloaded", 183.0), ("Mo3", "Intro", "Gangsta Love", 184.0)),
        ] {
            assert_eq!(fit(host, ours), None, "{host:?} / {ours:?}");
        }
        assert_eq!(fit(("The xx", "Intro", "xx", 127.0), ("The xx", "Intro", "xx", 128.0)), Some(Fit::Same));
    }

    #[test]
    fn version_named_only_in_the_album_counts() {
        let studio = ("Johnny Cash", "Hurt", "American IV", 216.0);
        assert_eq!(fit(studio, ("Johnny Cash", "Hurt", "Live at Wembley", 218.0)), Some(Fit::Other));
        assert_eq!(fit(("Johnny Cash", "Hurt", "Live at Wembley", 216.0), ("Johnny Cash", "Hurt (Live)", "А", 217.0)), Some(Fit::Same));
        for album in ["Live Forever", "Alive", "TiK-Tok - Remixes"] {
            assert_eq!(fit(studio, ("Johnny Cash", "Hurt", album, 216.0)), Some(Fit::Same), "{album}");
        }
    }

    #[test]
    fn language_remixer_and_guest_tell_versions_of_equal_length_apart() {
        let spanish = ("Enrique Iglesias", "Bailando - Spanish Version", "", 243.0);
        assert_eq!(fit(spanish, ("Enrique Iglesias", "Bailando (English Version)", "А", 242.0)), Some(Fit::Other));
        assert_eq!(best(spanish, &[("Enrique Iglesias", "Bailando (English Version)", "А", 243.0), ("Enrique Iglesias", "Bailando (Spanish Version)", "А", 244.0)]), Some("Bailando (Spanish Version)|А|244".into()));
        assert_ne!(fit(("BTS", "Boy With Luv", "", 231.0), ("BTS", "Boy With Luv (Japanese ver.)", "А", 231.0)), Some(Fit::Same));
        let remix = ("SAINt JHN", "Roses - Imanbek Remix", "", 177.0);
        assert_eq!(fit(remix, ("SAINt JHN", "Roses (Imanbek Remix)", "А", 177.0)), Some(Fit::Same));
        assert_eq!(fit(remix, ("SAINt JHN", "Roses (Diplo Remix)", "А", 177.0)), None);
        assert_ne!(fit(("Fatboy Slim", "Right Here, Right Now", "", 339.0), ("Fatboy Slim", "Right Here, Right Now (Redanka Mix)", "А", 339.0)), Some(Fit::Same));
        assert_ne!(fit(("Скрябін", "Місця щасливих людей", "", 344.0), ("Скрябін; CJ Mars", "Місця щасливих людей (2026 CJ Mars Version)", "А", 345.0)), Some(Fit::Same));
        let solo = ("Dua Lipa", "Levitating", "", 203.0);
        assert_eq!(best(solo, &[("Dua Lipa", "Levitating (feat. DaBaby)", "А", 203.0), ("Dua Lipa", "Levitating", "А", 204.0)]), Some("Levitating|А|204".into()));
    }

    #[test]
    fn guests_are_read_in_the_language_of_youtube_music() {
        let host = song(("A$AP Rocky; Drake; 2 Chainz", "F**kin' Problems (feat. Drake & 2 Chainz)", "", 233.0));
        let found = consider(&host, track(("A$AP Rocky", "F**kin' Problems (за участю виконавців Drake і 2 Chainz)", "А", 234.0))).unwrap();
        assert!(found.sure);
        assert!(consider(&song(("Eminem; Rihanna", "Love The Way You Lie", "", 263.0)), track(("Eminem", "Love The Way You Lie (feat. Rihanna)", "А", 264.0))).unwrap().sure);
    }

    #[test]
    fn parts_and_numerals() {
        let host = ("Pink Floyd", "Another Brick in the Wall, Pt. 2", "", 238.0);
        assert_eq!(fit(host, ("Pink Floyd", "Another Brick in the Wall (Part II)", "А", 239.0)), Some(Fit::Same));
        assert_eq!(fit(host, ("Pink Floyd", "Another Brick in the Wall, Part Two", "А", 239.0)), Some(Fit::Same));
        assert_eq!(fit(host, ("Pink Floyd", "Another Brick in the Wall (Pt. 1)", "А", 238.0)), None);
        assert_eq!(fit(("Metallica", "One", "", 447.0), ("Metallica", "One", "А", 447.0)), Some(Fit::Same));
    }

    #[test]
    fn stylised_names_and_titles_of_signs() {
        for (host, ours) in [
            (("A$AP Rocky", "Praise The Lord", "", 205.0), ("ASAP Rocky", "Praise the Lord", "А", 205.0)),
            (("P!nk", "So What", "", 215.0), ("Pink", "So What", "А", 216.0)),
            (("Ke$ha", "TiK ToK", "", 200.0), ("Kesha", "TiK ToK", "А", 200.0)),
            (("Гурт", "F**k You", "", 200.0), ("Гурт", "Fuck You", "А", 200.0)),
            (("Гурт", "???", "", 200.0), ("Гурт", "???", "А", 200.0)),
            (("Simon & Garfunkel", "Mrs. Robinson", "", 244.0), ("Simon and Garfunkel", "Mrs. Robinson", "А", 244.0)),
            (("Ludovico Einaudi", "Nuvole Bianche", "", 357.0), ("Ludovico Einaudi", "Einaudi: Nuvole Bianche", "А", 358.0)),
            (("Eagles", "Desperado", "", 213.0), ("The Eagles", "Desperado", "А", 213.0)),
            (("Macklemore; Ryan Lewis", "Can't Hold Us", "", 258.0), ("Macklemore & Ryan Lewis", "Can’t Hold Us", "А", 258.0)),
        ] {
            assert_eq!(fit(host, ours), Some(Fit::Same), "{host:?} / {ours:?}");
        }
        assert_eq!(fit(("Гурт", "???", "", 200.0), ("Гурт", "!!!", "А", 200.0)), None);
    }

    #[test]
    fn ordinary_words_are_not_versions() {
        assert_eq!(fit(("Гурт", "Довга назва (Piano Man)", "", 200.0), ("Гурт", "Довга назва", "А", 200.0)), Some(Fit::Same));
        assert_eq!(fit(("Гурт", "Довга назва", "", 200.0), ("Гурт", "Довга назва (Piano Version)", "А", 200.0)), Some(Fit::Other));
    }

    #[test]
    fn the_song_comes_before_its_video() {
        let host = ("Гурт", "Довга назва пісні", "", 200.0);
        assert_eq!(best(host, &[("Гурт", "Довга назва пісні", "", 200.0), ("Гурт", "Довга назва пісні", "А", 203.0)]), Some("Довга назва пісні|А|203".into()));
        assert_eq!(fit(host, ("Гурт", "Довга назва пісні (Official Video)", "", 206.0)), Some(Fit::Close));
        let explicit = Song { explicit: true, ..song(host) };
        let mut hunt = Hunt::new(&explicit, &[]);
        hunt.add([track(("Гурт", "Довга назва пісні", "Clean", 200.0)), Track { explicit: true, ..track(("Гурт", "Довга назва пісні", "Dirty", 200.0)) }].into_iter());
        assert!(hunt.done()[0].track.explicit);
    }
}
