//! Family trees, worked out from what the contacts say about each other. This
//! says who stands where. How it looks is up to the screen.

use crate::people::{People, Person};
use std::collections::{BTreeMap, BTreeSet};

/// The user, who is not one of their own contacts.
pub const ME: u64 = 0;

/// The relations that a tree is made of. Everything else follows from them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kin {
    Parent,
    Child,
    Partner,
    Sibling,
    Grandparent,
    Grandchild,
}

/// Reads "my late husband" or "Daughter". A son-in-law is somebody's husband, and
/// nobody can say whose from that alone, so he is not guessed at.
fn kin(how: &str) -> Option<Kin> {
    let words = crate::intent::words(how);
    if words.iter().any(|word| matches!(word.as_str(), "law" | "step" | "god" | "great" | "half" | "ex" | "former")) || words.len() > 4 {
        return None;
    }
    words.iter().find_map(|word| {
        Some(match word.as_str() {
            "mother" | "father" | "mum" | "dad" | "mam" | "parent" => Kin::Parent,
            "son" | "daughter" | "child" => Kin::Child,
            "husband" | "wife" | "partner" | "spouse" => Kin::Partner,
            "brother" | "sister" | "twin" => Kin::Sibling,
            "grandmother" | "grandfather" | "grandparent" | "gran" | "nan" | "granny" | "grandad" | "granddad" | "grandma" | "grandpa" => Kin::Grandparent,
            "grandson" | "granddaughter" | "grandchild" => Kin::Grandchild,
            _ => return None,
        })
    })
}

/// What can be chosen for who somebody is to the user, under a heading for each kind.
pub const KNOWN_AS: [(&str, &[&str]); 3] = [
    ("Close family", &["Husband", "Wife", "Partner", "Mother", "Father", "Son", "Daughter", "Brother", "Sister", "Grandson", "Granddaughter", "Grandmother", "Grandfather"]),
    ("More family", &["Son-in-law", "Daughter-in-law", "Brother-in-law", "Sister-in-law", "Mother-in-law", "Father-in-law", "Aunt", "Uncle", "Niece", "Nephew", "Cousin", "Stepson", "Stepdaughter", "Great-grandson", "Great-granddaughter"]),
    ("Friends and helpers", &["Friend", "Neighbour", "Carer", "Doctor", "Nurse", "Dentist", "Pharmacist", "Cleaner", "Gardener", "Hairdresser"]),
];

/// The place somebody has beside whoever they belong to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Place {
    Child,
    Parent,
    Married,
    Sibling,
    /// Married to a brother or sister of the user, or a brother or sister of the
    /// user's partner.
    InLaw,
}

/// Where the person they belong to is likely to be, seen from the user.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Among {
    Children,
    Grandchildren,
    Parents,
    Partners,
    Siblings,
    PartnersAndSiblings,
    AuntsAndUncles,
}

/// What has to be asked before somebody can stand on the tree: a grandchild is
/// the child of a son or daughter, but of which?
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Whose {
    place: Place,
    among: Among,
    /// What they are to the person they belong to, such as "son".
    how: &'static str,
}

/// Nothing for a daughter or a friend, because there is nothing more to ask.
pub fn whose(who: &str) -> Option<Whose> {
    let words = crate::intent::words(who);
    if words.len() > 4 || words.iter().any(|word| matches!(word.as_str(), "god" | "ex" | "former")) {
        return None;
    }
    let has = |word: &str| words.iter().any(|one| one == word);
    let step = has("step") || words.iter().any(|word| word.len() > 4 && word.starts_with("step"));
    let (law, great) = (has("law"), has("great"));
    let ask = |place, among, how| Some(Whose { place, among, how });
    words.iter().find_map(|word| {
        let word = word.strip_prefix("step").filter(|rest| !rest.is_empty()).unwrap_or(word);
        if law {
            return match word {
                "son" => ask(Place::Married, Among::Children, "husband"),
                "daughter" => ask(Place::Married, Among::Children, "wife"),
                "mother" => ask(Place::Parent, Among::Partners, "mother"),
                "father" => ask(Place::Parent, Among::Partners, "father"),
                "brother" => ask(Place::InLaw, Among::PartnersAndSiblings, "brother"),
                "sister" => ask(Place::InLaw, Among::PartnersAndSiblings, "sister"),
                _ => None,
            };
        }
        let below = if great { Among::Grandchildren } else { Among::Children };
        match word {
            "son" if step => ask(Place::Child, Among::Partners, "son"),
            "daughter" if step => ask(Place::Child, Among::Partners, "daughter"),
            "grandson" => ask(Place::Child, below, "son"),
            "granddaughter" => ask(Place::Child, below, "daughter"),
            "grandchild" => ask(Place::Child, below, "child"),
            // A great-grandparent is too far away to say whose from here.
            _ if great => None,
            "grandmother" | "gran" | "nan" | "granny" | "grandma" => ask(Place::Parent, Among::Parents, "mother"),
            "grandfather" | "grandad" | "granddad" | "grandpa" => ask(Place::Parent, Among::Parents, "father"),
            "grandparent" => ask(Place::Parent, Among::Parents, "parent"),
            "aunt" | "auntie" => ask(Place::Sibling, Among::Parents, "sister"),
            "uncle" => ask(Place::Sibling, Among::Parents, "brother"),
            "niece" => ask(Place::Child, Among::Siblings, "daughter"),
            "nephew" => ask(Place::Child, Among::Siblings, "son"),
            "cousin" => ask(Place::Child, Among::AuntsAndUncles, "child"),
            _ => None,
        }
    })
}

impl Whose {
    pub fn question(self, name: &str) -> String {
        match self.place {
            Place::Married => format!("Who is {name} married to?"),
            Place::InLaw => format!("Whose {} is {name}, or who is {name} married to?", self.how),
            _ => format!("Whose {} is {name}?", self.how),
        }
    }

    /// What they are to `to`.
    pub fn how(self, family: &Family, to: u64) -> &'static str {
        match (self.place, self.how) {
            (Place::InLaw, how) if family.near(ME).partners.contains(&to) => how,
            (Place::InLaw, "sister") => "wife",
            (Place::InLaw, _) => "husband",
            (_, how) => how,
        }
    }

    /// Whether a relation in the list is an answer to this.
    pub fn is_answered_by(self, how: &str) -> bool {
        matches!((self.place, kin(how)), (Place::Child, Some(Kin::Child)) | (Place::Parent, Some(Kin::Parent)) | (Place::Married, Some(Kin::Partner)) | (Place::Sibling, Some(Kin::Sibling)) | (Place::InLaw, Some(Kin::Sibling | Kin::Partner)))
    }

    /// Whoever it is likely to be, from what is known already.
    pub fn likely(self, family: &Family, people: &People) -> Vec<u64> {
        let near = family.near(ME);
        let found = match self.among {
            Among::Children => near.children,
            Among::Grandchildren => near.children.iter().flat_map(|child| family.near(*child).children).collect(),
            Among::Parents => near.parents,
            Among::Partners => near.partners,
            Among::Siblings => near.siblings,
            Among::PartnersAndSiblings => [near.partners, near.siblings].concat(),
            Among::AuntsAndUncles => people.0.iter().filter(|person| whose(&person.who).is_some_and(|whose| whose.place == Place::Sibling)).map(|person| person.id).collect(),
        };
        family.in_order(found)
    }
}

/// Who somebody is to the user when they are added beside `to` on the tree: a
/// daughter's son is a grandson.
pub fn known_through(family: &Family, to: u64, how: &str) -> Option<&'static str> {
    let near = family.near(ME);
    let how = how.to_lowercase();
    let is = |pairs: &[(&str, &'static str)]| pairs.iter().find(|(one, _)| *one == how).map(|(_, who)| *who);
    if near.children.contains(&to) {
        is(&[("son", "Grandson"), ("daughter", "Granddaughter"), ("husband", "Son-in-law"), ("wife", "Daughter-in-law")])
    } else if near.siblings.contains(&to) {
        is(&[("son", "Nephew"), ("daughter", "Niece"), ("husband", "Brother-in-law"), ("wife", "Sister-in-law")])
    } else if near.parents.contains(&to) {
        is(&[("mother", "Grandmother"), ("father", "Grandfather"), ("sister", "Aunt"), ("brother", "Uncle")])
    } else if near.partners.contains(&to) {
        is(&[("mother", "Mother-in-law"), ("father", "Father-in-law"), ("sister", "Sister-in-law"), ("brother", "Brother-in-law")])
    } else {
        None
    }
}

/// Who somebody's nearest are, for one person at a time in very large writing.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Near {
    pub parents: Vec<u64>,
    pub partners: Vec<u64>,
    pub siblings: Vec<u64>,
    pub children: Vec<u64>,
}

/// One person on the tree. `x` is the middle, counted in people from the left,
/// and row 0 is the oldest.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Spot {
    pub id: u64,
    pub x: f32,
    pub row: usize,
}

/// The line from parents down to their children. With no parents it only joins
/// brothers and sisters.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Descent {
    pub from: Vec<u64>,
    pub to: Vec<u64>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Tree {
    pub spots: Vec<Spot>,
    pub couples: Vec<(u64, u64)>,
    pub descents: Vec<Descent>,
    /// How many people wide and high it is.
    pub width: f32,
    pub rows: usize,
}

#[derive(Default)]
pub struct Family {
    parents: BTreeMap<u64, BTreeSet<u64>>,
    partners: BTreeMap<u64, BTreeSet<u64>>,
    siblings: BTreeMap<u64, BTreeSet<u64>>,
    born: BTreeMap<u64, i32>,
    /// Relations of the user whose place is not known: a grandchild with no parent
    /// in the list, or a son-in-law who is not said to be anybody's husband.
    pub unplaced: Vec<u64>,
}

impl Family {
    pub fn of(people: &People) -> Self {
        let mut family = Self::default();
        let mut far = Vec::new();
        for person in &people.0 {
            if let Some(year) = person.born.and_then(|born| born.year).or(person.born_in) {
                family.born.insert(person.id, year);
            }
            let ties = person.ties.iter().filter(|tie| people.get(tie.to).is_some()).map(|tie| (tie.to, tie.how.as_str()));
            for (to, how) in std::iter::once((ME, person.who.as_str())).chain(ties) {
                match kin(how) {
                    Some(Kin::Parent) => family.child(to, person.id),
                    Some(Kin::Child) => family.child(person.id, to),
                    Some(Kin::Partner) => pair(&mut family.partners, person.id, to),
                    Some(Kin::Sibling) => pair(&mut family.siblings, person.id, to),
                    Some(Kin::Grandparent | Kin::Grandchild) => far.push(person.id),
None if to == ME && whose(how).is_some() => far.push(person.id),
                    None => {}
                }
            }
        }
        family.complete();
        let mine = family.all_from(ME);
        family.unplaced = far.into_iter().filter(|id| !mine.contains(id)).collect();
        family.unplaced.dedup();
        family
    }

    fn child(&mut self, child: u64, parent: u64) {
        // Nobody is their own ancestor, whatever was typed.
        if child != parent && !self.is_above(child, parent) {
            self.parents.entry(child).or_default().insert(parent);
        }
    }

    fn is_above(&self, older: u64, of: u64) -> bool {
        let (mut look, mut seen) = (vec![of], BTreeSet::new());
        while let Some(id) = look.pop() {
            if id == older {
                return true;
            }
            if seen.insert(id) {
                look.extend(self.parents.get(&id).into_iter().flatten());
            }
        }
        false
    }

    /// Brothers and sisters have the same parents, and a child of one of a couple
    /// is taken to be a child of both. Said again until nothing new follows.
    fn complete(&mut self) {
        loop {
            let mut new = Vec::new();
            for (one, others) in &self.siblings {
                for parent in self.parents.get(one).into_iter().flatten() {
                    new.extend(others.iter().map(|other| (*other, *parent)));
                }
            }
            for (child, parents) in &self.parents {
                if let [parent] = parents.iter().copied().collect::<Vec<_>>()[..]
                    && let Some(partners) = self.partners.get(&parent).filter(|partners| partners.len() == 1)
                {
                    new.extend(partners.iter().map(|partner| (*child, *partner)));
                }
            }
            let before: usize = self.parents.values().map(BTreeSet::len).sum();
            for (child, parent) in new {
                if self.parents.get(&child).is_none_or(|known| known.len() < 2) {
                    self.child(child, parent);
                }
            }
            if self.parents.values().map(BTreeSet::len).sum::<usize>() == before {
                return;
            }
        }
    }

    /// The oldest first, and those whose year is not known in the order they came.
    fn in_order(&self, ids: impl IntoIterator<Item = u64>) -> Vec<u64> {
        let ids: BTreeSet<u64> = ids.into_iter().collect();
        let mut ids: Vec<u64> = ids.into_iter().collect();
        ids.sort_by_key(|id| self.born.get(id).copied().unwrap_or(i32::MAX));
        ids
    }

    pub fn near(&self, id: u64) -> Near {
        let of = |map: &BTreeMap<u64, BTreeSet<u64>>| map.get(&id).cloned().unwrap_or_default();
        let parents = of(&self.parents);
        let same = self.parents.iter().filter(|(_, theirs)| !theirs.is_disjoint(&parents)).map(|(child, _)| *child);
        let siblings: BTreeSet<u64> = of(&self.siblings).into_iter().chain(same).filter(|other| *other != id).collect();
        let children = self.parents.iter().filter(|(_, parents)| parents.contains(&id)).map(|(child, _)| *child);
        Near { parents: self.in_order(parents), partners: self.in_order(of(&self.partners)), siblings: self.in_order(siblings), children: self.in_order(children) }
    }

    /// Everybody who can be reached from somebody, step by step.
    pub fn all_from(&self, id: u64) -> BTreeSet<u64> {
        let (mut look, mut seen) = (vec![id], BTreeSet::new());
        while let Some(id) = look.pop() {
            if seen.insert(id) {
                let near = self.near(id);
                look.extend([near.parents, near.partners, near.siblings, near.children].concat());
            }
        }
        seen
    }

    /// The contacts who have a tree of their own, away from the user's.
    pub fn others(&self, people: &People) -> Vec<u64> {
        let mine = self.all_from(ME);
        people.living().map(|person: &Person| person.id).filter(|id| !mine.contains(id) && self.all_from(*id).len() > 1).collect()
    }

    /// The tree around one person: their parents, brothers and sisters, everybody
    /// they married, their children and grandchildren. Grandparents are there when
    /// there are no grandchildren, so that it is never more than four rows high.
    pub fn tree(&self, centre: u64) -> Tree {
        let near = self.near(centre);
        let mut draw = Drawing { family: self, tree: Tree::default(), seen: BTreeSet::from([centre]) };
        draw.seen.extend(near.siblings.iter().chain(&near.parents));
        draw.block(centre, 0.0, 2, 2, false);
        // Brothers and sisters stand on both sides, the older half on the left.
        let row = draw.row_of(2);
        let (left, right) = near.siblings.split_at(near.siblings.len().div_ceil(2));
        let edge = |least: bool| row.iter().map(|spot| spot.x).fold(if least { f32::MAX } else { f32::MIN }, if least { f32::min } else { f32::max });
        let (first, last) = (edge(true), edge(false));
        for (index, id) in left.iter().rev().enumerate() {
            draw.put(*id, first - 1.0 - index as f32, 2);
        }
        for (index, id) in right.iter().enumerate() {
            draw.put(*id, last + 1.0 + index as f32, 2);
        }
        let brood: Vec<u64> = left.iter().copied().chain([centre]).chain(right.iter().copied()).collect();
        let over = (draw.x_of(brood[0]) + draw.x_of(brood[brood.len() - 1])) / 2.0;
        let deep = draw.tree.spots.iter().any(|spot| spot.row == 4);
        if !near.parents.is_empty() {
            let older: Vec<Vec<u64>> = near.parents.iter().map(|parent| if deep { Vec::new() } else { self.near(*parent).parents }).collect();
            // Room above for two couples side by side.
            let apart = if older.iter().filter(|older| older.len() > 1).count() > 1 { 2.0 } else { 1.0 };
            for (index, parent) in near.parents.iter().enumerate() {
                let x = over + (index as f32 - (near.parents.len() - 1) as f32 / 2.0) * apart;
                draw.put(*parent, x, 1);
                let up: Vec<u64> = older[index].iter().copied().filter(|id| draw.seen.insert(*id)).collect();
                for (at, id) in up.iter().enumerate() {
                    draw.put(*id, x + at as f32 - (up.len() - 1) as f32 / 2.0, 0);
                }
                if let [one, two] = up[..] {
                    draw.tree.couples.push((one, two));
                }
                if !up.is_empty() {
                    draw.tree.descents.push(Descent { from: up, to: vec![*parent] });
                }
            }
            if let [one, two] = near.parents[..] {
                draw.tree.couples.push((one, two));
            }
        }
        if !near.parents.is_empty() || brood.len() > 1 {
            draw.tree.descents.push(Descent { from: near.parents.clone(), to: brood });
        }
        draw.finish()
    }
}

fn pair(map: &mut BTreeMap<u64, BTreeSet<u64>>, one: u64, other: u64) {
    if one != other {
        map.entry(one).or_default().insert(other);
        map.entry(other).or_default().insert(one);
    }
}

struct Drawing<'a> {
    family: &'a Family,
    tree: Tree,
    seen: BTreeSet<u64>,
}

impl Drawing<'_> {
    fn put(&mut self, id: u64, x: f32, row: usize) {
        self.tree.spots.push(Spot { id, x, row });
    }

    fn row_of(&self, row: usize) -> Vec<Spot> {
        self.tree.spots.iter().filter(|spot| spot.row == row).copied().collect()
    }

    fn x_of(&self, id: u64) -> f32 {
        self.tree.spots.iter().find(|spot| spot.id == id).map_or(0.0, |spot| spot.x)
    }

    /// Somebody, whoever they married and everybody below, from `left`. Returns how
    /// wide that is.
    fn block(&mut self, id: u64, left: f32, row: usize, below: usize, partner_first: bool) -> f32 {
        let near = self.family.near(id);
        let partners: Vec<u64> = near.partners.into_iter().filter(|partner| self.seen.insert(*partner)).collect();
        let children: Vec<u64> = if below == 0 { Vec::new() } else { near.children.into_iter().filter(|child| self.seen.insert(*child)).collect() };
        let start = self.tree.spots.len();
        let mut wide = 0.0;
        let count = children.len();
        for (index, child) in children.iter().enumerate() {
            // The eldest has their partner on the outside, and so has the youngest.
            wide += self.block(*child, left + wide, row + 1, below - 1, index == 0 && count > 1);
        }
        let couple = 1.0 + partners.len() as f32;
        let whole = f32::max(wide, couple);
        if wide > 0.0 && wide < couple {
            let shift = (couple - wide) / 2.0;
            self.tree.spots[start..].iter_mut().for_each(|spot| spot.x += shift);
        }
        // One marriage stands beside them, and a second on the other side.
        let mut line = vec![id];
        for (index, partner) in partners.iter().enumerate() {
            if (index % 2 == 0) == partner_first { line.insert(0, *partner) } else { line.push(*partner) }
        }
        let from = left + (whole - couple) / 2.0 + 0.5;
        for (index, one) in line.iter().enumerate() {
            self.put(*one, from + index as f32, row);
        }
        self.tree.couples.extend(partners.iter().map(|partner| (id, *partner)));
        // A line for each pair of parents.
        let mut broods: Vec<Descent> = Vec::new();
        for child in children {
            let other = partners.iter().copied().filter(|partner| self.family.parents.get(&child).is_some_and(|parents| parents.contains(partner)));
            let from: Vec<u64> = std::iter::once(id).chain(other).collect();
            match broods.iter_mut().find(|brood| brood.from == from) {
                Some(brood) => brood.to.push(child),
                None => broods.push(Descent { from, to: vec![child] }),
            }
        }
        self.tree.descents.extend(broods);
        whole
    }

    /// Moves everything to begin at the top left corner.
    fn finish(mut self) -> Tree {
        let spots = &mut self.tree.spots;
        let left = spots.iter().map(|spot| spot.x).fold(f32::MAX, f32::min) - 0.5;
        let top = spots.iter().map(|spot| spot.row).min().unwrap_or(0);
        for spot in spots.iter_mut() {
            spot.x -= left;
            spot.row -= top;
        }
        self.tree.width = spots.iter().map(|spot| spot.x).fold(0.0, f32::max) + 0.5;
        self.tree.rows = spots.iter().map(|spot| spot.row).max().unwrap_or(0) + 1;
        spots.sort_by(|a, b| a.row.cmp(&b.row).then(a.x.total_cmp(&b.x)));
        self.tree
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::people::Tie;

    /// Name, relation to the user, year of birth, and relations to others by name.
    fn people(list: &[(&str, &str, i32, &[(&str, &str)])]) -> People {
        let id = |name: &str| list.iter().position(|one| one.0 == name).unwrap() as u64 + 1;
        People(list.iter().map(|(name, who, year, ties)| Person { id: id(name), name: (*name).into(), who: (*who).into(), born_in: Some(*year).filter(|year| *year > 0), ties: ties.iter().map(|(how, to)| Tie { to: id(to), how: (*how).into() }).collect(), ..Person::default() }).collect())
    }

    fn hills() -> People {
        people(&[
            ("Arthur", "Father", 1909, &[]), ("Edith", "Mother", 1913, &[("wife", "Arthur")]), ("Susan", "sister", 1944, &[]), ("John", "My late husband", 1938, &[]),
            ("Anna", "Daughter", 1968, &[]), ("Michael", "Son-in-law", 1966, &[("husband", "Anna")]), ("Robert", "Son", 1971, &[]), ("Claire", "", 1973, &[("wife", "Robert")]),
            ("Lucy", "Granddaughter", 2005, &[("daughter", "Anna")]), ("Tom", "Grandson", 2008, &[("brother", "Lucy")]), ("Emily", "", 2003, &[("daughter", "Claire")]), ("Jack", "", 2006, &[("son", "Robert")]),
            ("Mrs Patel", "Friend", 1946, &[]), ("Raj", "", 1943, &[("husband", "Mrs Patel")]), ("Zoe", "Granddaughter", 2010, &[]), ("Dr Lee", "Doctor", 0, &[]),
        ])
    }

    fn names(people: &People, ids: &[u64]) -> Vec<String> {
        ids.iter().map(|id| people.get(*id).map_or("me".into(), |person| person.name.clone())).collect()
    }

    /// Nobody stands on anybody else, or outside the tree.
    fn check(tree: &Tree) {
        for (index, one) in tree.spots.iter().enumerate() {
            assert!(one.x >= 0.49 && one.x <= tree.width - 0.49 && one.row < tree.rows, "{one:?}");
            for other in &tree.spots[index + 1..] {
                assert!(one.id != other.id && (one.row != other.row || (one.x - other.x).abs() > 0.99), "{one:?} {other:?}");
            }
        }
    }

    #[test]
    fn a_family_is_drawn_as_it_is_told() {
        let people = hills();
        let family = Family::of(&people);
        let tree = family.tree(ME);
        check(&tree);
        let row = |row| names(&people, &tree.spots.iter().filter(|spot| spot.row == row).map(|spot| spot.id).collect::<Vec<_>>());
        assert_eq!((row(0), row(1)), (vec!["Arthur".to_owned(), "Edith".into()], vec!["Susan".to_owned(), "me".into(), "John".into()]));
        assert_eq!((row(2).join(" "), row(3).join(" ")), ("Michael Anna Robert Claire".to_owned(), "Lucy Tom Emily Jack".to_owned()));
        assert_eq!((tree.rows, tree.width, tree.couples.len(), tree.descents.len()), (4, 4.0, 4, 4));
        // John is their father, because he is married to the user.
        assert!(tree.descents.iter().any(|line| names(&people, &line.from) == ["me", "John"] && names(&people, &line.to) == ["Anna", "Robert"]));
        // Nobody says whose daughter Zoe is, so it is not guessed.
        assert_eq!(names(&people, &family.unplaced), ["Zoe"]);
        assert_eq!(names(&people, &family.others(&people)), ["Raj", "Mrs Patel"].iter().rev().map(|name| (*name).to_owned()).collect::<Vec<_>>());
    }

    #[test]
    fn the_tree_can_be_seen_from_anybody() {
        let people = hills();
        let family = Family::of(&people);
        for person in &people.0 {
            check(&family.tree(person.id));
        }
        // From Tom there are no grandchildren, so his grandparents are shown.
        let tom = family.tree(10);
        assert_eq!((tom.rows, tom.spots.iter().filter(|spot| spot.row == 0).count()), (3, 2));
        let anna = family.near(5);
        assert_eq!((names(&people, &anna.parents), names(&people, &anna.partners), names(&people, &anna.siblings), names(&people, &anna.children)), (vec!["John".into(), "me".into()], vec!["Michael".into()], vec!["Robert".into()], vec!["Lucy".into(), "Tom".into()]));
    }

    #[test]
    fn muddles_and_large_families_are_still_drawn() {
        // Each is said to be the other's child, and somebody is their own sister.
        let muddle = people(&[("A", "son", 0, &[("son", "B"), ("sister", "A")]), ("B", "", 0, &[("son", "A")]), ("C", "sister", 0, &[("wife", "A")])]);
        let family = Family::of(&muddle);
        (0..=3).for_each(|id| check(&family.tree(id)));
        // Married twice, with children from each.
        let twice = people(&[("Ann", "Wife", 1940, &[]), ("Bea", "Wife", 1950, &[]), ("C", "Son", 1965, &[("son", "Ann")]), ("D", "Son", 1980, &[("son", "Bea")]), ("E", "Brother", 1935, &[]), ("F", "Brother", 1945, &[]), ("G", "Sister", 1947, &[])]);
        let tree = Family::of(&twice).tree(ME);
        check(&tree);
        assert_eq!(tree.descents.iter().filter(|line| line.from.len() == 2).count(), 2);
        // Without parents, a line still joins brothers and sisters.
        assert!(tree.descents.iter().any(|line| line.from.is_empty() && line.to.len() == 4));
        check(&Family::of(&People::default()).tree(ME));
    }

    #[test]
    fn somebody_who_has_died_is_only_on_the_tree() {
        let mut people = hills();
        let john = people.0.iter_mut().find(|person| person.name == "John").unwrap();
        (john.died, john.email) = (Some(2019), "john@garden.test".into());
        assert_eq!(john.years(), "1938 – 2019");
        assert!(people.mentioned("ring John").is_none() && people.with_email("john@garden.test").is_none());
        assert!(Family::of(&people).near(ME).partners.contains(&4));
    }

    #[test]
    fn it_asks_whose_only_when_that_is_not_plain() {
        let people = people(&[
            ("John", "Husband", 1938, &[]), ("Anna", "Daughter", 1968, &[]), ("Robert", "Son", 1971, &[]), ("Susan", "Sister", 1944, &[]),
            ("Edith", "Mother", 1913, &[]), ("Tom", "Grandson", 2008, &[("son", "Anna")]), ("Joan", "Aunt", 1920, &[("sister", "Edith")]),
        ]);
        let family = Family::of(&people);
        let asked = |who: &str| whose(who).map(|whose| (whose.question("Pat"), names(&people, &whose.likely(&family, &people)).join(" ")));
        for (who, question, likely) in [
            ("Granddaughter", "Whose daughter is Pat?", "Anna Robert"), ("my grandson", "Whose son is Pat?", "Anna Robert"), ("Son-in-law", "Who is Pat married to?", "Anna Robert"),
            ("Mother-in-law", "Whose mother is Pat?", "John"), ("Grandfather", "Whose father is Pat?", "Edith"), ("Uncle", "Whose brother is Pat?", "Edith"), ("Niece", "Whose daughter is Pat?", "Susan"),
            ("Cousin", "Whose child is Pat?", "Joan"), ("Great-grandson", "Whose son is Pat?", "Tom"), ("Stepdaughter", "Whose daughter is Pat?", "John"),
            ("Sister-in-law", "Whose sister is Pat, or who is Pat married to?", "John Susan"),
        ] {
            assert_eq!(asked(who), Some((question.into(), likely.into())), "{who}");
        }
        for who in ["Daughter", "Husband", "Friend", "Doctor", "", "Great friend", "Friend from church"] {
            assert_eq!(asked(who), None, "{who}");
        }
        // A husband's sister, and a sister's wife, are both sisters-in-law.
        let law = whose("Sister-in-law").unwrap();
        assert_eq!([1, 4].map(|to| law.how(&family, to)), ["sister", "wife"]);
        // Each family word in the list has a place on the tree, or asks for one.
        for who in KNOWN_AS[..2].iter().flat_map(|(_, all)| *all) {
            assert!(whose(who).is_some() || kin(who).is_some(), "{who}");
        }
        assert!(KNOWN_AS[2].1.iter().all(|who| whose(who).is_none() && kin(who).is_none()));
        assert_eq!([(2, "son"), (4, "Daughter"), (1, "mother"), (6, "son")].map(|(to, how)| known_through(&family, to, how)), [Some("Grandson"), Some("Niece"), Some("Mother-in-law"), None]);
    }
}
