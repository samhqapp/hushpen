//! The text while it is read: what was read is gray, the sentence that sounds has a mark, and the
//! text scrolls along with the voice. A click on a sentence reads on from there. A text may be
//! 1 MB, so only the paragraphs on screen are drawn.

use super::ReadAloud;
use crate::hook;
use crate::motion;
use crate::theme::{self, Palette, READER, StyledType as _, size, space};
use crate::ui::FADE_DEPTH;
use gpui_kit::{
    AnyElement, App, Bounds, Entity, HighlightStyle, Hsla, InteractiveElement as _,
    InteractiveText, IntoElement, ListAlignment, ListOffset, ListState, ParentElement as _, Pixels,
    SharedString, StatefulInteractiveElement as _, Styled as _, StyledText, TestSupportExt as _,
    TextLayout, Window, canvas, div, fill, linear_color_stop, linear_gradient, list, point, px,
    size as area,
};
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

/// A longer line of text is drawn in parts of about this many bytes, cut between sentences.
const MOST_BYTES: usize = 4_000;
/// The space after an empty line of the text.
const GAP: f32 = 14.0;
/// How far the mark reaches past its words, and how round its corners are.
const MARK_REACH: f32 = 3.0;
const MARK_RADIUS: f32 = 5.0;
/// The room the sentence keeps to the top and the bottom edge.
const MARGIN: f32 = 2.0 * FADE_DEPTH;

/// One line of the text, or a part of a long one.
#[derive(Debug, PartialEq, Eq)]
struct Paragraph {
    /// Its place in the text, in bytes.
    place: Range<usize>,
    /// The sentences in it, by their place in the list of all.
    sentences: Range<usize>,
    /// An empty line follows.
    gap: bool,
}

fn paragraphs(text: &str, sentences: &[Range<usize>]) -> Vec<Paragraph> {
    let mut all: Vec<Paragraph> = Vec::new();
    let mut line_end = 0;
    for (at, sentence) in sentences.iter().enumerate() {
        let between = &text[line_end.min(sentence.start)..sentence.start];
        let lines = between.matches('\n').count();
        if let Some(last) = all.last_mut()
            && lines == 0
            && sentence.end - last.place.start <= MOST_BYTES
        {
            last.place.end = sentence.end;
            last.sentences.end = at + 1;
        } else {
            if let Some(last) = all.last_mut() {
                last.gap = lines > 1;
            }
            all.push(Paragraph {
                place: sentence.clone(),
                sentences: at..at + 1,
                gap: false,
            });
        }
        line_end = sentence.end;
    }
    all
}

/// Where the marked sentence was drawn.
#[derive(Debug, Clone, Copy)]
struct Mark {
    sentence: usize,
    top: Pixels,
    bottom: Pixels,
}

#[derive(Default)]
pub(super) struct Reader {
    /// The text the paragraphs are of.
    text: SharedString,
    paragraphs: Rc<Vec<Paragraph>>,
    list: Option<ListState>,
    /// The sentence the view last went along with.
    at: Option<usize>,
    /// The next sentence comes into view, wherever the reader has scrolled.
    pub follow: bool,
    /// The sentence changed, and its place is not measured yet.
    measure: bool,
    mark: Rc<Cell<Option<Mark>>>,
    /// How far the text has to scroll along, and how far it has.
    goal: f32,
    gone: f32,
}

impl Reader {
    /// Takes the text of the read, and scrolls along to `sentence` while the reader looks at the
    /// place that is read.
    fn prepare(
        &mut self,
        text: &str,
        sentences: &[Range<usize>],
        sentence: Option<usize>,
        window: &mut Window,
        cx: &mut App,
    ) -> ListState {
        if self.list.is_none() || self.text.as_ref() != text {
            self.text = text.to_owned().into();
            self.paragraphs = Rc::new(paragraphs(text, sentences));
            let state = ListState::new(self.paragraphs.len(), ListAlignment::Top, px(400.0));
            self.list = Some(state);
            (self.at, self.follow) = (None, true);
            (self.goal, self.gone) = (0.0, 0.0);
        }
        let list = self.list.clone().unwrap_or_else(|| {
            unreachable!("the list of the text was just made");
        });
        let view = list.viewport_bounds();
        // Where the mark of the last frame was. A paragraph off the screen draws none.
        let seen = self.mark.take();
        if sentence != self.at {
            let in_view =
                seen.is_some_and(|mark| mark.bottom > view.top() && mark.top < view.bottom());
            self.at = sentence;
            if in_view || self.follow {
                self.measure = true;
                let item = sentence.and_then(|at| {
                    let holds = |each: &Paragraph| each.sentences.contains(&at);
                    self.paragraphs.iter().position(holds)
                });
                if let Some(item) = item
                    && (list.item_is_above_viewport(item) == Some(true)
                        || list.item_is_below_viewport(item).unwrap_or(true))
                    && view.size.height > px(0.0)
                {
                    list.scroll_to(ListOffset {
                        item_ix: item,
                        offset_in_item: px(0.0),
                    });
                }
                window.request_animation_frame();
            }
        } else if self.measure
            && let Some(mark) = seen.filter(|mark| Some(mark.sentence) == sentence)
        {
            (self.measure, self.follow) = (false, false);
            let (top, bottom) = (view.top() + px(MARGIN), view.bottom() - px(MARGIN));
            let away = if mark.top < top || mark.bottom - mark.top > bottom - top {
                mark.top - top
            } else {
                (mark.bottom - bottom).max(px(0.0))
            };
            self.goal = self.gone + f32::from(away);
        }
        let gone = motion::toward("read.follow", self.goal, motion::CALM, window, cx);
        if gone != self.gone {
            list.scroll_by(px(gone - self.gone));
            self.gone = gone;
        }
        list
    }
}

/// The text of the read, as high as there is room.
pub(super) fn render(read: &Entity<ReadAloud>, window: &mut Window, cx: &mut App) -> AnyElement {
    let palette = theme::palette(cx);
    let (list_state, paragraphs, text, mark) = read.update(cx, |me, cx| {
        let sentence = me.marked();
        let Some(audio) = &me.read.audio else {
            return (
                ListState::new(0, ListAlignment::Top, px(0.0)),
                Rc::default(),
                SharedString::default(),
                Rc::default(),
            );
        };
        let (text, sentences) = (&audio.request.text, &audio.pieces.sentences);
        let reader = &mut me.reader;
        let state = reader.prepare(text, sentences, sentence, window, cx);
        let reader = &me.reader;
        (
            state,
            Rc::clone(&reader.paragraphs),
            reader.text.clone(),
            Rc::clone(&reader.mark),
        )
    });
    let read = read.clone();
    let rows = list(list_state.clone(), move |at, _, cx| {
        let Some(each) = paragraphs.get(at) else {
            return div().into_any_element();
        };
        let me = read.read(cx);
        let sentence = me.marked();
        let sentences = me
            .read
            .audio
            .as_ref()
            .and_then(|audio| audio.pieces.sentences.get(each.sentences.clone()))
            .unwrap_or_default();
        let marked = sentence.and_then(|now| {
            let here = now.checked_sub(each.sentences.start)?;
            sentences.get(here).map(|place| (now, place.clone()))
        });
        let inside =
            |place: &Range<usize>| place.start - each.place.start..place.end - each.place.start;
        // What was read before the sentence that sounds.
        let gray = match &marked {
            Some((_, place)) => place.start - each.place.start,
            None if sentence.is_some_and(|now| now >= each.sentences.end) => each.place.len(),
            None => 0,
        };
        let tone = HighlightStyle {
            // A highlight mixes with the color under it, so the gray has to cover it.
            color: Some(Hsla::from(palette.group).blend(palette.label_secondary.into())),
            ..HighlightStyle::default()
        };
        let words = SharedString::from(text[each.place.clone()].to_owned());
        let styled =
            StyledText::new(words.clone()).with_highlights((gray > 0).then_some((0..gray, tone)));
        let layout = styled.layout().clone();
        let picked = {
            let (read, first) = (read.clone(), each.sentences.start);
            move |at: usize, _: &mut Window, cx: &mut App| {
                read.update(cx, |read, cx| read.read_from(first + at, cx))
            }
        };
        let id = hook::indexed("read", "paragraph", at);
        div()
            .id(id.clone())
            .test_support()
            .aria_label(words.clone())
            .relative()
            .w_full()
            .px(px(size::ROW_PADDING))
            .pt(px(if at == 0 { space::LG } else { 0.0 }))
            .pb(px(if at + 1 == paragraphs.len() {
                space::XXL
            } else if each.gap {
                GAP
            } else {
                0.0
            }))
            .text_token(READER)
            .text_color(palette.label)
            .children(marked.map(|(now, place)| {
                sentence_mark(
                    palette,
                    layout,
                    words,
                    now,
                    inside(&place),
                    Rc::clone(&mark),
                )
            }))
            .child(
                InteractiveText::new(SharedString::from(format!("{id}.text")), styled)
                    .on_click(sentences.iter().map(inside).collect(), picked),
            )
            .into_any_element()
    });
    div()
        .id(hook::id("read", "reader"))
        .test_support()
        .relative()
        .size_full()
        .child(rows.size_full())
        .child(edges(list_state, palette.group))
        .into_any_element()
}

/// The fill behind the sentence `place` of a paragraph, line by line.
fn sentence_mark(
    palette: Palette,
    layout: TextLayout,
    words: SharedString,
    sentence: usize,
    place: Range<usize>,
    mark: Rc<Cell<Option<Mark>>>,
) -> impl IntoElement {
    let depth = if palette.appearance.is_dark() {
        0.3
    } else {
        0.13
    };
    let tone: Hsla = theme::faded(palette.accent_mark, depth).into();
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let lines = lines(&layout, &words, place);
            let (Some(first), Some(last)) = (lines.first(), lines.last()) else {
                return;
            };
            mark.set(Some(Mark {
                sentence,
                top: first.top(),
                bottom: last.bottom(),
            }));
            for line in lines {
                let inset = (line.size.height * 0.07).floor();
                let quad = Bounds::new(
                    point(line.left() - px(MARK_REACH), line.top() + inset),
                    area(
                        line.size.width + px(2.0 * MARK_REACH),
                        line.size.height - inset * 2.0,
                    ),
                );
                window.paint_quad(fill(quad, tone).corner_radii(px(MARK_RADIUS)));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_0()
}

/// The place of each line of `place`, without the spaces at its ends.
fn lines(layout: &TextLayout, words: &str, place: Range<usize>) -> Vec<Bounds<Pixels>> {
    let (text, height) = (layout.bounds(), layout.line_height());
    let mut lines: Vec<Bounds<Pixels>> = Vec::new();
    for (at, letter) in words[place.clone()].char_indices() {
        if letter.is_whitespace() {
            continue;
        }
        let at = place.start + at;
        // The end of a letter is always on its own line; its start may count to the line before.
        let Some(end) = layout.position_for_index(at + letter.len_utf8()) else {
            continue;
        };
        if let Some(line) = lines.last_mut().filter(|line| line.top() == end.y) {
            line.size.width = end.x - line.left();
            continue;
        }
        let left = layout
            .position_for_index(at)
            .filter(|start| start.y == end.y)
            .map_or(text.left(), |start| start.x);
        lines.push(Bounds::new(point(left, end.y), area(end.x - left, height)));
    }
    lines
}

/// The more-content edges of the text, as on every scroll area.
fn edges(state: ListState, surface: impl Into<Hsla>) -> impl IntoElement {
    let solid: Hsla = surface.into();
    let clear = Hsla { a: 0.0, ..solid };
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let view = state.viewport_bounds();
            let depth = px(FADE_DEPTH).min(view.size.height / 2.0);
            let (offset, most) = (
                -state.scroll_px_offset_for_scrollbar().y,
                state.max_offset_for_scrollbar().y,
            );
            let mut shade = |top: Pixels, angle: f32| {
                let band = Bounds::new(point(view.left(), top), area(view.size.width, depth));
                window.paint_quad(fill(
                    band,
                    linear_gradient(
                        angle,
                        linear_color_stop(solid, 0.0),
                        linear_color_stop(clear, 1.0),
                    ),
                ));
            };
            if offset > px(0.5) {
                shade(view.top(), 180.0);
            }
            if offset < most - px(0.5) {
                shade(view.bottom() - depth, 0.0);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_0()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hushpen_speech::sentence_ranges;

    fn split(text: &str) -> Vec<(&str, bool)> {
        paragraphs(text, &sentence_ranges(text))
            .into_iter()
            .map(|each| (&text[each.place], each.gap))
            .collect()
    }

    #[test]
    fn a_text_is_cut_at_its_line_ends() {
        assert_eq!(
            split("One. Two.\nThree.\n\nFour."),
            [("One. Two.", false), ("Three.", true), ("Four.", false)]
        );
        assert!(split(" \n ").is_empty());
    }

    #[test]
    fn a_long_line_is_cut_between_sentences() {
        let text = "This sentence is part of a very long line. ".repeat(300);
        let parts = split(&text);
        assert!(parts.len() > 2);
        for (part, _) in parts {
            assert!(part.len() <= MOST_BYTES && part.ends_with('.'), "{part}");
        }
    }

    #[test]
    fn every_sentence_is_in_one_paragraph() {
        let text = "A b. C d.\n\nE f? G!\nH";
        let sentences = sentence_ranges(text);
        let all = paragraphs(text, &sentences);
        let counted: Vec<usize> = all.iter().flat_map(|each| each.sentences.clone()).collect();
        assert_eq!(counted, (0..sentences.len()).collect::<Vec<_>>());
    }
}
