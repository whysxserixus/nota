//! Song lines in the Discord status: it lets through 5 updates per 20 s, while all the lines and their start
//! times are known in advance. So we group them beforehand: each group appears exactly at the start of its
//! first line, short neighbours go together ("first / second"), and one update out of five is always left for
//! a track change, pause or seek.

use crate::lyrics::Line;
use std::collections::HashMap;

/// How many updates per `WINDOW` seconds the lines take.
pub const PLANNED: usize = 4;
pub const WINDOW: f64 = 20.0;
/// Bytes in the Discord state line without our "♪ ".
const ROOM: usize = 124;
/// The text takes two lines of the card: the state and the cover caption. Discord promises the caption only
/// on hover, yet shows it as a line itself for "Listening"; if the second line is not visible somewhere,
/// `false` brings back the single line "first / second".
const TWO_ROWS: bool = true;
/// This many letters are visible in a card line, Discord cuts the rest; an ideograph, kana or
/// hangul counts as two.
const WIDTH: usize = 42;
/// How many seconds a line must stay on screen to be read.
const READ: f64 = 4.0;
/// Longer than this without new words is an instrumental break.
const HOLD: f64 = 8.0;
/// How many best variants are kept for each line.
const BEAM: usize = 48;

/// A line and the time it starts being sung; empty text – an instrumental break.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub at: f64,
    pub text: String,
}

pub fn cues(lines: &[Line]) -> Vec<Cue> {
    let mut out: Vec<Cue> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let text = if line.text.chars().any(char::is_alphanumeric) { line.text.trim() } else { "" };
        // A repeated line needs no update: it is already on screen.
        if out.last().is_none_or(|last| last.text != text) {
            out.push(Cue { at: line.t, text: text.into() });
        }
        let Some(next) = lines.get(i + 1).filter(|_| !text.is_empty()) else { continue };
        let sung = line.words.last().map_or(line.t + HOLD, |word| word.t + word.d + 1.0);
        if next.t - sung > READ + 2.0 {
            out.push(Cue { at: sung, text: String::new() });
        }
    }
    out
}

fn is_wide(ch: char) -> bool {
    matches!(ch, '\u{1100}'..='\u{115f}' | '\u{2e80}'..='\u{a4cf}' | '\u{ac00}'..='\u{d7a3}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ff60}' | '\u{1f300}'..='\u{1faff}')
}

fn width(text: &str) -> usize {
    text.chars().map(|ch| 1 + usize::from(is_wide(ch))).sum()
}

/// Two lines of the card. Split between song lines, failing that between words, and in scripts without spaces
/// between ideographs; halves as even as possible. The second is empty when one line is enough.
pub fn rows(text: &str) -> (&str, &str) {
    let total = width(text);
    if !TWO_ROWS || (total <= WIDTH && !text.contains(" / ")) {
        return (text, "");
    }
    let mut best = None;
    let mut before = 0;
    let mut wide = false;
    for (i, ch) in text.char_indices() {
        let kind = if text[i..].starts_with(" / ") {
            Some((0, 3))
        } else if ch == ' ' {
            Some((1, 1))
        } else {
            (wide && is_wide(ch) && !"、。，！？」』）ー".contains(ch)).then_some((2, 0))
        };
        if let Some((kind, gap)) = kind.filter(|_| before <= WIDTH) {
            let after = total - before - gap;
            let score = (after.saturating_sub(WIDTH), kind, before.max(after));
            if best.is_none_or(|(known, _, _)| score < known) {
                best = Some((score, i, i + gap));
            }
        }
        before += 1 + usize::from(is_wide(ch));
        wide = is_wide(ch);
    }
    best.map_or((text, ""), |(_, end, start)| (&text[..end], &text[start..]))
}

/// Whether the whole text is visible on the card.
fn fits(text: &str) -> bool {
    let (first, second) = rows(text);
    [first, second].iter().all(|row| row.len() <= ROOM && (!TWO_ROWS || width(row) <= WIDTH))
}

/// Text of the group: whole lines, as many as fit. The second value is how many lines did
/// not fit.
fn join(group: &[Cue]) -> (String, usize) {
    let mut text = String::new();
    let mut lost = 0;
    for cue in group.iter().filter(|cue| !cue.text.is_empty()) {
        if text.is_empty() {
            text.clone_from(&cue.text);
        } else if lost == 0 {
            let whole = text.len();
            text.push_str(" / ");
            text.push_str(&cue.text);
            if !fits(&text) {
                text.truncate(whole);
                lost = 1;
            }
        } else {
            lost += 1;
        }
    }
    (text, lost)
}

/// How awkward the group is: lower is better. `next` – the next line after it.
fn cost(group: &[Cue], start: f64, end: f64, next: Option<&Cue>) -> f64 {
    let lasts = end - start;
    let lines = group.iter().filter(|cue| !cue.text.is_empty()).count();
    let mut cost = 8.0 * join(group).1 as f64 + (READ - lasts).max(0.0).powi(2);
    if lines > 1 {
        cost += 0.6 * (lines - 1) as f64 + 0.15 * (lasts - 7.0).max(0.0).powi(2);
    }
    for (i, cue) in group.iter().enumerate().skip(1) {
        if cue.text.is_empty() {
            // The line hangs on during an instrumental break.
            cost += (0.15 * (group.get(i + 1).map_or(end, |next| next.at) - cue.at)).min(3.0);
        } else {
            // The line is visible before it is sung; after an instrumental break this is
            // more noticeable.
            cost += if group[i - 1].text.is_empty() { 0.3 } else { 0.05 } * (cue.at - start.max(group[i - 1].at));
        }
    }
    // It is better to put the boundary at the end of a sentence or at a pause than in the
    // middle of a phrase.
    if let (Some(last), Some(next)) = (group.last(), next) {
        if last.text.ends_with(['.', '!', '?', '…', '。', '！', '？']) || last.text.is_empty() || next.text.is_empty() {
            cost -= 0.4;
        } else if next.text.starts_with(char::is_lowercase) {
            cost += 0.3;
        }
        if next.at - last.at > 5.0 {
            cost -= 0.3;
        }
    }
    cost
}

/// Whether a line may be sent at `at`: the window including it must hold no more than `PLANNED` updates.
/// `sent` – from old to new.
pub fn allowed(sent: &[f64]) -> f64 {
    let quiet = sent.last().map_or(f64::MIN, |last| last + 1.0);
    if sent.len() < PLANNED { quiet } else { quiet.max(sent[sent.len() - PLANNED] + WINDOW) }
}

struct Step {
    cost: f64,
    /// Times of the last `PLANNED` updates including this one.
    sent: Vec<f64>,
    /// `(line, variant number)` we came from.
    from: Option<(usize, usize)>,
}

/// What to show now, at `now`, and what comes next and when. `sent` – previous updates without this one; all
/// times are from the start of the song.
pub fn plan(cues: &[Cue], now: f64, sent: &[f64]) -> (String, Vec<Cue>) {
    let first = cues.iter().rposition(|cue| cue.at <= now);
    // Before the first line – the same as an instrumental break.
    let mut song = vec![Cue { at: now, text: first.map(|i| cues[i].text.clone()).unwrap_or_default() }];
    song.extend_from_slice(&cues[first.map_or(0, |i| i + 1)..]);
    let end = song.last().map_or(now, |last| last.at) + READ + 1.0;

    let mut before: Vec<f64> = sent.iter().copied().chain([now]).collect();
    before.drain(..before.len().saturating_sub(PLANNED));
    let mut steps: Vec<Vec<Step>> = (0..song.len()).map(|_| Vec::new()).collect();
    steps[0].push(Step { cost: 0.0, sent: before, from: None });
    let mut finish: Option<(f64, (usize, usize))> = None;
    for i in 0..song.len() {
        steps[i].sort_by(|a, b| a.cost.total_cmp(&b.cost));
        steps[i].truncate(BEAM);
        let (done, rest) = steps.split_at_mut(i + 1);
        // The same history means the same future: keep the cheaper of such variants.
        let mut known: HashMap<(usize, Vec<u64>), usize> = HashMap::new();
        // The cost of a group does not depend on the variant: compute it once.
        let tail = if done[i].is_empty() { 0.0 } else { cost(&song[i..], song[i].at, end, None) };
        let mut costs: Vec<Option<f64>> = vec![None; song.len()];
        for (index, step) in done[i].iter().enumerate() {
            let (start, free) = (song[i].at, allowed(&step.sent));
            let last = step.cost + tail;
            if finish.is_none_or(|(best, _)| last < best) {
                finish = Some((last, (i, index)));
            }
            let mut fits = false;
            for j in i + 1..song.len() {
                let at = song[j].at;
                if fits && at - start > 14.0 {
                    break;
                }
                if at < free {
                    continue;
                }
                fits = true;
                let mut sent = step.sent.clone();
                sent.push(at);
                sent.drain(..sent.len().saturating_sub(PLANNED));
                let group = *costs[j].get_or_insert_with(|| cost(&song[i..j], start, at, Some(&song[j])));
                let next = Step { cost: step.cost + group, sent, from: Some((i, index)) };
                let key = (j, next.sent.iter().map(|t| t.to_bits()).collect());
                let list = &mut rest[j - i - 1];
                match known.get(&key) {
                    Some(&at) if list[at].cost <= next.cost => {}
                    Some(&at) => list[at] = next,
                    None => {
                        known.insert(key, list.len());
                        list.push(next);
                    }
                }
            }
        }
    }

    let mut starts = Vec::new();
    let mut at = finish.map(|(_, last)| last);
    while let Some((i, index)) = at {
        starts.push(i);
        at = steps[i][index].from;
    }
    starts.reverse();
    let text = |n: usize| join(&song[starts[n]..starts.get(n + 1).copied().unwrap_or(song.len())]).0;
    let shows = (1..starts.len()).map(|n| Cue { at: song[starts[n]].at, text: text(n) }).collect();
    (if starts.is_empty() { String::new() } else { text(0) }, shows)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real line times; letters of the same length instead of the words, kana for Japanese.
    fn song(name: &str) -> Vec<Cue> {
        let all: serde_json::Value = serde_json::from_str(include_str!("cues_timings.json")).unwrap();
        let lines: Vec<Line> = all[name].as_array().unwrap().iter().enumerate().map(|(i, row)| {
            let (t, bytes) = (row[0].as_f64().unwrap(), row[1].as_u64().unwrap() as usize);
            let mut text = format!("{i}");
            while text.len() < bytes {
                text.push(if name == "japanese" { 'あ' } else if text.len() % 6 == 5 && text.len() + 1 < bytes { ' ' } else { 'x' });
            }
            if bytes == 0 {
                text.clear();
            } else if row[2] == 1 {
                text.pop();
                text.push('.');
            }
            Line { t, text, words: Vec::new() }
        }).collect();
        cues(&lines)
    }

    /// All the texts shown with their times, from `now` to the end.
    fn shown(song: &[Cue], now: f64, sent: &[f64]) -> Vec<Cue> {
        let (text, rest) = plan(song, now, sent);
        [Cue { at: now, text }].into_iter().chain(rest).collect()
    }

    fn most_in_window(sent: &[f64]) -> usize {
        (0..sent.len()).map(|i| sent[i..].iter().take_while(|t| **t < sent[i] + WINDOW).count()).max().unwrap_or(0)
    }

    struct Seen {
        /// How many seconds in a row the line being sung was not on screen.
        stale: f64,
        /// The greatest delay of a line that was shown after all.
        late: f64,
        never: usize,
        lines: usize,
    }

    fn watch(song: &[Cue], shows: &[Cue]) -> Seen {
        let mut seen = Seen { stale: 0.0, late: 0.0, never: 0, lines: 0 };
        let mut stale = 0.0;
        for (i, cue) in song.iter().enumerate().filter(|(_, cue)| cue.at >= shows[0].at) {
            let until = song.get(i + 1).map_or(cue.at + READ, |next| next.at);
            if cue.text.is_empty() {
                continue;
            }
            seen.lines += 1;
            let has = |show: &Cue| show.text.split(" / ").any(|part| part == cue.text);
            let first = shows.iter().enumerate().filter(|(n, show)| has(show) && shows.get(n + 1).is_none_or(|next| next.at > cue.at) && show.at < until).map(|(_, show)| show.at).next();
            match first {
                Some(at) => {
                    let late = (at - cue.at).max(0.0);
                    seen.late = f64::max(seen.late, late);
                    stale = f64::max(stale + late, 0.0);
                    seen.stale = f64::max(seen.stale, stale);
                    stale = 0.0;
                }
                None => {
                    seen.never += 1;
                    stale += until - cue.at;
                    seen.stale = f64::max(seen.stale, stale);
                }
            }
        }
        seen
    }

    #[test]
    fn real_songs_stay_in_budget_and_never_stall() {
        for (name, stale, never) in [("rap", 7.0, 75), ("ballad", 0.0, 0), ("uneven", 4.5, 5), ("japanese", 0.0, 0)] {
            let song = song(name);
            let shows = shown(&song, 0.0, &[]);
            let sent: Vec<f64> = shows.iter().map(|show| show.at).collect();
            let seen = watch(&song, &shows);
            assert!(most_in_window(&sent) <= PLANNED, "{name}: {}", most_in_window(&sent));
            assert_eq!(seen.late, 0.0, "{name}");
            assert!(seen.stale <= stale, "{name}: чуже на екрані {:.1} с", seen.stale);
            assert!(seen.never <= never, "{name}: не показано {} із {}", seen.never, seen.lines);
        }
    }

    fn at(list: &[(f64, &str)]) -> Vec<Cue> {
        list.iter().map(|(at, text)| Cue { at: *at, text: text.to_string() }).collect()
    }

    #[test]
    fn slow_lines_go_one_by_one_exactly_on_time() {
        let song = at(&[(0.0, "a"), (5.0, "b"), (10.5, "c"), (16.0, "d"), (21.0, "e"), (27.0, "f")]);
        assert_eq!(shown(&song, 0.0, &[]), song);
    }

    #[test]
    fn short_lines_are_joined_into_even_groups() {
        let song: Vec<Cue> = (0..24).map(|i| Cue { at: f64::from(i) * 2.5, text: format!("рядок {i}") }).collect();
        let shows = shown(&song, 0.0, &[]);
        assert!(shows.windows(2).all(|pair| (4.9..=7.6).contains(&(pair[1].at - pair[0].at))), "{shows:?}");
        assert_eq!(shows[0].text, "рядок 0 / рядок 1");
    }

    #[test]
    fn a_group_ends_with_the_sentence() {
        let song = at(&[(0.0, "One"), (2.6, "ends here."), (5.2, "Two"), (7.8, "goes on"), (10.4, "to here."), (13.0, "Three"), (15.6, "and so.")]);
        let shows = shown(&song, 0.0, &[]);
        assert_eq!(shows[0].text, "One / ends here.");
        assert!(shows.iter().any(|show| show.text.ends_with("to here.")), "{shows:?}");
    }

    #[test]
    fn whatever_was_sent_before_counts() {
        // The track has just changed and the button appeared: three updates in two seconds.
        let song = song("rap");
        for (now, sent) in [(30.0, vec![28.0, 29.0]), (100.0, vec![81.0, 85.0, 90.0, 99.0]), (200.0, vec![181.0, 198.0, 199.0])] {
            let shows = shown(&song, now, &sent);
            let all: Vec<f64> = sent.iter().copied().chain(shows.iter().map(|show| show.at)).collect();
            assert!(most_in_window(&all) <= PLANNED + 1);
            // The plan itself leaves a reserve in every window.
            assert!(shows[1..].iter().all(|show| all.iter().filter(|t| **t > show.at - WINDOW && **t <= show.at).count() <= PLANNED));
        }
    }

    #[test]
    fn an_instrumental_gap_brings_the_title_back() {
        let line = |t: f64, text: &str| Line { t, text: text.into(), words: Vec::new() };
        let song = cues(&[line(10.0, "a"), line(14.0, "a"), line(18.0, "b"), line(50.0, "c"), line(56.0, "♪"), line(70.0, "d")]);
        assert_eq!(song, at(&[(10.0, "a"), (18.0, "b"), (26.0, ""), (50.0, "c"), (56.0, ""), (70.0, "d")]));
        let shows = shown(&song, 0.0, &[]);
        assert_eq!(shows, [at(&[(0.0, "")]), song].concat());
    }

    #[test]
    fn long_lines_are_never_cut_in_the_middle() {
        let long = "ї".repeat(50);
        let song: Vec<Cue> = (0..8).map(|i| Cue { at: f64::from(i) * 2.0, text: format!("{long}{i}") }).collect();
        assert!(shown(&song, 0.0, &[]).iter().all(|show| show.text.len() == 101));
    }

    #[test]
    fn a_pair_or_a_long_line_takes_two_rows() {
        assert_eq!(rows("Эй, господи, mamma mia (а-а) / Просто дурки мало"), ("Эй, господи, mamma mia (а-а)", "Просто дурки мало"));
        assert_eq!(rows("короткий рядок"), ("короткий рядок", ""));
        // Three song lines: split where the halves are more even.
        assert_eq!(rows("раз / два / і ще один довший рядок"), ("раз / два", "і ще один довший рядок"));
        assert_eq!(rows("Is this the real life, is this just fantasy, caught in"), ("Is this the real life, is", "this just fantasy, caught in"));
        // The first line does not fit alone, but does together with the second.
        let (first, second) = rows("one two three four five six seven eight nine ten / eleven twelve");
        assert!(width(first) <= WIDTH && width(second) <= WIDTH && second.ends_with("/ eleven twelve"), "{first} | {second}");
        // Without spaces we split between characters, not inside one; punctuation does not
        // start a line.
        let (first, second) = rows("夜に駆ける夜に駆ける夜に駆ける夜に駆ける夜に駆ける");
        assert_eq!((width(first) + width(second), width(first).abs_diff(width(second)) <= 2), (50, true));
        assert!(!rows(&"あああ、".repeat(8)).1.starts_with('、'));
        // Too long even for two: the first is full, Discord cuts the rest.
        let (first, second) = rows("слово слово слово слово слово слово слово слово слово слово слово слово слово слово слово слово");
        assert_eq!((width(first), width(second)), (41, 53));
        let solid = "x".repeat(60);
        assert_eq!(rows(&solid), (solid.as_str(), ""));
    }

    #[test]
    fn a_group_holds_only_what_is_visible() {
        // 30 + 30 letters make two card lines; a third line is no longer visible, though
        // the bytes suffice.
        let line = |ch: char| ch.to_string().repeat(30);
        let group: Vec<Cue> = ['a', 'b', 'c'].into_iter().map(|ch| Cue { at: 0.0, text: line(ch) }).collect();
        assert_eq!(join(&group), (format!("{} / {}", line('a'), line('b')), 1));
    }
}
