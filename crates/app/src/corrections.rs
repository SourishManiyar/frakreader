//! What the user has put right in a paper, in words, and the list of all that. It takes the place of
//! the lists in the panel on the right. Only the rows in view become widgets.

use frakreader_analysis::correct::{Corrected, Why, find, is_same_place};
use frakreader_analysis::usages;
use frakreader_model::{Aim, Anchor, Change, Correction, Index, Place, Proof, ThingKind, Was};
use iced::widget::{button, column, container, row, scrollable, space, text};
use iced::{Center, Element, Fill, Padding};

use crate::lines;
use crate::needs::in_view;
use crate::style::{Icon, Style};
use crate::viewer::Message;

pub const ID: &str = "corrections";
const SIDE: f32 = 12.0;
const ANEW: f32 = 26.0;
/// The sizes of the letters.
const SENTENCE: f32 = 13.0;
const REASON: f32 = 12.0;

/// Why a correction was not applied, as the end of a sentence.
pub fn why(why: Why) -> &'static str {
    match why {
        Why::NotThere => "what it is about does not stand there any more",
        Why::Unsure => "it is not certain what it is about",
        Why::EndsBefore => "it would end before it begins",
        Why::Itself => "a result does not depend on itself",
        Why::NotSaved => {
            "the paper has a password, so it was not saved which part of the other paper is meant"
        }
    }
}

/// What something is called, also if it is not there any more.
fn name(index: &Index, anchor: &Anchor) -> String {
    if let Ok(aim) = find(index, anchor, false) {
        return cited(index, &aim);
    }
    let page = anchor.place.page + 1;
    let Some(what) = &anchor.what else {
        return format!("something on page {page}");
    };
    let named = |name: &str| format!("{name} {}", what.label).trim().to_owned();
    match what.kind {
        None if what.label.is_empty() => format!("a paper on page {page}"),
        None => format!("[{}]", what.label),
        Some(ThingKind::Equation) => format!("Equation ({})", what.label),
        Some(ThingKind::Item) => format!("Part ({})", what.label),
        Some(ThingKind::Section) if what.name.is_empty() => named("Section"),
        Some(_) => named(&what.name),
    }
}

fn cited(index: &Index, aim: &Aim) -> String {
    let name = usages::name(index, aim);
    name.strip_prefix("Reference [")
        .map(|label| format!("[{label}"))
        .unwrap_or(name)
}

fn with_part(name: &str, part: &str) -> String {
    match name.strip_suffix(']') {
        _ if part.is_empty() => name.to_owned(),
        Some(label) => format!("{label}, {part}]"),
        None if part.starts_with('(') => format!("{name}{part}"),
        None => format!("{name}, {part}"),
    }
}

/// A correction in a sentence: "The proof on page 12 proves Lemma 3.2".
pub fn sentence(index: &Index, change: &Change) -> String {
    let page = |place: &Place| place.page + 1;
    let names = |of: &[Anchor]| {
        let names: Vec<String> = of.iter().map(|of| name(index, of)).collect();
        match names.as_slice() {
            [first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
            names => names.concat(),
        }
    };
    match change {
        Change::Proof { at, of } if of.is_empty() => {
            format!("What begins on page {} is no proof", page(at))
        }
        Change::Proof { at, of } => format!("The proof on page {} proves {}", page(at), names(of)),
        Change::ProofEnd { at, end } => {
            let is_it = |proof: &&Proof| is_same_place(&[proof.start], &[*at]);
            let of = index
                .proofs
                .iter()
                .find(is_it)
                .map_or(&[][..], |own| &own.of);
            let of: Vec<_> = of.iter().map(|of| cited(index, &Aim::Thing(*of))).collect();
            let proof = match of.as_slice() {
                [] => format!("The proof on page {}", page(at)),
                of => format!("The proof of {}", of.join(", ")),
            };
            format!("{proof} ends on page {}", page(end))
        }
        Change::NewProof { at, of, .. } => {
            format!("The proof of {} is on page {}", names(of), page(at))
        }
        Change::StatementEnd { of, end } => {
            format!("{} ends on page {}", name(index, of), page(end))
        }
        Change::Need {
            of,
            on,
            part,
            needed,
        } => {
            let on = with_part(&name(index, on), part.as_deref().unwrap_or_default());
            let needs = if *needed { "needs" } else { "does not need" };
            format!("{} {needs} {on}", name(index, of))
        }
        Change::Reference {
            places,
            was,
            to,
            part,
            quote,
        } => {
            let words = match (quote, was) {
                (Some(quote), _) => quote.words.split_whitespace().collect::<Vec<_>>().join(" "),
                (None, Was::Reference(text)) => text.clone(),
                _ => String::new(),
            };
            let words = if words.is_empty() {
                "The reference".to_owned()
            } else {
                format!("“{words}”")
            };
            let page = places.first().map_or(0, page);
            match to {
                None => format!("{words} on page {page} is no reference"),
                Some(to) => {
                    let to = with_part(&name(index, to), part);
                    format!("{words} on page {page} leads to {to}")
                }
            }
        }
    }
}

/// What is done in the list, with corrections by when they were made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InCorrections {
    Go(i64),
    TakeBack(i64),
    /// Makes one anew that was not applied.
    Again(i64),
    /// Takes all back, once the user has said so again.
    All,
    /// They stay after all.
    Keep,
}

/// In the order in which they are listed: first those that were not applied, each with the reason, then
/// the others, the last one first.
pub fn listed<'a>(
    corrections: &'a [Correction],
    corrected: Option<&Corrected>,
) -> Vec<(&'a Correction, Option<Why>)> {
    let failed = corrected.map_or(&[][..], |corrected| &corrected.failed);
    let why = |own: &Correction| {
        let mut failed = failed.iter();
        failed
            .find(|(made, _)| *made == own.made)
            .map(|(_, why)| *why)
    };
    let mut all: Vec<_> = corrections
        .iter()
        .rev()
        .map(|own| (own, why(own)))
        .collect();
    all.sort_by_key(|(_, why)| why.is_none());
    all
}

/// How high the sentence of a row is, and the reason below it with the way to make it anew.
#[derive(Clone, Copy)]
struct Heights {
    sentence: f32,
    reason: f32,
}

impl Heights {
    fn new(style: &Style, sentence: &str, why: Option<Why>, width: f32) -> Self {
        let room = width - 2.0 * SIDE - 6.0;
        let high = |words: &str, size: f32, room: f32| {
            let size = style.letters(size);
            lines::count(style.font, words, size, room) as f32 * (size * 1.3).ceil()
        };
        // Without the space around the words.
        let room = room - 12.0;
        let beside = room - style.small_side() - 2.0;
        Self {
            sentence: high(sentence, SENTENCE, beside) + 14.0,
            reason: why.map_or(0.0, |why| {
                high(&reason(why), REASON, room) + style.height(ANEW) + 8.0
            }),
        }
    }
}

fn reason(why: Why) -> String {
    format!("Not applied: {}.", self::why(why))
}

/// Whether what can be done with all of them has no room beside the title.
fn is_narrow(style: &Style, width: f32) -> bool {
    width < style.letters(260.0)
}

/// The space for the rows of a list that is not empty, in a panel of this size.
fn rows_height(style: &Style, (width, height): (f32, f32)) -> f32 {
    let lines = if is_narrow(style, width) { 2.0 } else { 1.0 };
    (height - style.head() * lines).max(1.0)
}

/// The words of each row, how high its parts are, and the top of each with the end of the last one.
fn laid_out(
    style: &Style,
    index: &Index,
    rows: &[(&Correction, Option<Why>)],
    width: f32,
) -> (Vec<String>, Vec<Heights>, Vec<f32>) {
    let mut all = (Vec::new(), Vec::new(), vec![0.0]);
    let mut top = 0.0;
    for (own, why) in rows {
        let words = sentence(index, &own.change);
        let heights = Heights::new(style, &words, *why, width);
        top += heights.sentence + heights.reason;
        all.0.push(words);
        all.1.push(heights);
        all.2.push(top);
    }
    all
}

/// Where to scroll so that a row can be seen, if it cannot.
pub fn scroll_to_show(
    style: &Style,
    index: &Index,
    rows: &[(&Correction, Option<Why>)],
    row: usize,
    offset: f32,
    size: (f32, f32),
) -> Option<f32> {
    let (_, _, tops) = laid_out(style, index, rows, size.0);
    crate::needs::scroll_to_show(&tops, row, offset, rows_height(style, size))
}

/// The list. It fills a panel of this size.
pub fn view<'a>(
    style: &Style,
    index: Option<&Index>,
    rows: &[(&Correction, Option<Why>)],
    offset: f32,
    (width, height): (f32, f32),
    is_asking: bool,
    keyboard: Option<usize>,
) -> Element<'a, Message> {
    let act = |action| Message::InCorrections(action);
    let title = match rows.len() {
        0 => "Corrections".to_owned(),
        count => format!("Corrections {count}"),
    };
    let narrow = is_narrow(style, width) && !rows.is_empty();
    let word = |label: &'static str, action| {
        let label = style.text(label).color(style.colours.accent);
        let word = button(label.wrapping(text::Wrapping::None))
            .on_press(act(action))
            .padding(style.around_word(14.0, if narrow { 6.0 } else { 8.0 }))
            .style(style.plain(false));
        style.reached(word, true)
    };
    let title = match (is_asking, narrow) {
        (true, false) => style.text("Take all of them back?"),
        (true, true) => style.text("All of them?"),
        (false, _) => style.strong(title),
    };
    let title = title.size(style.letters(if narrow { 12.5 } else { 14.0 }));
    let title = container(title.wrapping(text::Wrapping::None))
        .width(Fill)
        .clip(true);
    let all = if is_asking {
        row![
            word("Take back", InCorrections::All),
            word("Keep", InCorrections::Keep)
        ]
    } else {
        row![].push((!rows.is_empty()).then(|| word("Take back all", InCorrections::All)))
    };
    let line = |content: iced::widget::Row<'a, Message>| {
        let content = content.align_y(Center);
        container(content)
            .padding([0.0, SIDE])
            .height(style.head())
            .align_y(Center)
    };
    let head = if narrow {
        // The words begin below the title.
        let all = container(all).padding(Padding::ZERO.left(-6.0));
        column![line(row![title]), line(row![all])]
    } else {
        column![line(row![title, all])]
    };
    let (Some(index), false) = (index, rows.is_empty()) else {
        let words = if index.is_none() {
            "The paper is still being read."
        } else {
            "Nothing was put right in this paper. The buttons with three dots beside a proof, in \
             the rows of what a result needs and in the box of a reference do that."
        };
        let note = container(style.note(words)).padding([4.0, SIDE + 2.0]);
        return column![head, note].into();
    };
    let height = rows_height(style, (width, height));
    let (sentences, heights, tops) = laid_out(style, index, rows, width);
    let shown = in_view(&tops, offset, height);
    let (above, below) = (tops[shown.start], tops[rows.len()] - tops[shown.end]);
    let rows = shown.map(|at| {
        let (own, why) = rows[at];
        let words = sentences[at].clone();
        let row = correction_row(&style.without_keys(), words, own.made, why, heights[at]);
        container(style.list_row(row, keyboard == Some(at)))
            .height(tops[at + 1] - tops[at])
            .width(Fill)
            .padding(Padding {
                left: SIDE - 6.0,
                right: SIDE,
                ..Padding::ZERO
            })
            .clip(true)
            .into()
    });
    let list = column![space().height(above)]
        .extend(rows)
        .push(space().height(below));
    let list = scrollable(list.width(Fill))
        .id(ID)
        .width(Fill)
        .height(Fill)
        .on_scroll(|viewport| Message::PanelScrolled(viewport.absolute_offset().y))
        .style(style.scroll());
    column![head, list].into()
}

fn correction_row<'a>(
    style: &Style,
    words: String,
    made: i64,
    why: Option<Why>,
    heights: Heights,
) -> Element<'a, Message> {
    let act = |action| Message::InCorrections(action);
    let words = style.text(words).size(style.letters(SENTENCE));
    let go = button(container(words).center_y(Fill))
        .on_press(act(InCorrections::Go(made)))
        .padding([2, 6])
        .width(Fill)
        .height(heights.sentence)
        .clip(true)
        .style(style.plain(false));
    let back = Some(act(InCorrections::TakeBack(made)));
    let back = style.small_button(Icon::Trash, "Take it back (Delete)", back, false);
    let first = row![go, back].spacing(2).align_y(Center);
    let Some(why) = why else {
        return first.into();
    };
    let reason = style.note(self::reason(why)).size(style.letters(REASON));
    let again = style.text("Make anew…").color(style.colours.accent);
    let again = again
        .size(style.letters(SENTENCE))
        .wrapping(text::Wrapping::None);
    let again = button(container(again).center_y(Fill))
        .on_press(act(InCorrections::Again(made)))
        .padding([0, 6])
        .height(style.height(ANEW))
        .style(style.plain(false));
    column![first, container(reason).padding([0, 6]), again].into()
}

#[cfg(test)]
mod tests {
    use frakreader_analysis::correct::anchor;
    use frakreader_model::{Identity, Quote};

    use super::*;
    use crate::needs::tests::index;

    #[test]
    fn each_kind_has_a_sentence() {
        let index = index();
        let lemma = |thing| anchor(&index, &Aim::Thing(thing)).unwrap();
        let paper = anchor(&index, &Aim::Entry(0)).unwrap();
        let (at, end) = (index.proofs[1].start, index.proofs[2].end);
        let need = |on: &Anchor, part: &str, needed| Change::Need {
            of: lemma(0),
            on: on.clone(),
            part: Some(part.into()),
            needed,
        };
        let reference = |to, part: &str| Change::Reference {
            places: vec![at],
            was: Was::Reference("Lemma 7".into()),
            to,
            part: part.into(),
            quote: None,
        };
        let quoted = Change::Reference {
            places: vec![at],
            was: Was::Words,
            to: Some(lemma(1)),
            part: String::new(),
            quote: Some(Quote {
                words: "the\nabove".into(),
                ..Quote::default()
            }),
        };
        let of = vec![lemma(1), lemma(3), lemma(4)];
        for (change, words) in [
            (
                Change::Proof { at, of: Vec::new() },
                "What begins on page 2 is no proof",
            ),
            (
                Change::Proof { at, of },
                "The proof on page 2 proves Lemma 2, Lemma 3 and Lemma 4",
            ),
            (
                Change::ProofEnd { at, end },
                "The proof of Lemma 2 ends on page 3",
            ),
            (
                Change::NewProof {
                    at,
                    of: vec![lemma(1)],
                    end,
                },
                "The proof of Lemma 2 is on page 2",
            ),
            (
                Change::StatementEnd { of: lemma(0), end },
                "Lemma 1 ends on page 3",
            ),
            (need(&lemma(2), "", true), "Lemma 1 needs Equation (4.1)"),
            (
                need(&paper, "Theorem 5", false),
                "Lemma 1 does not need [12, Theorem 5]",
            ),
            (reference(None, ""), "“Lemma 7” on page 2 is no reference"),
            (
                reference(Some(lemma(3)), "(ii)"),
                "“Lemma 7” on page 2 leads to Lemma 3(ii)",
            ),
            (quoted, "“the above” on page 2 leads to Lemma 2"),
        ] {
            assert_eq!(sentence(&index, &change), words);
            // Of a paper with a password no more is known than the places. Those lead to the same.
            let bare = sentence(&index, &change.without_text());
            assert!(!bare.is_empty() && !bare.contains("something"), "{bare}");
        }
        // What is not there any more keeps its name, as far as that was saved.
        let mut gone = lemma(3);
        gone.place.page = 7;
        let sentence_of = |of: Anchor| sentence(&index, &Change::StatementEnd { of, end });
        assert_eq!(sentence_of(gone.clone()), "Lemma 3 ends on page 3");
        gone.what = None;
        assert_eq!(sentence_of(gone), "something on page 8 ends on page 3");
    }

    #[test]
    fn those_that_were_not_applied_come_first_and_then_the_last_one() {
        let index = std::sync::Arc::new(index());
        let at = index.proofs[1].start;
        let all: Vec<Correction> = (0..4)
            .map(|made| Correction {
                made,
                change: Change::Proof { at, of: Vec::new() },
            })
            .collect();
        let corrected = Corrected {
            index,
            failed: vec![(1, Why::NotThere)],
            replaced: Vec::new(),
        };
        let listed = listed(&all, Some(&corrected));
        let order: Vec<_> = listed.iter().map(|(own, why)| (own.made, *why)).collect();
        let wanted = [(1, Some(Why::NotThere)), (3, None), (2, None), (0, None)];
        assert_eq!(order, wanted);
    }

    #[test]
    fn a_sentence_gets_the_lines_that_it_needs() {
        let words = "The proof of Lemma 2 ends on page 3";
        let style = Style::new(&crate::prefs::Prefs::default(), None);
        let of = |why, width| Heights::new(&style, words, why, width);
        assert!(of(None, 180.0).sentence > of(None, 400.0).sentence);
        assert_eq!(of(None, 400.0).reason, 0.0);
        assert!(of(Some(Why::NotThere), 400.0).reason > of(None, 400.0).sentence);
        assert!(reason(Why::Unsure).starts_with("Not applied: it is not certain"));
        assert_eq!(
            [180.0, 400.0].map(|width| is_narrow(&style, width)),
            [true, false]
        );
    }

    #[test]
    fn what_is_gone_is_named_as_it_was() {
        let index = index();
        let gone = |kind, called: &str, label: &str| {
            let what = Some(Identity {
                kind,
                name: called.into(),
                label: label.into(),
            });
            let mut place = index.proofs[0].start;
            place.page = 40;
            name(&index, &Anchor { place, what })
        };
        use ThingKind::{Equation, Item, Result, Section};
        assert_eq!(gone(Some(Result), "Lemma", "9.1"), "Lemma 9.1");
        assert_eq!(gone(Some(Equation), "", "9.1"), "Equation (9.1)");
        assert_eq!(gone(Some(Item), "", "ii"), "Part (ii)");
        assert_eq!(gone(Some(Section), "", "9"), "Section 9");
        assert_eq!(gone(Some(Section), "Appendix", "B"), "Appendix B");
        assert_eq!(gone(None, "adler", "77"), "[77]");
        assert_eq!(gone(None, "adler", ""), "a paper on page 41");
        assert_eq!(with_part("Lemma 3", "(ii)"), "Lemma 3(ii)");
        assert_eq!(with_part("Lemma 3", "first part"), "Lemma 3, first part");
        assert_eq!(with_part("[12]", "(2.1)"), "[12, (2.1)]");
        assert_eq!(with_part("[12]", ""), "[12]");
    }
}
