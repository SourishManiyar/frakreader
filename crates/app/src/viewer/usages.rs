//! What the viewer does with the usages of a result, and with papers that are cited.

use std::collections::HashMap;

use frakreader_analysis::online::{self, Leads};
use frakreader_model::{Destination, Index, Target, WebAddress};
use iced::time::Instant;
use iced::widget::operation;
use iced::widget::scrollable::AbsoluteOffset;
use iced::{Element, Task};

use super::{Message, Viewer};
use crate::panel::Kind;
use crate::preview::cards::Footer;
use crate::preview::rules::WholeLink;
use crate::reach::Part;
use crate::style::Style;
use crate::tab::{Indexed, Tab};
use crate::usages::{self, Asked, Found, InUsages, State, Topic};

impl Tab {
    pub(super) fn ready_index(&self) -> Option<&Index> {
        match &self.index {
            Indexed::Ready(index) => Some(index),
            _ => None,
        }
    }

    /// The index is there, or another one.
    pub(crate) fn renew_usages(&mut self) {
        let Some(mut asked) = self.usages.take() else {
            return;
        };
        let topic = self.topic(&asked.link);
        let found = topic.and_then(|topic| Some(Found::new(self.ready_index()?, topic)));
        asked.found = found;
        self.usages = Some(asked);
    }

    fn state_of_usages(&self) -> State<'_> {
        let has_paper = self.path.is_some();
        match (self.ready_index(), &self.usages) {
            (Some(index), _) if !index.has_text => State::NoText,
            (_, None) => State::Nothing,
            (None, Some(_)) if has_paper => State::NotReady,
            (None, Some(_)) => State::Nothing,
            (Some(index), Some(asked)) => match &asked.found {
                Some(found) => State::Found(index, asked, found),
                None => State::Unknown,
            },
        }
    }
}

impl Viewer {
    /// Lists where that is used what the box shows. Without a box the list says how to get
    /// one.
    pub(super) fn find_usages(&mut self) -> Task<Message> {
        self.panel.shown = true;
        self.panel.kind = Kind::Usages;
        let Some(link) = self.asked_link() else {
            return self.scroll_panel();
        };
        let tab = self.tab_mut();
        let same = tab.usages.as_ref().is_some_and(|asked| {
            asked.found.is_some() && asked.link.topic == link.topic && link.topic.is_some()
        });
        if !same {
            tab.usages = Some(Asked {
                link,
                found: None,
                with_doubtful: false,
                offset: 0.0,
            });
            tab.renew_usages();
        }
        self.scroll_panel()
    }

    pub(super) fn in_usages(&mut self, action: InUsages) {
        match action {
            InUsages::Go(number) => {
                let index = self.tab().ready_index();
                let mention = index.and_then(|index| index.mentions.get(number));
                let place = mention.and_then(|mention| mention.places.first().copied());
                if let Some(place) = place {
                    self.go_to_target(Target::Page(Destination {
                        page: place.page,
                        point: Some(place.point()),
                        zoom: None,
                    }));
                }
            }
            InUsages::Doubtful => {
                if let Some(asked) = &mut self.tab_mut().usages {
                    asked.with_doubtful = !asked.with_doubtful;
                }
            }
        }
    }

    pub(super) fn scroll_usages(&self) -> Task<Message> {
        let y = self.tab().usages.as_ref().map_or(0.0, |asked| asked.offset);
        operation::scroll_to(usages::ID, AbsoluteOffset { x: 0.0, y })
    }

    pub(super) fn count_usages(&self) -> usize {
        let found = self.tab().usages.as_ref();
        found
            .and_then(|asked| asked.found.as_ref())
            .map_or(0, |found| found.usages.sure.len())
    }

    pub(super) fn usage_list(&self, style: &Style) -> Element<'_, Message> {
        let (_, width) = self.side_widths();
        let state = self.tab().state_of_usages();
        let size = (width, self.list_height(style));
        usages::view(style, &state, size, self.row_at(Part::Panel))
    }

    /// How long the list for the result takes that is used most, from the question to the
    /// widgets.
    pub(super) fn time_usages(&mut self) {
        let Some(index) = self.tab().ready_index() else {
            return;
        };
        let mut counts: HashMap<Topic, usize> = HashMap::new();
        for topic in index
            .mentions
            .iter()
            .filter_map(|m| Topic::of(m.aim.as_ref()?))
        {
            *counts.entry(topic).or_default() += 1;
        }
        let things = counts
            .iter()
            .filter(|(topic, _)| matches!(topic, Topic::Thing(_)));
        let Some((topic, _)) = things.max_by_key(|(_, count)| **count) else {
            return;
        };
        let start = Instant::now();
        let found = Found::new(index, *topic);
        let count = found.usages.sure.len();
        let target = frakreader_model::Destination {
            page: 0,
            point: None,
            zoom: None,
        };
        let asked = Asked {
            link: WholeLink {
                document: self.tab().id,
                origin: crate::page::Origin::Own,
                page: 0,
                first: 0,
                last: 0,
                target,
                topic: Some(*topic),
                end: None,
            },
            found: Some(found),
            with_doubtful: true,
            offset: 0.0,
        };
        let found = asked.found.as_ref();
        if let Some(found) = found {
            let state = State::Found(index, &asked, found);
            std::hint::black_box(usages::view(&self.style(), &state, (400.0, 1000.0), None));
        }
        println!("list_of_usages: {:.1?}, of {count}", start.elapsed());
    }

    /// The ways to open the paper of an entry, the best one first.
    fn ways(&self, tab: &Tab, link: &WholeLink) -> Vec<(Leads, WebAddress)> {
        let Some(Topic::Entry(entry)) = link.topic else {
            return Vec::new();
        };
        let entry = tab.ready_index().and_then(|index| index.entries.get(entry));
        entry.map_or_else(Vec::new, |entry| online::ways(entry, self.prefs.sites))
    }

    /// What stands below the content of a preview or a box. Nothing if the index does not
    /// know what that is, or did not when it was opened.
    pub(super) fn footer(&self, index: usize, link: &WholeLink) -> Option<Footer> {
        let tab = &self.tabs[index];
        let topic = link.topic?;
        let index = tab.ready_index()?;
        let found = Found::new(index, topic);
        Some(Footer {
            needs: crate::needs::result_of(index, topic).is_some(),
            used: usages::label(topic, &found.usages),
            ways: self.ways(tab, link),
        })
    }

    /// Opens the paper of the entry that the box shows in the browser. `way` counts from the
    /// best one. With `hover` the preview on hover comes first, if one is open.
    pub(super) fn open_cited(&mut self, way: usize, hover: bool) {
        let tab = self.tab();
        let open = hover && self.pane.hover.is_open();
        let hover = self.pane.hover.link().filter(|_| open);
        let link = hover.copied().or_else(|| self.asked_link());
        let ways = link.map_or_else(Vec::new, |link| self.ways(tab, &link));
        if let Some((_, address)) = ways.into_iter().nth(way) {
            self.go_to_target(Target::Web(address));
        }
    }
}

#[cfg(test)]
mod tests;
