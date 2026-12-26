//! Relations between collections on screen: the sheets that draw and
//! change them, what they say, and what the app proposes.

use std::sync::Arc;

use freya::icons::lucide;
use freya::prelude::*;
use notin_i18n::tr;
use notin_ui_kit::theme::palette;
use notin_ui_kit::{
    Action, ActionEntry, Button, Checkbox, EmptyState, Icon, IconButton, ListRow, ModalController,
    SearchField, Section, Sheet, Tag, Text, TextRole, Toast, Toasts, Trailing, press_point, tokens,
};

use super::prompt::Prompt;
use super::{color_of, swatch};
use crate::collections::relations::{self, Line, Tie};
use crate::collections::suggest::{self, Proposal};
use crate::collections::{self, End, Phrase, Relation, RelationId};
use crate::library::{ItemId, LibraryData};
use crate::state::LibraryView;

pub(crate) fn name_of(data: &LibraryData, item: ItemId) -> String {
    data.item(item).map(|i| i.name.clone()).unwrap_or_default()
}

/// The name of the topic of `end`, or of its collection.
pub(crate) fn short_name(data: &LibraryData, end: End) -> String {
    end.topic
        .and_then(|id| {
            collections::get(end.item())
                .topic(id)
                .map(|t| t.name.clone())
        })
        .unwrap_or_else(|| name_of(data, end.item()))
}

/// The collection of `end`, and its topic.
pub(crate) fn full_name(data: &LibraryData, end: End) -> String {
    let name = name_of(data, end.item());
    if end.topic.is_some() {
        tr!("collections-chip-topic", "name" => name, "topic" => short_name(data, end))
    } else {
        name
    }
}

/// `relation` as a sentence.
#[must_use]
pub fn sentence(data: &LibraryData, relation: &Relation) -> String {
    let (from, to) = (
        short_name(data, relation.from),
        short_name(data, relation.to),
    );
    say(&relation.phrase, from, to)
}

fn say(phrase: &Phrase, from: String, to: String) -> String {
    match phrase {
        Phrase::Plain => tr!("collections-line-plain", "from" => from, "to" => to),
        Phrase::UsedIn => tr!("collections-line-used", "from" => from, "to" => to),
        Phrase::BasisOf => tr!("collections-line-basis", "from" => from, "to" => to),
        Phrase::PartOf => tr!("collections-line-part", "from" => from, "to" => to),
        Phrase::Custom(words) => format!("{from} {words} {to}"),
    }
}

/// `relation` as a sentence for who is looking at `seen`, which needs no
/// name.
#[must_use]
pub fn sentence_seen(data: &LibraryData, relation: &Relation, seen: ItemId) -> String {
    let own = End::whole(seen);
    let from = if relation.from == own {
        tr!("collections-whole-start")
    } else {
        short_name(data, relation.from)
    };
    let to = if relation.to == own {
        tr!("collections-whole-end")
    } else {
        short_name(data, relation.to)
    };
    say(&relation.phrase, from, to)
}

/// The words over a line on the map; `None` when it has no phrase.
#[must_use]
pub fn over_line(phrase: &Phrase) -> Option<String> {
    match phrase {
        Phrase::Plain => None,
        Phrase::UsedIn => Some(tr!("collections-over-used")),
        Phrase::BasisOf => Some(tr!("collections-over-basis")),
        Phrase::PartOf => Some(tr!("collections-over-part")),
        Phrase::Custom(words) => Some(words.clone()),
    }
}

/// What `tie` says of the other end, seen from here.
fn chip(data: &LibraryData, tie: &Tie) -> String {
    let name = full_name(data, tie.there);
    match (&tie.line.relation.phrase, tie.outgoing) {
        (Phrase::Plain, _) => name,
        (Phrase::UsedIn, true) => tr!("collections-chip-used-in", "name" => name),
        (Phrase::UsedIn, false) => tr!("collections-chip-uses", "name" => name),
        (Phrase::BasisOf, true) => tr!("collections-chip-basis-of", "name" => name),
        (Phrase::BasisOf, false) => tr!("collections-chip-based-on", "name" => name),
        (Phrase::PartOf, true) => tr!("collections-chip-part-of", "name" => name),
        (Phrase::PartOf, false) => tr!("collections-chip-includes", "name" => name),
        (Phrase::Custom(words), true) => format!("{words} {name}"),
        (Phrase::Custom(words), false) => format!("{name} {words}"),
    }
}

/// Why `proposal` is made, a line per reason.
fn reasons(data: &LibraryData, proposal: &Proposal) -> Vec<String> {
    /// Citations named one by one.
    const NAMED: usize = 2;
    let shared =
        (proposal.shared > 0).then(|| tr!("collections-why-shared", "count" => proposal.shared));
    let cites = proposal.cites.iter().take(NAMED).map(|cite| {
        let (from, to) = (name_of(data, cite.from), name_of(data, cite.to));
        if cite.linked {
            tr!("collections-why-linked", "from" => from, "to" => to)
        } else {
            tr!("collections-why-cites", "from" => from, "to" => to)
        }
    });
    let words = (!proposal.words.is_empty())
        .then(|| tr!("collections-why-words", "words" => proposal.words.join(", ")));
    shared.into_iter().chain(cites).chain(words).collect()
}

/// The strongest reason of `proposal` in a few words.
#[must_use]
pub fn in_short(proposal: &Proposal) -> String {
    if proposal.shared > 0 {
        tr!("collections-short-shared", "count" => proposal.shared)
    } else if proposal.cites.is_empty() {
        tr!("collections-short-words")
    } else {
        tr!("collections-short-cites", "count" => proposal.cites.len())
    }
}

fn already() {
    Toasts::get().show(Toast::new(tr!("collections-already-related")));
}

/// Draw a line and ask what it says. One that is there already is opened.
pub fn draw(from: End, to: End) {
    if let Some(line) = relations::relate(from, to, Phrase::Plain, false) {
        edit_line(&line);
        return;
    }
    if !relations::can_relate(from.item(), to.item()) {
        Toasts::get().show(Toast::new(tr!("collections-relate-read-only")));
        return;
    }
    let held = LibraryView::get()
        .peek_data()
        .map(|data| relations::lines(&collections::all(&data)))
        .unwrap_or_default();
    let ends = (relations::settled(from), relations::settled(to));
    match relations::between(&held, ends.0, ends.1) {
        Some(line) if crate::sync::can_edit(line.keeper) => edit_line(line),
        _ => already(),
    }
}

/// Erase `line`; the toast brings it back.
fn erase(line: &Line) {
    if !relations::erase(line.keeper, line.relation.id) {
        return;
    }
    let line = line.clone();
    Toasts::get().show(Toast::new(tr!("collections-line-erased")).action(
        tr!("flows-undo"),
        move |()| {
            relations::restore(&line);
        },
    ));
}

/// Never propose `proposal` again; the toast takes it back.
pub fn dismiss(proposal: &Proposal) {
    if !proposal.dismiss() {
        return;
    }
    let proposal = proposal.clone();
    Toasts::get().show(Toast::new(tr!("collections-dismissed")).action(
        tr!("flows-undo"),
        move |()| {
            proposal.recall();
        },
    ));
}

/// Choose what `from` is related to.
#[sismo::function("collections::relate_sheet")]
pub fn open(from: End) {
    let name = LibraryView::get()
        .peek_data()
        .map(|data| short_name(&data, from))
        .unwrap_or_default();
    Sheet::titled(tr!("collections-relate-title", "name" => name))
        .child(Targets { from })
        .push();
}

/// Collections and their topics, to pick the other end of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Targets {
    from: End,
}

impl Component for Targets {
    #[sismo::function("collections::targets")]
    fn render(&self) -> impl IntoElement {
        crate::pulse::use_pulse(collections::changes());
        let query = use_state(String::new);
        let Some(data) = LibraryView::get().data() else {
            return rect();
        };
        let from = self.from;
        let needle = notin_plugin::fold(query.read().trim());
        let all = collections::all(&data);
        let ties = relations::of(from.item(), &all);
        let line_to = |end: End| {
            ties.iter()
                .find(|tie| tie.here == from && tie.there == end)
                .map(|tie| tie.line.clone())
        };
        let row = |end: End| {
            let line = line_to(end);
            let related = line.is_some();
            let row = ListRow::new(short_name(&data, end))
                .key((end.collection, end.topic.map(|t| t.0)))
                .trailing(Trailing::Element(Checkbox::new(related).into_element()))
                .on_press(move |_| {
                    ModalController::get().close();
                    match &line {
                        Some(line) => edit_line(line),
                        None => draw(from, end),
                    }
                });
            if end.topic.is_some() {
                row.indent(44.0).dense(true).into_element()
            } else {
                row.leading(notin_ui_kit::Leading::Element(swatch(color_of(
                    Some(&data),
                    end.item(),
                ))))
                .into_element()
            }
        };
        let matches = |name: &str| notin_plugin::fold(name).contains(&needle);
        let rows: Vec<Element> = all
            .iter()
            .filter(|(id, _)| relations::can_relate(from.item(), *id))
            .flat_map(|(id, held)| {
                let own = matches(&name_of(&data, *id));
                let topics: Vec<End> = held
                    .topics
                    .iter()
                    .filter(|topic| own || matches(&topic.name))
                    .map(|topic| End {
                        topic: Some(topic.id),
                        ..End::whole(*id)
                    })
                    .collect();
                (own || !topics.is_empty())
                    .then(|| std::iter::once(End::whole(*id)).chain(topics))
                    .into_iter()
                    .flatten()
                    .map(row)
                    .collect::<Vec<_>>()
            })
            .collect();
        let nothing = rows.is_empty();
        rect()
            .width(Size::fill())
            .spacing(12.0)
            .child(SearchField::new(query, tr!("collections-relate-search")).auto_focus(true))
            .child(rect().width(Size::fill()).children(rows))
            .maybe_child(
                nothing
                    .then(|| EmptyState::new(lucide::layers(), tr!("collections-relate-nothing"))),
            )
    }
}

/// What `line` says, its direction, and erasing it.
#[sismo::function("collections::line_sheet")]
pub fn edit_line(line: &Line) {
    Sheet::titled(tr!("collections-line-title"))
        .width(420.0)
        .child(LineSheet {
            keeper: line.keeper,
            id: line.relation.id,
        })
        .push();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LineSheet {
    keeper: ItemId,
    id: RelationId,
}

impl LineSheet {
    /// Say `phrase`. One that only reads one way gets its arrow.
    fn say(self, phrase: Phrase) {
        relations::change(self.keeper, self.id, |relation| {
            if relation.phrase == Phrase::Plain {
                relation.arrow = phrase != Phrase::Plain;
            } else if phrase == Phrase::Plain {
                relation.arrow = false;
            }
            relation.phrase = phrase;
        });
    }

    fn ask(self, now: &Phrase) {
        Prompt {
            title: tr!("collections-phrase-title"),
            placeholder: tr!("collections-phrase-placeholder"),
            initial: match now {
                Phrase::Custom(words) => words.clone(),
                _ => String::new(),
            },
            submit: tr!("common-save"),
            allow_empty: false,
        }
        .open(move |words| self.say(Phrase::Custom(words)));
    }
}

impl Component for LineSheet {
    #[sismo::function("collections::line_sheet_body")]
    fn render(&self) -> impl IntoElement {
        crate::pulse::use_pulse(collections::changes());
        let p = palette();
        let sheet = *self;
        let held = collections::get(self.keeper);
        let (Some(relation), Some(data)) = (
            held.relations.iter().find(|r| r.id == self.id).cloned(),
            LibraryView::get().data(),
        ) else {
            return rect().child(Text::new(tr!("collections-line-gone")).role(TextRole::Hint));
        };
        let tick = |on: bool| {
            Trailing::Element(if on {
                Icon::new(lucide::check())
                    .size(tokens::size::ICON_SM)
                    .color(p.accent_text)
                    .into_element()
            } else {
                rect().into_element()
            })
        };
        let choices = [
            (tr!("collections-phrase-none"), Phrase::Plain),
            (tr!("collections-phrase-used"), Phrase::UsedIn),
            (tr!("collections-phrase-basis"), Phrase::BasisOf),
            (tr!("collections-phrase-part"), Phrase::PartOf),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (label, phrase))| {
            let on = relation.phrase == phrase;
            ListRow::new(label)
                .key(i)
                .dense(true)
                .selected(on)
                .trailing(tick(on))
                .on_press(move |_| sheet.say(phrase.clone()))
                .into_element()
        });
        let own = matches!(relation.phrase, Phrase::Custom(_));
        let now = relation.phrase.clone();
        let other = match &relation.phrase {
            Phrase::Custom(words) => words.clone(),
            _ => tr!("collections-phrase-other"),
        };
        let line = Line {
            keeper: self.keeper,
            relation: relation.clone(),
        };
        rect()
            .width(Size::fill())
            .spacing(14.0)
            .child(
                rect()
                    .width(Size::fill())
                    .corner_radius(tokens::radius::MD)
                    .background(p.s3)
                    .padding((12.0, 14.0))
                    .child(Text::new(sentence(&data, &relation)).role(TextRole::Strong)),
            )
            .child(
                rect().width(Size::fill()).children(choices).child(
                    ListRow::new(other)
                        .dense(true)
                        .selected(own)
                        .trailing(tick(own))
                        .on_press(move |_| sheet.ask(&now)),
                ),
            )
            .child(
                rect()
                    .width(Size::fill())
                    .child(
                        ListRow::new(tr!("collections-line-arrow"))
                            .dense(true)
                            .trailing(Trailing::Switch {
                                on: relation.arrow,
                                on_toggle: EventHandler::new(move |on: bool| {
                                    relations::change(sheet.keeper, sheet.id, |r| r.arrow = on);
                                }),
                            }),
                    )
                    .child(
                        ListRow::new(tr!("collections-line-invert"))
                            .dense(true)
                            .icon(lucide::arrow_left_right())
                            .on_press(move |_| {
                                relations::change(sheet.keeper, sheet.id, |r| {
                                    std::mem::swap(&mut r.from, &mut r.to);
                                });
                            }),
                    )
                    .child(
                        ListRow::new(tr!("collections-line-erase"))
                            .dense(true)
                            .danger(true)
                            .icon(lucide::trash_2())
                            .on_press(move |_| {
                                ModalController::get().close();
                                erase(&line);
                            }),
                    ),
            )
    }
}

/// Two collections the app would join, why, and what to do about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposed {
    pub proposal: Proposal,
    /// Seen from this collection, so only the other is named.
    pub from: Option<ItemId>,
}

impl Component for Proposed {
    #[sismo::function("collections::proposed")]
    fn render(&self) -> impl IntoElement {
        let p = palette();
        let Some(data) = LibraryView::get().data() else {
            return rect();
        };
        let Proposal { a, b, .. } = self.proposal;
        let named = |id: ItemId| {
            rect()
                .key(id)
                .horizontal()
                .cross_align(Alignment::Center)
                .content(Content::Flex)
                .width(Size::fill())
                .spacing(10.0)
                .child(swatch(color_of(Some(&data), id)))
                .child(
                    rect().width(Size::flex(1.0)).child(
                        Text::new(name_of(&data, id))
                            .role(TextRole::Strong)
                            .lines(1),
                    ),
                )
                .into_element()
        };
        let names = [a, b]
            .into_iter()
            .filter(|id| Some(*id) != self.from)
            .map(named);
        let why = reasons(&data, &self.proposal).into_iter().map(|reason| {
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::Flex)
                .spacing(10.0)
                .child(
                    rect()
                        .width(Size::px(5.0))
                        .height(Size::px(5.0))
                        .margin((8.0, 0.0, 0.0, 0.0))
                        .corner_radius(3.0)
                        .background(p.t3),
                )
                .child(
                    rect()
                        .width(Size::flex(1.0))
                        .child(Text::new(reason).color(p.t2)),
                )
                .into_element()
        });
        let (yes, no) = (self.proposal.clone(), self.proposal.clone());
        rect()
            .width(Size::fill())
            .spacing(14.0)
            .child(rect().width(Size::fill()).spacing(8.0).children(names))
            .child(
                rect()
                    .width(Size::fill())
                    .spacing(6.0)
                    .child(Text::new(tr!("collections-why-title")).role(TextRole::Label))
                    .children(why),
            )
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::Flex)
                    .spacing(8.0)
                    .child(
                        rect().width(Size::flex(1.0)).child(
                            Button::new(tr!("collections-relate"))
                                .primary()
                                .full_width()
                                .on_press(move |_| draw(End::whole(yes.a), End::whole(yes.b))),
                        ),
                    )
                    .child(
                        rect().width(Size::flex(1.0)).child(
                            Button::new(tr!("collections-dismiss"))
                                .tonal()
                                .full_width()
                                .on_press(move |_| dismiss(&no)),
                        ),
                    ),
            )
    }
}

/// Show `proposal` in a sheet that leaves once it is answered.
fn open_proposal(proposal: Proposal) {
    Sheet::titled(tr!("collections-proposed-title"))
        .width(420.0)
        .child(ProposalSheet { proposal })
        .push();
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProposalSheet {
    proposal: Proposal,
}

impl Component for ProposalSheet {
    fn render(&self) -> impl IntoElement {
        crate::pulse::use_pulse(collections::changes());
        let open = LibraryView::get().data().is_some_and(|data| {
            suggest::proposals(&data)
                .iter()
                .any(|p| (p.a, p.b) == (self.proposal.a, self.proposal.b))
        });
        if open {
            Proposed {
                proposal: self.proposal.clone(),
                from: None,
            }
            .into_element()
        } else {
            Text::new(tr!("collections-proposal-answered"))
                .role(TextRole::Hint)
                .into_element()
        }
    }
}

/// What `item` is related to and what the app proposes for it.
pub struct Related {
    item: ItemId,
    data: Arc<LibraryData>,
    ties: Vec<Tie>,
    proposed: Vec<Proposal>,
}

impl std::fmt::Debug for Related {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Related")
            .field("ties", &self.ties.len())
            .field("proposed", &self.proposed.len())
            .finish_non_exhaustive()
    }
}

/// Open, change or erase the line of `tie`.
fn tie_menu(tie: &Tie, at: CursorPoint) {
    let there = tie.there.item();
    let (change, gone) = (tie.line.clone(), tie.line.clone());
    let mut entries = vec![ActionEntry::Item(
        Action::closing(tr!("collections-open-related"), move || {
            spawn_in_window(async move { crate::flows::open(there) });
        })
        .icon(lucide::layers()),
    )];
    if crate::sync::can_edit(tie.line.keeper) {
        entries.extend([
            ActionEntry::Item(
                Action::closing(tr!("collections-line-change"), move || {
                    let line = change.clone();
                    spawn_in_window(async move { edit_line(&line) });
                })
                .icon(lucide::square_pen()),
            ),
            ActionEntry::Divider,
            ActionEntry::Item(
                Action::closing(tr!("collections-line-erase"), move || erase(&gone))
                    .icon(lucide::trash_2())
                    .danger(),
            ),
        ]);
    }
    crate::actions::show(entries, at);
}

impl Related {
    #[must_use]
    #[sismo::function("collections::related")]
    pub fn of(item: ItemId, data: &Arc<LibraryData>) -> Self {
        Self {
            item,
            data: Arc::clone(data),
            ties: relations::of(item, &collections::all(data)),
            proposed: suggest::proposals(data)
                .iter()
                .filter(|p| p.joins(item))
                .cloned()
                .collect(),
        }
    }

    #[must_use]
    pub const fn count(&self) -> usize {
        self.ties.len()
    }

    /// "se relaciona con 2", or what is proposed; nothing without
    /// either. `true` when it is about a proposal.
    #[must_use]
    pub fn summary(&self) -> Option<(String, bool)> {
        let mut others: Vec<ItemId> = self.ties.iter().map(|t| t.there.item()).collect();
        others.sort_unstable();
        others.dedup();
        if !others.is_empty() {
            Some((
                tr!("collections-related-count", "count" => others.len()),
                false,
            ))
        } else if self.proposed.is_empty() {
            None
        } else {
            Some((
                tr!("collections-proposed-count", "count" => self.proposed.len()),
                true,
            ))
        }
    }

    fn color(&self, end: End) -> Color {
        color_of(Some(&self.data), end.item())
    }

    /// The lines as chips, for a wide page.
    #[must_use]
    pub fn chips(&self, can_edit: bool) -> Option<Element> {
        // With a single collection there is nothing to relate it to.
        let alone = collections::all(&self.data).len() < 2;
        if self.ties.is_empty() && (alone || !can_edit) {
            return None;
        }
        let from = End::whole(self.item);
        let chips = self.ties.iter().map(|tie| {
            let menu = tie.clone();
            Tag::new(chip(&self.data, tie))
                .key(tie.line.relation.id)
                .dot(self.color(tie.there))
                .on_press(move |e: Event<PressEventData>| tie_menu(&menu, press_point(&e)))
                .into_element()
        });
        Some(
            rect()
                .width(Size::fill())
                .horizontal()
                .cross_align(Alignment::Center)
                .content(Content::wrap_spacing(8.0))
                .spacing(8.0)
                .maybe_child((!self.ties.is_empty()).then(|| {
                    rect()
                        .height(Size::px(28.0))
                        .center()
                        .child(Text::new(tr!("collections-related-to")).role(TextRole::Label))
                }))
                .children(chips)
                .maybe_child(can_edit.then(|| {
                    Tag::new(tr!("collections-relate"))
                        .icon(lucide::plus())
                        .on_press(move |_| open(from))
                }))
                .into_element(),
        )
    }

    /// The best proposal in one line, for a wide page.
    #[must_use]
    pub fn banner(&self) -> Option<Element> {
        let p = palette();
        let proposal = self.proposed.first()?;
        let (see, no) = (proposal.clone(), proposal.clone());
        Some(
            rect()
                .width(Size::fill())
                .horizontal()
                .cross_align(Alignment::Center)
                .content(Content::Flex)
                .spacing(10.0)
                .corner_radius(tokens::radius::MD)
                .background(p.accent_soft)
                .padding((6.0, 6.0, 6.0, 14.0))
                .child(
                    Icon::new(lucide::waypoints())
                        .size(tokens::size::ICON_SM)
                        .color(p.accent_text),
                )
                .child(
                    rect().width(Size::flex(1.0)).child(
                        Text::new(tr!(
                            "collections-banner",
                            "name" => name_of(&self.data, proposal.other(self.item)),
                            "why" => in_short(proposal),
                        ))
                        .lines(2),
                    ),
                )
                .child(
                    Button::new(tr!("collections-see"))
                        .ghost()
                        .small()
                        .on_press(move |_| open_proposal(see.clone())),
                )
                .child(
                    IconButton::new(lucide::x(), tr!("collections-dismiss"))
                        .size(tokens::size::BUTTON_SM)
                        .on_press(move |_| dismiss(&no)),
                )
                .into_element(),
        )
    }

    /// Everything in a column, for a phone.
    #[must_use]
    pub fn column(&self, can_edit: bool) -> Element {
        let p = palette();
        let boxed = |border: Color| {
            rect()
                .width(Size::fill())
                .corner_radius(tokens::radius::LG)
                .background(p.s2)
                .border(
                    Border::new()
                        .fill(border)
                        .width(1.0)
                        .alignment(BorderAlignment::Inner),
                )
        };
        let ties: Vec<Element> = self
            .ties
            .iter()
            .map(|tie| {
                let menu = tie.clone();
                let more = tie.clone();
                let relation = &tie.line.relation;
                let says = if relation.phrase == Phrase::Plain && can_edit {
                    tr!("collections-line-no-phrase")
                } else {
                    sentence(&self.data, relation)
                };
                let line = tie.line.clone();
                let editable = crate::sync::can_edit(line.keeper);
                boxed(p.line)
                    .key(relation.id)
                    .child(
                        ListRow::new(full_name(&self.data, tie.there))
                            .subtitle(says)
                            .kind(lucide::layers(), self.color(tie.there))
                            .trailing(Trailing::Element(
                                IconButton::new(lucide::ellipsis(), tr!("collections-more"))
                                    .size(tokens::size::BUTTON_SM)
                                    .on_press(move |e: Event<PressEventData>| {
                                        e.stop_propagation();
                                        tie_menu(&more, press_point(&e));
                                    })
                                    .into_element(),
                            ))
                            .on_press(move |e: Event<PressEventData>| {
                                if editable {
                                    edit_line(&line);
                                } else {
                                    tie_menu(&menu, press_point(&e));
                                }
                            }),
                    )
                    .into_element()
            })
            .collect();
        let proposed: Vec<Element> = self
            .proposed
            .iter()
            .map(|proposal| {
                boxed(p.accent)
                    .key((proposal.a, proposal.b))
                    .padding(14.0)
                    .child(Proposed {
                        proposal: proposal.clone(),
                        from: Some(self.item),
                    })
                    .into_element()
            })
            .collect();
        let from = End::whole(self.item);
        let list = |title: String, rows: Vec<Element>| {
            (!rows.is_empty()).then(|| {
                Section::new(title).child(rect().width(Size::fill()).spacing(8.0).children(rows))
            })
        };
        let none = ties.is_empty() && proposed.is_empty();
        rect()
            .width(Size::fill())
            .spacing(18.0)
            .maybe_child(list(tr!("collections-yours"), ties))
            .maybe_child(list(tr!("collections-proposed"), proposed))
            .maybe_child(none.then(|| {
                EmptyState::new(lucide::waypoints(), tr!("collections-unrelated-title"))
                    .body(tr!("collections-unrelated-body"))
            }))
            .child(
                boxed(p.line).child(
                    ListRow::new(tr!("collections-see-map"))
                        .icon(lucide::waypoints())
                        .chevron()
                        .on_press(|_| crate::screens::map::open_collections()),
                ),
            )
            .maybe_child(can_edit.then(|| {
                Button::new(tr!("collections-relate-with"))
                    .tonal()
                    .full_width()
                    .icon(lucide::plus())
                    .on_press(move |_| open(from))
            }))
            .into_element()
    }
}
