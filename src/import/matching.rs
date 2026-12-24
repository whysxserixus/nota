//! Наскільки знайдений трек YouTube Music – та сама пісня. Оцінка 0–1 з назви, артиста й тривалості; усе, що не
//! певне, лишаємо людині: краще перепитати, ніж мовчки додати не той запис.

use super::Song;
use crate::playback::Track;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Verdict {
    Confident,
    Doubtful,
    Missing,
}

const CONFIDENT: f64 = 0.88;
const DOUBTFUL: f64 = 0.55;
/// Інша версія (концерт, ремікс, караоке…) – це не та сама пісня, навіть коли назва й артист збіглися.
const VERSION_PENALTY: f64 = 0.3;

/// Слова, за якими видно іншу версію запису. Синоніми зводимо до одного.
const VERSIONS: [(&str, &str); 41] = [
    ("live", "live"), ("наживо", "live"), ("концерт", "live"), ("remix", "remix"), ("rmx", "remix"), ("ремікс", "remix"), ("ремикс", "remix"),
    ("acoustic", "acoustic"), ("unplugged", "acoustic"), ("акустика", "acoustic"), ("instrumental", "instrumental"), ("інструментал", "instrumental"),
    ("karaoke", "karaoke"), ("караоке", "karaoke"), ("cover", "cover"), ("кавер", "cover"), ("demo", "demo"), ("slowed", "slowed"), ("sped", "sped"),
    ("nightcore", "sped"), ("speed", "sped"), ("extended", "extended"), ("mashup", "mashup"), ("reprise", "reprise"), ("orchestral", "orchestral"),
    ("piano", "piano"), ("tribute", "cover"), ("8d", "8d"), ("taylors", "rerecorded"), ("rerecorded", "rerecorded"), ("recorded", "rerecorded"), ("session", "session"),
    ("sessions", "session"), ("stripped", "acoustic"), ("bootleg", "remix"), ("dub", "remix"), ("vip", "remix"), ("club", "remix"), ("rework", "remix"),
    ("reimagined", "rerecorded"), ("parody", "cover"),
];
/// Уточнення, які не змінюють запису: ними сервіси підписують те саме по-різному.
const NOISE: [&str; 27] = [
    "remaster", "remastered", "ремастер", "official", "video", "audio", "lyrics", "lyric", "version", "album", "single", "edit", "radio", "mono", "stereo", "explicit",
    "clean", "deluxe", "bonus", "track", "original", "mix", "feat", "ft", "featuring", "visualizer", "from",
];

fn fold(c: char) -> char {
    match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è'..='ë' | 'ē' | 'ę' | 'ě' => 'e',
        'ì'..='ï' | 'ī' | 'ı' => 'i',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'š' | 'ś' | 'ş' | 'ș' => 's',
        'ž' | 'ź' | 'ż' => 'z',
        'ł' => 'l',
        'ğ' => 'g',
        'ё' => 'е',
        c => c,
    }
}

fn words(text: &str) -> Vec<String> {
    let text = text.to_lowercase().replace(['\'', '’', '`', 'ʼ'], "").replace('&', " and ");
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.chars().map(fold).collect()).collect()
}

fn versions(text: &str) -> Vec<&'static str> {
    let mut found: Vec<&str> = words(text).iter().filter_map(|w| VERSIONS.iter().find(|(name, _)| name == w).map(|(_, kind)| *kind)).collect();
    found.sort_unstable();
    found.dedup();
    found
}

/// Уточнення в дужках чи після тире – не частина назви, якщо там є слово-ознака версії, ремастера чи гостя.
fn is_aside(text: &str) -> bool {
    words(text).iter().any(|w| NOISE.contains(&w.as_str()) || VERSIONS.iter().any(|(name, _)| name == w))
}

/// Уточнення є, але версії воно не змінює: «Remastered 2011», «From "Фільм"», «feat. Гість».
pub(crate) fn neutral_aside(text: &str) -> bool {
    is_aside(text) && versions(text).is_empty()
}

/// Позначки версії в уточненнях назви: «Hurt - Live» → `["live"]`, «Live Forever» → нічого.
pub(crate) fn title_versions(title: &str) -> Vec<&'static str> {
    title_parts(title).1
}

/// Одна пісня з різних альбомів і перевидань має той самий ключ, концерт чи ремікс – інший.
pub(crate) fn song_key(title: &str, artist: &str) -> String {
    let (core, versions) = title_parts(title);
    format!("{core}|{}|{}", versions.join(" "), words(artist).join(" "))
}

/// `(назва без уточнень, позначки версії)`. «(I Can't Get No) Satisfaction» лишається цілою.
fn title_parts(title: &str) -> (String, Vec<&'static str>) {
    let mut core = String::new();
    let mut asides = String::new();
    let mut rest = title;
    while let Some(open) = rest.find(['(', '[', '{']) {
        let Some(close) = rest[open..].find([')', ']', '}']).map(|at| open + at) else { break };
        core.push_str(&rest[..open]);
        let inner = &rest[open + 1..close];
        let target = if is_aside(inner) { &mut asides } else { &mut core };
        target.push(' ');
        target.push_str(inner);
        target.push(' ');
        rest = &rest[close + 1..];
    }
    core.push_str(rest);
    for dash in [" - ", " – ", " — ", " | "] {
        if let Some((head, tail)) = core.clone().split_once(dash) {
            if !head.trim().is_empty() && is_aside(tail) {
                asides.push(' ');
                asides.push_str(tail);
                core = head.to_string();
            }
        }
    }
    // «Назва feat. Гість» без дужок.
    let lower = core.to_lowercase();
    if lower.len() == core.len() {
        if let Some(at) = [" feat. ", " feat ", " ft. ", " ft ", " featuring "].iter().filter_map(|mark| lower.find(mark)).min() {
            core.truncate(at);
        }
    }
    let core_words = words(&core);
    if core_words.is_empty() {
        return (words(title).join(" "), versions(title));
    }
    (core_words.join(" "), versions(&asides))
}

/// Схожість рядків за парами сусідніх літер (коефіцієнт Дайса): терпить одруки й працює з будь-якою абеткою.
fn alike(a: &str, b: &str) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let pairs = |text: &str| {
        let letters: Vec<char> = text.chars().filter(|c| *c != ' ').collect();
        letters.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>()
    };
    let (left, mut right) = (pairs(a), pairs(b));
    let total = left.len() + right.len();
    if total == 0 {
        return 0.0;
    }
    let common = left.iter().filter(|pair| right.iter().position(|other| other == *pair).map(|at| right.swap_remove(at)).is_some()).count();
    2.0 * common as f64 / total as f64
}

/// Головний артист важить повністю, збіг лише гостя – трохи менше.
fn artist_score(song: &Song, track: &Track) -> f64 {
    let mut theirs: Vec<String> = track.artists.iter().map(|a| words(&a.name).join(" ")).collect();
    theirs.push(words(&track.artist).join(" "));
    let best = |name: &str| {
        let ours = words(name).join(" ");
        theirs.iter().map(|their| alike(&ours, their)).fold(0.0, f64::max)
    };
    let whole = best(&song.artists.join(", "));
    let each = song.artists.iter().enumerate().map(|(i, name)| best(name) * if i == 0 { 1.0 } else { 0.9 });
    each.fold(whole, f64::max)
}

/// `None` – тривалість невідома.
fn duration_score(song: &Song, track: &Track) -> Option<f64> {
    if song.duration <= 0.0 || track.duration <= 0.0 {
        return None;
    }
    let apart = (song.duration - track.duration).abs();
    Some(((20.0 - apart) / 17.0).clamp(0.0, 1.0))
}

pub(super) fn score(song: &Song, track: &Track) -> f64 {
    let (ours, our_versions) = title_parts(&song.title);
    let (theirs, their_versions) = title_parts(&track.title);
    let title = alike(&ours, &theirs);
    let artist = artist_score(song, track);
    let mut score = match duration_score(song, track) {
        Some(duration) => 0.5 * title + 0.3 * artist + 0.2 * duration,
        // Без тривалості віримо лише майже повному збігу.
        None => (0.6 * title + 0.4 * artist) * 0.95,
    };
    // Однакова назва в іншого виконавця чи навпаки – це ще не збіг.
    score = score.min(0.35 + 0.65 * title).min(0.45 + 0.55 * artist);
    // «Частина 1» і «Частина 2» різняться однією цифрою, а це інший запис.
    let numbers = |core: &str| core.split(' ').filter(|w| w.chars().any(|c| c.is_ascii_digit())).map(str::to_string).collect::<Vec<_>>();
    if our_versions != their_versions || numbers(&ours) != numbers(&theirs) {
        score -= VERSION_PENALTY;
    }
    score.clamp(0.0, 1.0)
}

/// Та сама пісня без людини, яка могла б перевірити: лише певний збіг, а коли тривалість невідома – точна назва й артист.
pub(super) fn certain(song: &Song, track: &Track) -> bool {
    let timed = song.duration > 0.0 && track.duration > 0.0;
    let same = || title_parts(&song.title) == title_parts(&track.title) && artist_score(song, track) > 0.99;
    verdict(score(song, track)) == Verdict::Confident && (timed || same())
}

pub(super) fn verdict(score: f64) -> Verdict {
    match score {
        s if s >= CONFIDENT => Verdict::Confident,
        s if s >= DOUBTFUL => Verdict::Doubtful,
        _ => Verdict::Missing,
    }
}

/// Запити від найточнішого: як є, а потім без уточнень, якими сервіси підписують той самий запис по-різному.
pub(super) fn queries(song: &Song) -> Vec<String> {
    let artist = song.artists.first().map(String::as_str).unwrap_or_default();
    let (core, versions) = title_parts(&song.title);
    let mut out = vec![format!("{artist} {}", song.title), format!("{artist} {core} {}", versions.join(" "))];
    for query in &mut out {
        *query = query.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
    }
    if words(&out[0]) == words(&out[1]) {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::Ref;

    #[test]
    fn listening_together_takes_only_certain_matches() {
        let ok = |a: (&str, &str, f64), b: (&str, &str, f64)| certain(&song(a.0, a.1, a.2), &track(b.0, b.1, b.2));
        assert!(ok(("Radiohead", "Karma Police - Remastered 2017", 264.0), ("Radiohead", "Karma Police", 262.0)));
        assert!(ok(("Eminem, Rihanna", "Love The Way You Lie (feat. Rihanna)", 263.0), ("Eminem", "Love the Way You Lie", 264.0)));
        for (song, track) in [
            (("Taylor Swift", "Love Story", 235.0), ("Taylor Swift", "Love Story (Taylor's Version)", 235.0)),
            (("Pink Floyd", "Shine On You Crazy Diamond (Pts. 1-5)", 811.0), ("Pink Floyd", "Shine On You Crazy Diamond (Pts. 6-9)", 810.0)),
            (("Radiohead", "Creep", 238.0), ("Radiohead", "Creep (Acoustic)", 238.0)),
            (("Radiohead", "Creep", 238.0), ("Karaoke Hits", "Creep", 238.0)),
            (("Queen", "Bohemian Rhapsody", 354.0), ("Queen", "Bohemian Rhapsody", 145.0)),
            // Тривалість невідома: майже така сама назва – ще не та сама.
            (("Гурт", "Довга назва пісні", 0.0), ("Гурт", "Довга назва пісень", 200.0)),
        ] {
            assert!(!ok(song, track), "{song:?} / {track:?}");
        }
        assert!(ok(("Гурт", "Довга назва пісні", 0.0), ("Гурт", "Довга Назва Пісні", 200.0)));
    }

    fn song(artist: &str, title: &str, duration: f64) -> Song {
        Song { title: title.into(), artists: artist.split(", ").filter(|a| !a.is_empty()).map(Into::into).collect(), duration, ..Default::default() }
    }

    fn track(artist: &str, title: &str, duration: f64) -> Track {
        Track {
            video_id: "x".into(),
            title: title.into(),
            artist: artist.into(),
            artists: artist.split(", ").map(|name| Ref { name: name.into(), id: String::new() }).collect(),
            duration,
            ..Default::default()
        }
    }

    fn judge(song: Song, track: Track) -> Verdict {
        verdict(score(&song, &track))
    }

    #[test]
    fn same_recording_under_different_labels_is_confident() {
        use Verdict::Confident;
        assert_eq!(judge(song("Queen", "Bohemian Rhapsody - Remastered 2011", 354.0), track("Queen", "Bohemian Rhapsody", 355.0)), Confident);
        assert_eq!(judge(song("Beyoncé, JAY-Z", "Crazy In Love (feat. Jay-Z)", 236.0), track("Beyonce", "Crazy in Love", 237.0)), Confident);
        assert_eq!(judge(song("The Rolling Stones", "(I Can't Get No) Satisfaction", 222.0), track("The Rolling Stones", "(I Can’t Get No) Satisfaction", 224.0)), Confident);
        assert_eq!(judge(song("Tyler, The Creator", "EARFQUAKE", 190.0), track("Tyler, The Creator", "EARFQUAKE", 191.0)), Confident);
        assert_eq!(judge(song("Океан Ельзи", "Обійми", 224.0), track("Океан Ельзи", "Обійми", 225.0)), Confident);
        assert_eq!(judge(song("Simon & Garfunkel", "Mrs. Robinson", 244.0), track("Simon and Garfunkel", "Mrs Robinson", 244.0)), Confident);
    }

    #[test]
    fn another_version_is_never_confident() {
        for other in ["Creep (Live)", "Creep (Acoustic)", "Creep - Karaoke Version", "Creep (Slowed + Reverb)", "Creep (Remix)"] {
            assert_ne!(judge(song("Radiohead", "Creep", 238.0), track("Radiohead", other, 239.0)), Verdict::Confident, "{other}");
        }
        assert_ne!(judge(song("Radiohead", "Creep (Live)", 238.0), track("Radiohead", "Creep", 238.0)), Verdict::Confident);
        // «Live» у самій назві – не позначка концерту.
        assert_eq!(judge(song("Guns N' Roses", "Live and Let Die", 182.0), track("Guns N' Roses", "Live and Let Die", 184.0)), Verdict::Confident);
        assert_eq!(judge(song("X", "Song (Live)", 200.0), track("X", "Song [Live]", 201.0)), Verdict::Confident);
    }

    #[test]
    fn wrong_artist_title_or_length_needs_a_human() {
        assert_ne!(judge(song("Adele", "Hello", 295.0), track("Lionel Richie", "Hello", 295.0)), Verdict::Confident);
        assert_ne!(judge(song("Adele", "Hello", 295.0), track("Adele", "Skyfall", 295.0)), Verdict::Confident);
        assert_ne!(judge(song("Adele", "Hello", 295.0), track("Adele", "Hello", 400.0)), Verdict::Confident);
        assert_eq!(judge(song("Adele", "Hello", 295.0), track("Metallica", "One", 447.0)), Verdict::Missing);
        // Транслітерація: схоже, але вирішує людина.
        assert_ne!(judge(song("Okean Elzy", "Obiymy", 224.0), track("Океан Ельзи", "Обійми", 224.0)), Verdict::Confident);
    }

    #[test]
    fn unknown_length_trusts_only_an_exact_pair() {
        assert_eq!(judge(song("Adele", "Hello", 0.0), track("Adele", "Hello", 295.0)), Verdict::Confident);
        assert_ne!(judge(song("", "Hello", 0.0), track("Adele", "Hello", 295.0)), Verdict::Confident);
        assert_ne!(judge(song("Adele", "Helo", 0.0), track("Adele", "Hello", 295.0)), Verdict::Confident);
    }

    #[test]
    fn second_query_drops_labels_but_keeps_the_version() {
        assert_eq!(queries(&song("Queen", "Innuendo - Remastered 2011", 0.0)), ["Queen Innuendo - Remastered 2011", "Queen innuendo"]);
        assert_eq!(queries(&song("Nirvana, X", "Polly (Live)", 0.0)), ["Nirvana Polly (Live)"]);
        assert_eq!(queries(&song("Adele", "Hello", 0.0)), ["Adele Hello"]);
    }

    #[test]
    fn odd_titles_do_not_break() {
        for title in ["", "()", "(Live)", "???", "İstanbul feat. X", "a (b", "– –"] {
            let s = score(&song("X", title, 0.0), &track("X", title, 0.0));
            assert!((0.0..=1.0).contains(&s), "{title}");
        }
    }
}
