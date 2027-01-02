// SPDX-FileCopyrightText: Copyright (c) the edtf contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What a grammar is made of, and the two things done with one: reading a
//! text and writing one.

use alloc::{
    collections::{BTreeMap, BTreeSet},
    string::String,
    vec,
    vec::Vec,
};

use crate::grammar::EDTF;

/// Where a rule or a condition comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::exhaustive_enums,
    reason = "a rule rests on a line of the two texts or, where they are silent, on a decision"
)]
pub enum Ground {
    /// A feature Annex A lists.
    Annex {
        /// The entry of Annex A, such as `A.5.4`.
        entry: &'static str,
        /// The clause the entry cites, such as `8.4.2 a`; one of ISO 8601-1
        /// starts with `8601-1`.
        clause: &'static str,
    },
    /// A clause a listed feature rests on.
    Clause(&'static str),
    /// A decision of `docs/spec-notes.md` §9, such as `D11`.
    Decision(&'static str),
}

/// One rule of the grammar.
#[derive(Debug)]
#[non_exhaustive]
pub struct Rule {
    /// The rule's own name, which no other rule has.
    pub name: &'static str,
    /// Where it comes from.
    pub ground: Ground,
    /// The level Annex A gives the feature: 0, 1 or 2.
    pub level: u8,
    /// The texts it reads and writes.
    pub form: Form,
    /// What those texts must also meet.
    pub conditions: &'static [&'static Condition],
}

/// A rule about a text's value, which its characters alone do not show.
#[derive(Debug)]
#[non_exhaustive]
pub struct Condition {
    /// Where it comes from.
    pub ground: Ground,
    /// Whether the text a rule has read meets it.
    pub holds: fn(&str) -> bool,
}

/// The form of a text.
#[derive(Debug)]
#[expect(
    clippy::exhaustive_enums,
    reason = "the reader and the writer each handle every form, and no other code builds one"
)]
pub enum Form {
    /// These characters, as they stand.
    Text(&'static str),
    /// One of these characters.
    One(&'static str),
    /// As many of these characters as there are, or none.
    Run(&'static str),
    /// Each form, one after another.
    All(&'static [Self]),
    /// Any one of the forms. The first is what a writer with no choices left
    /// writes, and what a reader keeps between two of one level.
    Any(&'static [Self]),
    /// One or more of the form, with a comma between two.
    List(&'static Self),
    /// What a rule reads.
    Rule(&'static Rule),
}

/// A rule a reading used, and the part of the text it read.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct Use<'text> {
    /// The rule.
    pub rule: &'static Rule,
    /// What it read.
    pub text: &'text str,
}

/// One way a text is EDTF.
#[derive(Debug, Clone)]
pub struct Reading<'text> {
    /// Every rule it used, an inner one before the rule that holds it.
    uses: Vec<Use<'text>>,
}

impl<'text> Reading<'text> {
    /// The level of the text as written: the highest among its rules.
    #[must_use = "this only finds the level, and has no other effect"]
    pub fn level(&self) -> u8 {
        level(&self.uses)
    }

    /// The parts of the text `rule` read; none where it was not used.
    pub fn read_by(&self, rule: &'static Rule) -> impl Iterator<Item = &'text str> {
        self.uses
            .iter()
            .filter(|used| used.rule.name == rule.name)
            .map(|used| used.text)
    }
}

/// The highest level among the rules used.
fn level(uses: &[Use<'_>]) -> u8 {
    uses.iter()
        .map(|used| used.rule.level)
        .max()
        .unwrap_or_default()
}

/// A reading of the front of a text, and what it left.
#[derive(Clone)]
struct Front<'text> {
    /// The text after what was read.
    rest: &'text str,
    /// The rules used so far.
    uses: Vec<Use<'text>>,
}

/// Add `new` to the fronts of one text. Of two that leave the same rest, the
/// one of the lower level stays: they read one text, no condition asks how
/// it was read, and the level of a text is the lowest of its readings.
fn keep<'text>(fronts: &mut Vec<Front<'text>>, new: Front<'text>) {
    let held = fronts
        .iter_mut()
        .find(|front| front.rest.len() == new.rest.len());
    match held {
        Some(front) if level(&new.uses) < level(&front.uses) => *front = new,
        Some(_) => {}
        None => fronts.push(new),
    }
}

/// What each rule has read, by its name and by how much of the text was left
/// where it began: many forms begin alike, and each rule reads a place once.
type Seen<'text> = BTreeMap<(&'static str, usize), Vec<Front<'text>>>;

impl Form {
    /// The readings of the front of `text`: one for each place one can end.
    fn read<'text>(&self, text: &'text str, seen: &mut Seen<'text>) -> Vec<Front<'text>> {
        let plain = |rest| Front {
            rest,
            uses: Vec::new(),
        };
        match *self {
            Self::Text(written) => text.strip_prefix(written).map(plain).into_iter().collect(),
            Self::One(of) => text
                .strip_prefix(|c| of.contains(c))
                .map(plain)
                .into_iter()
                .collect(),
            Self::Run(of) => vec![plain(text.trim_start_matches(|c| of.contains(c)))],
            Self::All(parts) => parts.iter().fold(vec![plain(text)], |fronts, part| {
                let mut further = Vec::new();
                for front in fronts {
                    for next in part.read(front.rest, seen) {
                        keep(&mut further, join(&front.uses, &next));
                    }
                }
                further
            }),
            Self::Any(forms) => {
                let mut fronts = Vec::new();
                for front in forms.iter().flat_map(|form| form.read(text, seen)) {
                    keep(&mut fronts, front);
                }
                fronts
            }
            Self::List(item) => read_list(item, text, seen),
            Self::Rule(rule) => rule.read(text, seen),
        }
    }

    /// Add every form this one is made of to `found`, itself among them, and
    /// each rule once: `rules` has the names of those met already.
    fn gather(&'static self, rules: &mut BTreeSet<&'static str>, found: &mut Vec<&'static Self>) {
        match *self {
            Self::Text(_) | Self::One(_) | Self::Run(_) => {}
            Self::All(forms) | Self::Any(forms) => {
                for form in forms {
                    form.gather(rules, found);
                }
            }
            Self::List(item) => item.gather(rules, found),
            Self::Rule(rule) => {
                if !rules.insert(rule.name) {
                    return;
                }
                rule.form.gather(rules, found);
            }
        }
        found.push(self);
    }

    /// Every form this one is made of, each rule once.
    fn parts(&'static self) -> Vec<&'static Self> {
        let mut found = Vec::new();
        self.gather(&mut BTreeSet::new(), &mut found);
        found
    }

    /// Whether a text of this form can use `rule`.
    fn leads_to(&'static self, rule: &Rule) -> bool {
        rules_of(self).any(|found| found.name == rule.name)
    }

    /// Write a text of this form, as `choices` decide, that uses `target`
    /// where one is given.
    fn write(&'static self, target: Option<&Rule>, choices: &mut Choices<'_>, text: &mut String) {
        match *self {
            Self::Text(written) => text.push_str(written),
            Self::One(of) => text.extend(of.chars().nth(choices.below(of.len()))),
            Self::Run(of) => {
                for _ in 0..choices.below(LONGEST_RUN) {
                    text.extend(of.chars().nth(choices.below(of.len())));
                }
            }
            Self::All(parts) => {
                let holder = target.and_then(|rule| choices.of(parts, rule));
                for (place, part) in parts.iter().enumerate() {
                    part.write(target.filter(|_| holder == Some(place)), choices, text);
                }
            }
            Self::Any(forms) => {
                let chosen = match target {
                    Some(rule) => choices.of(forms, rule),
                    None => Some(choices.below(forms.len())),
                };
                if let Some(form) = chosen.and_then(|place| forms.get(place)) {
                    form.write(target, choices, text);
                }
            }
            Self::List(item) => {
                item.write(target, choices, text);
                for _ in 0..choices.below(LONGEST_LIST) {
                    text.push(',');
                    item.write(None, choices, text);
                }
            }
            Self::Rule(rule) => {
                let inner = target.filter(|wanted| wanted.name != rule.name);
                rule.form.write(inner, choices, text);
            }
        }
    }
}

impl Rule {
    /// The readings of the front of `text` that meet the rule's conditions.
    fn read<'text>(&'static self, text: &'text str, seen: &mut Seen<'text>) -> Vec<Front<'text>> {
        let place = (self.name, text.len());
        if let Some(fronts) = seen.get(&place) {
            return fronts.clone();
        }
        let fronts: Vec<_> = self
            .form
            .read(text, seen)
            .into_iter()
            .filter_map(|front| self.close(text, front))
            .collect();
        seen.insert(place, fronts.clone());
        fronts
    }

    /// `front` with this rule used for what it read of `text`, if that meets
    /// the rule's conditions.
    fn close<'text>(
        &'static self,
        text: &'text str,
        mut front: Front<'text>,
    ) -> Option<Front<'text>> {
        let own = text.strip_suffix(front.rest)?;
        front.uses.push(Use {
            rule: self,
            text: own,
        });
        self.conditions
            .iter()
            .all(|condition| (condition.holds)(own))
            .then_some(front)
    }
}

/// `next` as the front of what was read before it with `before`.
fn join<'text>(before: &[Use<'text>], next: &Front<'text>) -> Front<'text> {
    Front {
        rest: next.rest,
        uses: [before, &next.uses].concat(),
    }
}

/// The readings of a list at the front of `text`. No item holds a comma, so
/// an item that ends before one is the only one that can go on.
fn read_list<'text>(item: &Form, text: &'text str, seen: &mut Seen<'text>) -> Vec<Front<'text>> {
    let mut rest = text;
    let mut uses = Vec::new();
    loop {
        let items = item.read(rest, seen);
        let followed = items
            .iter()
            .find_map(|front| Some((front.rest.strip_prefix(',')?, &front.uses)));
        let Some((after, item_uses)) = followed else {
            return items.iter().map(|last| join(&uses, last)).collect();
        };
        uses.extend_from_slice(item_uses);
        rest = after;
    }
}

/// The best reading of `text`: of the lowest level, and of two of one level
/// the one the grammar states first. `None` is a text that is not EDTF.
///
/// ```
/// let level = |text| edtf_oracle::read(text).map(|reading| reading.level());
/// assert_eq!(level("1985-04-12?"), Some(1));
/// assert_eq!(level("?1985"), Some(2));
/// assert_eq!(level("1985-02-30"), None);
/// ```
#[must_use = "this only reads the text, and has no other effect"]
pub fn read(text: &str) -> Option<Reading<'_>> {
    EDTF.read(text, &mut Seen::new())
        .into_iter()
        .find(|front| front.rest.is_empty())
        .map(|front| Reading { uses: front.uses })
}

/// The rules `form` is made of, each once.
fn rules_of(form: &'static Form) -> impl Iterator<Item = &'static Rule> {
    form.parts().into_iter().filter_map(|part| match *part {
        Form::Rule(rule) => Some(rule),
        Form::Text(_)
        | Form::One(_)
        | Form::Run(_)
        | Form::All(_)
        | Form::Any(_)
        | Form::List(_) => None,
    })
}

/// Every rule of the grammar, each once: what is read from the whole text
/// down, so a rule nothing uses is not among them.
pub fn rules() -> impl Iterator<Item = &'static Rule> {
    rules_of(&EDTF)
}

/// Every character the grammar names.
#[must_use = "this only lists the characters, and has no other effect"]
pub fn characters() -> BTreeSet<char> {
    EDTF.parts()
        .into_iter()
        .flat_map(|part| match *part {
            Form::Text(of) | Form::One(of) | Form::Run(of) => of.chars(),
            Form::List(_) => ",".chars(),
            Form::All(_) | Form::Any(_) | Form::Rule(_) => "".chars(),
        })
        .collect()
}

/// One more than the most characters a written [`Form::Run`] has: a year
/// reaches both sides of the 18 digits D30 allows.
const LONGEST_RUN: usize = 16;

/// How many items, at most, a written [`Form::List`] has.
const LONGEST_LIST: usize = 4;

/// The bytes that decide what is written, spent from the front.
struct Choices<'bytes> {
    /// The bytes not spent yet.
    left: &'bytes [u8],
}

impl Choices<'_> {
    /// A number below `count`: 0 once the bytes are spent.
    fn below(&mut self, count: usize) -> usize {
        let Some((byte, left)) = self.left.split_first() else {
            return 0;
        };
        self.left = left;
        usize::from(*byte).checked_rem(count).unwrap_or_default()
    }

    /// The place of one of the `forms` that lead to `rule`.
    fn of(&mut self, forms: &'static [Form], rule: &Rule) -> Option<usize> {
        let places: Vec<usize> = (0..)
            .zip(forms)
            .filter(|(_, form)| form.leads_to(rule))
            .map(|(place, _)| place)
            .collect();
        places.get(self.below(places.len())).copied()
    }
}

/// Write an EDTF text whose reading uses `rule`, as `choices` decide.
///
/// What the choices spell may break a condition, as a range that runs
/// backwards does, or be read by a rule of a lower level. Then the choices
/// left write another. With none left at its start every choice is the
/// first, and the first choices of each rule write a text it reads.
///
/// ```
/// use edtf_oracle::{grammar, read, write};
///
/// let text = write(&grammar::SEASON, &[7, 1, 9, 30, 2]);
/// let reading = read(&text).expect("what the grammar writes, it reads");
/// assert_eq!(reading.read_by(&grammar::SEASON).count(), 1);
/// ```
#[must_use = "this only makes the text, and has no other effect"]
pub fn write(rule: &'static Rule, choices: &[u8]) -> String {
    let mut left = Choices { left: choices };
    loop {
        let spent = left.left.is_empty();
        let mut text = String::new();
        EDTF.write(Some(rule), &mut left, &mut text);
        let used = read(&text).is_some_and(|reading| reading.read_by(rule).next().is_some());
        if used || spent {
            return text;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rule of its own name and level that reads `a`.
    const fn letter(name: &'static str, level: u8) -> Rule {
        Rule {
            name,
            ground: Ground::Clause("none"),
            level,
            form: Form::Text("a"),
            conditions: &[],
        }
    }

    static HIGH: Rule = letter("high", 2);
    static LOW: Rule = letter("low", 1);
    static LOW_TOO: Rule = letter("low too", 1);

    /// The lower level is stated last.
    const LOW_LAST: Form = Form::Any(&[Form::Rule(&HIGH), Form::Rule(&LOW)]);
    /// It is stated first, and another rule has it too.
    const LOW_FIRST: Form = Form::Any(&[Form::Rule(&LOW), Form::Rule(&LOW_TOO), Form::Rule(&HIGH)]);

    /// Wherever the grammar states it, the reading of the lower level stays,
    /// and between two of one level the one stated first.
    #[test]
    fn the_lower_level_stays_and_then_the_first() {
        for form in [LOW_LAST, LOW_FIRST] {
            let fronts = form.read("a", &mut Seen::new());
            let names: Vec<_> = fronts
                .iter()
                .flat_map(|front| front.uses.iter().map(|used| used.rule.name))
                .collect();
            assert_eq!(names, ["low"], "wherever it is stated");
        }
    }

    /// A list is written with one item, and with each length up to the longest.
    #[test]
    fn a_list_is_written_short_and_long() {
        const LETTERS: Form = Form::List(&Form::Text("a"));

        for (choice, written) in [(0, "a"), (1, "a,a"), (2, "a,a,a"), (3, "a,a,a,a"), (4, "a")] {
            let mut text = String::new();
            LETTERS.write(None, &mut Choices { left: &[choice] }, &mut text);
            assert_eq!(text, written, "choice {choice}");
        }
    }
}
