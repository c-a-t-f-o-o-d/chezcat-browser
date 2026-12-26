use super::*;

/// A value of a table: a number, or a part that an offset names.
pub(crate) enum Item { N(u16), Part(Vec<u8>), Far(Vec<u8>), T(Tag) }
use Item::*;

pub(crate) fn build(items: Vec<Item>) -> Vec<u8> {
    let head: usize = items.iter().map(|item| if matches!(item, N(_) | Part(_)) { 2 } else { 4 }).sum();
    let (mut out, mut rest) = (Vec::new(), Vec::new());
    for item in items {
        match item {
            N(value) => out.extend(value.to_be_bytes()),
            T(tag) => out.extend(tag),
            Part(data) => { out.extend(((head + rest.len()) as u16).to_be_bytes()); rest.extend(data); }
            Far(data) => { out.extend(((head + rest.len()) as u32).to_be_bytes()); rest.extend(data); }
        }
    }
    out.extend(rest);
    out
}

pub(crate) fn list(values: &[u16]) -> Vec<Item> { std::iter::once(N(values.len() as u16)).chain(values.iter().map(|value| N(*value))).collect() }
fn numbers(values: &[u16]) -> Vec<u8> { values.iter().flat_map(|value| value.to_be_bytes()).collect() }
fn join<const N: usize>(parts: [Vec<Item>; N]) -> Vec<u8> { build(parts.into_iter().flatten().collect()) }
pub(crate) fn cover(glyphs: &[u16]) -> Vec<u8> { join([vec![N(1)], list(glyphs)]) }
fn cover_ranges(ranges: &[[u16; 3]]) -> Vec<u8> { numbers(&[&[2, ranges.len() as u16][..], &ranges.concat()].concat()) }
/// Glyphs from the first one on with these classes.
fn classes(first: u16, values: &[u16]) -> Vec<u8> { join([vec![N(1), N(first)], list(values)]) }
fn class_ranges(ranges: &[[u16; 3]]) -> Vec<u8> { cover_ranges(ranges) }

#[derive(Clone)]
pub(crate) struct Lookup { kind: u16, flags: u16, set: Option<u16>, rules: Vec<Vec<u8>> }
pub(crate) fn lookup(kind: u16, flags: u16, rules: Vec<Vec<u8>>) -> Lookup { Lookup { kind, flags, set: None, rules } }

/// A table with one script, whose features use the lookups with these numbers.
pub(crate) fn table(script: &Tag, features: &[(&Tag, &[u16])], lookups: Vec<Lookup>) -> Vec<u8> {
    let all: Vec<u16> = (0..features.len() as u16).collect();
    let system = join([vec![N(0), N(0xffff)], list(&all)]);
    build(vec![N(1), N(0), Part(build(vec![N(1), T(*script), Part(build(vec![Part(system), N(0)]))])), Part(feature_list(features)), Part(lookup_list(lookups))])
}

/// A table with one script, whose features count for one language only.
pub(crate) fn table_in(script: &Tag, language: &Tag, features: &[(&Tag, &[u16])], lookups: Vec<Lookup>) -> Vec<u8> {
    let system = |features: &[u16]| join([vec![N(0), N(0xffff)], list(features)]);
    let all: Vec<u16> = (0..features.len() as u16).collect();
    let script_table = build(vec![Part(system(&[])), N(1), T(*language), Part(system(&all))]);
    build(vec![N(1), N(0), Part(build(vec![N(1), T(*script), Part(script_table)])), Part(feature_list(features)), Part(lookup_list(lookups))])
}

fn feature_list(features: &[(&Tag, &[u16])]) -> Vec<u8> {
    build(std::iter::once(N(features.len() as u16)).chain(features.iter().flat_map(|(tag, lookups)| [T(**tag), Part(join([vec![N(0)], list(lookups)]))])).collect())
}

fn lookup_list(lookups: Vec<Lookup>) -> Vec<u8> {
    build(std::iter::once(N(lookups.len() as u16)).chain(lookups.into_iter().map(|lookup| {
        let mut items = vec![N(lookup.kind), N(lookup.flags), N(lookup.rules.len() as u16)];
        items.extend(lookup.rules.into_iter().map(Part));
        items.extend(lookup.set.map(N));
        Part(build(items))
    })).collect())
}

pub(crate) fn single(pairs: &[(u16, u16)]) -> Vec<u8> {
    let (from, to): (Vec<u16>, Vec<u16>) = pairs.iter().copied().unzip();
    join([vec![N(2), Part(cover(&from))], list(&to)])
}
/// One rule for each first glyph: the other glyphs, and what they become.
pub(crate) fn ligatures(sets: &[(u16, &[(&[u16], u16)])]) -> Vec<u8> {
    let covered: Vec<u16> = sets.iter().map(|set| set.0).collect();
    let mut items = vec![N(1), Part(cover(&covered)), N(sets.len() as u16)];
    items.extend(sets.iter().map(|(_, rules)| Part(build(std::iter::once(N(rules.len() as u16)).chain(rules.iter().map(|(rest, glyph)| {
        Part(numbers(&[&[*glyph, rest.len() as u16 + 1][..], rest].concat()))
    })).collect()))));
    build(items)
}
/// Lists of glyphs that replace one, all of them or one of them.
pub(crate) fn multiple(sets: &[(u16, &[u16])]) -> Vec<u8> {
    let covered: Vec<u16> = sets.iter().map(|set| set.0).collect();
    let mut items = vec![N(1), Part(cover(&covered)), N(sets.len() as u16)];
    items.extend(sets.iter().map(|(_, glyphs)| Part(build(list(glyphs)))));
    build(items)
}
fn covers(sets: &[&[u16]]) -> Vec<Item> { std::iter::once(N(sets.len() as u16)).chain(sets.iter().map(|set| Part(cover(set)))).collect() }
fn actions(actions: &[[u16; 2]]) -> Vec<Item> { std::iter::once(N(actions.len() as u16)).chain(actions.concat().into_iter().map(N)).collect() }
fn chained(before: &[&[u16]], input: &[&[u16]], after: &[&[u16]], then: &[[u16; 2]]) -> Vec<u8> {
    join([vec![N(3)], covers(before), covers(input), covers(after), actions(then)])
}
fn signed_word(value: i16) -> u16 { value as u16 }
pub(crate) fn point(x: i16, y: i16) -> Vec<u8> { numbers(&[1, signed_word(x), signed_word(y)]) }
/// Marks with the point of each, on glyphs with one point for each of their
/// parts. All marks have the same class.
fn mark_array(marks: &[(u16, [i16; 2])]) -> Vec<u8> {
    build(std::iter::once(N(marks.len() as u16)).chain(marks.iter().flat_map(|(_, at)| [N(0), Part(point(at[0], at[1]))])).collect())
}
pub(crate) fn marks_on(marks: &[(u16, [i16; 2])], bases: &[(u16, [i16; 2])]) -> Vec<u8> {
    let glyphs = |list: &[(u16, [i16; 2])]| cover(&list.iter().map(|item| item.0).collect::<Vec<_>>());
    let places = build(std::iter::once(N(bases.len() as u16)).chain(bases.iter().map(|(_, at)| Part(point(at[0], at[1])))).collect());
    build(vec![N(1), Part(glyphs(marks)), Part(glyphs(bases)), N(1), Part(mark_array(marks)), Part(places)])
}

/// Glyphs 1 to 19 are letters, 20 to 29 ligatures and 30 to 39 marks.
pub(crate) fn definitions() -> Vec<u8> {
    build(vec![N(1), N(2), Part(class_ranges(&[[1, 19, 1], [20, 29, 2], [30, 39, 3]])), N(0), N(0), Part(classes(30, &[1, 1, 2, 2])),
        Part(build(vec![N(1), N(2), Far(cover(&[30])), Far(cover(&[32, 33]))]))])
}

/// The classes of ranges of glyphs and nothing else.
pub(crate) fn definitions_of(ranges: &[[u16; 3]]) -> Vec<u8> { build(vec![N(1), N(0), Part(class_ranges(ranges)), N(0), N(0), N(0)]) }
/// Changes of the advance of one glyph before others.
pub(crate) fn pairs(first: u16, next: &[(u16, i16)]) -> Vec<u8> {
    let set = build(std::iter::once(N(next.len() as u16)).chain(next.iter().flat_map(|(glyph, value)| [N(*glyph), N(signed_word(*value))])).collect());
    build(vec![N(1), Part(cover(&[first])), N(4), N(0), N(1), Part(set)])
}

/// A change of the height of some glyphs.
pub(crate) fn shorter(glyphs: &[u16], height: i16) -> Vec<u8> { join([vec![N(1), Part(cover(glyphs)), N(8), N(signed_word(height))]]) }

fn run(glyphs: &[u16]) -> Vec<Slot> {
    glyphs.iter().enumerate().map(|(cluster, &glyph)| Slot { glyph, cluster, features: 1, mark: (30..40).contains(&glyph), advance: 100.0, ..Slot::default() }).collect()
}
fn glyphs(run: &[Slot]) -> Vec<u16> { run.iter().map(|slot| slot.glyph).collect() }

const TEST: &Tag = b"test";
fn features() -> Vec<Feature> { vec![(*TEST, 1)] }

/// Apply the lookups to glyphs. The first ones belong to the feature.
fn substituted(direct: &[u16], lookups: Vec<Lookup>, input: &[u16]) -> Vec<Slot> {
    let (own, gdef) = (table(b"latn", &[(TEST, direct)], lookups), definitions());
    let tables = Tables { definitions: Some(&gdef), substitution: Some(&own), positioning: None, ..Tables::default() };
    let plan = tables.plan(&[*b"latn"], &[], &[features()], &[], &[]);
    let mut run = run(input);
    tables.substitute(&plan, &mut run, false, |_, _| {});
    run
}
fn after(direct: &[u16], lookups: Vec<Lookup>, input: &[u16]) -> Vec<u16> { glyphs(&substituted(direct, lookups, input)) }

/// Place of each glyph on the line, from the left, and the advance of all.
fn placed(lookups: Vec<Lookup>, mut run: Vec<Slot>, rtl: bool) -> (Vec<[f32; 2]>, f32) {
    let all: Vec<u16> = (0..lookups.len() as u16).collect();
    let (own, gdef) = (table(b"latn", &[(TEST, &all)], lookups), definitions());
    let tables = Tables { definitions: Some(&gdef), substitution: None, positioning: Some(&own), ..Tables::default() };
    let plan = tables.plan(&[*b"latn"], &[], &[], &features(), &[]);
    tables.position(&plan, &mut run, rtl);
    lines(&run, rtl)
}
fn lines(run: &[Slot], rtl: bool) -> (Vec<[f32; 2]>, f32) {
    let width: f32 = run.iter().map(|slot| slot.advance).sum();
    let mut pen = if rtl { width } else { 0.0 };
    let places = run.iter().map(|slot| {
        if rtl { pen -= slot.advance; }
        let place = [pen + slot.x, slot.y];
        if !rtl { pen += slot.advance; }
        place
    }).collect();
    (places, width)
}

#[test]
fn coverage_and_classes_have_two_forms_each() {
    let ranges = cover_ranges(&[[3, 5, 0], [9, 9, 3], [20, 40, 4]]);
    assert_eq!([2, 3, 5, 6, 9, 20, 40, 41].map(|glyph| covered(&ranges, glyph)), [None, Some(0), Some(2), None, Some(3), Some(4), Some(24), None]);
    assert_eq!([4, 5, 6, 9].map(|glyph| covered(&cover(&[5, 9, 12]), glyph)), [None, Some(0), None, Some(1)]);
    let two = class_ranges(&[[3, 5, 7], [9, 9, 1]]);
    assert_eq!([2, 3, 5, 6, 9, 10].map(|glyph| class(Some(&two), glyph)), [0, 7, 7, 0, 1, 0]);
    let one = classes(4, &[2, 0, 3]);
    assert_eq!([3, 4, 5, 6, 7].map(|glyph| class(Some(&one), glyph)), [0, 2, 0, 3, 0]);
    assert_eq!((class(None, 4), covered(&numbers(&[3, 0]), 4), class(Some(&numbers(&[3, 0, 0])), 4)), (0, None, 0));
}

#[test]
fn glyphs_are_replaced_one_by_one_or_by_several() {
    let shift = join([vec![N(1), Part(cover(&[1, 2])), N(signed_word(-1))]]);
    assert_eq!(after(&[0], vec![lookup(1, 0, vec![shift])], &[1, 2, 3]), [0, 1, 3]);
    assert_eq!(after(&[0], vec![lookup(1, 0, vec![single(&[(2, 9)]), single(&[(2, 8), (3, 7)])])], &[1, 2, 3]), [1, 9, 7]);
    let split = substituted(&[0], vec![lookup(2, 0, vec![multiple(&[(2, &[5, 6, 7]), (3, &[]), (4, &[8])])])], &[1, 2, 3, 4]);
    assert_eq!((glyphs(&split), split.iter().map(|slot| slot.cluster).collect::<Vec<_>>()), (vec![1, 5, 6, 7, 8], vec![0, 1, 1, 1, 3]));
    let choice = join([vec![N(1), Part(cover(&[2])), N(1), Part(build(list(&[14, 15])))]]);
    assert_eq!(after(&[0], vec![lookup(3, 0, vec![choice])], &[2, 3]), [14, 3]);
}

#[test]
fn lookups_follow_their_order_and_not_that_of_the_features() {
    let lookups = || vec![lookup(1, 0, vec![single(&[(1, 2)])]), lookup(1, 0, vec![single(&[(2, 3)])]), lookup(1, 0, vec![single(&[(3, 1)])])];
    assert_eq!(after(&[2, 0, 1], lookups(), &[1, 2, 3]), [1, 1, 1]);
    assert_eq!(after(&[1, 0], lookups(), &[1, 2, 3]), [3, 3, 3]);
    // Each stage has the lookups of its own features.
    let own = table(b"latn", &[(b"late", &[0]), (b"rare", &[2]), (b"soon", &[1])], lookups());
    let tables = Tables { substitution: Some(&own), ..Tables::default() };
    let plan = tables.plan(&[*b"latn"], &[], &[vec![(*b"soon", 1)], vec![(*b"late", 2)]], &[], &[]);
    let mut run = run(&[1, 1, 2]);
    run[1].features = 3;
    let mut stages = Vec::new();
    tables.substitute(&plan, &mut run, false, |stage, run| stages.push((stage, glyphs(run))));
    assert_eq!((glyphs(&run), stages), (vec![1, 2, 3], vec![(0, vec![1, 1, 2]), (1, vec![1, 1, 3])]));
}

#[test]
fn ligatures_take_the_first_rule_that_matches_and_look_through_marks() {
    let rules = || vec![ligatures(&[(1, &[(&[1, 2], 20), (&[1], 21), (&[2], 22)])])];
    assert_eq!(after(&[0], vec![lookup(4, 0, rules())], &[1, 1, 2, 1, 1, 1, 2, 1]), [20, 21, 22, 1]);
    let joined = substituted(&[0], vec![lookup(4, 0, rules())], &[3, 1, 1, 2, 3]);
    assert_eq!(joined.iter().map(|slot| (slot.glyph, slot.cluster)).collect::<Vec<_>>(), [(3, 0), (20, 1), (3, 4)]);
    assert_eq!(after(&[0], vec![lookup(4, 0, rules())], &[1, 30, 2]), [1, 30, 2]);
    // The marks stay behind the ligature and know their part.
    let marked = substituted(&[0], vec![lookup(4, 8, rules())], &[1, 30, 1, 31, 32, 2, 33]);
    assert_eq!(marked.iter().map(|slot| (slot.glyph, slot.component)).collect::<Vec<_>>(), [(20, 0), (30, 1), (31, 2), (32, 2), (33, 0)]);
    assert!(marked[1..4].iter().all(|slot| slot.ligature == marked[0].ligature && slot.cluster == 0));
}

#[test]
fn flags_and_sets_choose_the_marks_that_count() {
    let rules = || vec![ligatures(&[(1, &[(&[2], 20)])])];
    let with = |flags, set, input: &[u16]| after(&[0], vec![Lookup { set, ..lookup(4, flags, rules()) }], input);
    // Marks 30 and 31 have attachment class 1, and 32 and 33 class 2.
    assert_eq!(with(0x200, None, &[1, 30, 2]), [20, 30]);
    assert_eq!(with(0x200, None, &[1, 32, 2]), [1, 32, 2]);
    // The second set has the marks 32 and 33. Other marks are left out.
    assert_eq!(with(0x10, Some(1), &[1, 30, 2]), [20, 30]);
    assert_eq!(with(0x10, Some(1), &[1, 33, 2]), [1, 33, 2]);
    assert_eq!(with(0x10, Some(7), &[1, 33, 2]), [20, 33]);
    // Without base glyphs or ligatures.
    let next = |flags, input: &[u16]| after(&[0], vec![lookup(4, flags, vec![ligatures(&[(30, &[(&[31], 32)])])])], input);
    assert_eq!((next(2, &[30, 5, 31]), next(4, &[30, 5, 31]), next(4, &[30, 25, 31])), (vec![32, 5], vec![30, 5, 31], vec![32, 25]));
}

#[test]
fn contexts_come_as_glyphs_classes_and_coverage() {
    let change = || lookup(1, 0, vec![single(&[(2, 12), (3, 13)])]);
    let glyph_rule = |rest: &[u16], then: &[[u16; 2]]| build([vec![N(rest.len() as u16 + 1), N(then.len() as u16)], rest.iter().map(|value| N(*value)).collect(), then.concat().into_iter().map(N).collect()].into_iter().flatten().collect());
    let set = |rules: Vec<Vec<u8>>| build(std::iter::once(N(rules.len() as u16)).chain(rules.into_iter().map(Part)).collect());
    let one = join([vec![N(1), Part(cover(&[1])), N(1), Part(set(vec![glyph_rule(&[2, 9], &[]), glyph_rule(&[2, 3], &[[2, 0], [1, 0]])]))]]);
    assert_eq!(after(&[1], vec![change(), lookup(5, 0, vec![one])], &[1, 2, 3, 2, 1, 2]), [1, 12, 13, 2, 1, 2]);
    // Class 1 is glyph 1, class 2 are the glyphs 2 and 3.
    let two = join([vec![N(2), Part(cover(&[1, 4])), Part(classes(1, &[1, 2, 2])), N(3), N(0), Part(set(vec![glyph_rule(&[2], &[[1, 0]])])), N(0)]]);
    assert_eq!(after(&[1], vec![change(), lookup(5, 0, vec![two])], &[1, 3, 3, 4, 3, 1, 2]), [1, 13, 3, 4, 3, 1, 12]);
    let three = join([vec![N(3), N(2), N(1), Part(cover(&[1, 2])), Part(cover(&[2, 3])), N(1), N(0)]]);
    assert_eq!(after(&[1], vec![change(), lookup(5, 0, vec![three])], &[1, 3, 3, 2, 2]), [1, 13, 3, 2, 12]);

    let chain_rule = |before: &[u16], rest: &[u16], after: &[u16], then: &[[u16; 2]]| {
        let mut own = list(&[&[0][..], rest].concat());
        own.remove(1);
        join([list(before), own, list(after), actions(then)])
    };
    let one = join([vec![N(1), Part(cover(&[2])), N(1), Part(set(vec![chain_rule(&[5, 6], &[3], &[7], &[[0, 0], [1, 0]])]))]]);
    // The glyphs before are listed from the nearest one on.
    assert_eq!(after(&[1], vec![change(), lookup(6, 0, vec![one])], &[6, 5, 2, 3, 7, 5, 6, 2, 3, 7]), [6, 5, 12, 13, 7, 5, 6, 2, 3, 7]);
    let two = join([vec![N(2), Part(cover(&[2, 3])), Part(classes(5, &[4])), Part(classes(2, &[1, 1])), Part(classes(7, &[6])), N(2), N(0), Part(set(vec![chain_rule(&[4], &[1], &[6], &[[0, 0], [1, 0]])]))]]);
    assert_eq!(after(&[1], vec![change(), lookup(6, 0, vec![two])], &[5, 3, 2, 7, 5, 2, 2]), [5, 13, 12, 7, 5, 2, 2]);
    let three = chained(&[&[5]], &[&[2]], &[&[7], &[8, 9]], &[[0, 0]]);
    assert_eq!(after(&[1], vec![change(), lookup(6, 0, vec![three])], &[5, 2, 7, 9, 5, 2, 7, 7]), [5, 12, 7, 9, 5, 2, 7, 7]);
}

#[test]
fn rules_inside_of_a_context_follow_glyphs_that_come_and_go() {
    // The ligature takes the first two places, so that the third one is second.
    let input: &[&[u16]] = &[&[1], &[2], &[3]];
    let lookups = |first: Lookup| vec![first, lookup(1, 0, vec![single(&[(3, 13), (7, 17)])]), lookup(6, 0, vec![chained(&[], input, &[], &[[0, 0], [1, 1]])])];
    assert_eq!(after(&[2], lookups(lookup(4, 0, vec![ligatures(&[(1, &[(&[2], 20)])])])), &[1, 2, 3, 1, 2, 3]), [20, 13, 20, 13]);
    // New glyphs have places of their own.
    assert_eq!(after(&[2], lookups(lookup(2, 0, vec![multiple(&[(1, &[6, 7])])])), &[1, 2, 3, 3]), [6, 17, 2, 3, 3]);
    assert_eq!(after(&[2], lookups(lookup(2, 0, vec![multiple(&[(1, &[])])])), &[1, 2, 3]), [2, 13]);
    // A context that names itself ends.
    assert_eq!(after(&[0], vec![lookup(6, 0, vec![chained(&[], &[&[1]], &[], &[[0, 0]])])], &[1, 1]), [1, 1]);
}

#[test]
fn reverse_rules_start_at_the_end_and_extensions_reach_far() {
    let reverse = join([vec![N(1), Part(cover(&[1]))], covers(&[]), covers(&[&[2, 9]]), list(&[9])]);
    assert_eq!(after(&[0], vec![lookup(8, 0, vec![reverse.clone()])], &[1, 1, 1, 2, 1]), [9, 9, 9, 2, 1]);
    let extension = |kind, rules| build(vec![N(1), N(kind), Far(rules)]);
    assert_eq!(after(&[0, 1], vec![lookup(7, 0, vec![extension(8, reverse)]), lookup(7, 0, vec![extension(1, single(&[(2, 5)]))])], &[1, 1, 2]), [9, 9, 5]);
}

#[test]
fn joiners_are_looked_through_and_barriers_are_not() {
    let own = table(b"latn", &[(TEST, &[0, 1])], vec![lookup(4, 0, vec![ligatures(&[(1, &[(&[2], 20)])])]), lookup(6, 0, vec![chained(&[&[1]], &[&[3]], &[], &[[0, 2]])]), lookup(1, 0, vec![single(&[(3, 13)])])]);
    let tables = Tables { substitution: Some(&own), ..Tables::default() };
    let plan = tables.plan(&[*b"latn"], &[], &[features()], &[], &[]);
    let with = |hidden, input: &[u16]| {
        let mut run = run(input);
        run[1].hidden = hidden;
        tables.substitute(&plan, &mut run, false, |_, _| {});
        glyphs(&run)
    };
    assert_eq!((with(Hidden::Clear, &[1, 0, 2]), with(Hidden::Barrier, &[1, 0, 2]), with(Hidden::No, &[1, 0, 2])), (vec![20, 0], vec![1, 0, 2], vec![1, 0, 2]));
    assert_eq!((with(Hidden::Clear, &[1, 0, 3]), with(Hidden::Barrier, &[1, 0, 3]), with(Hidden::No, &[1, 0, 3])), (vec![1, 0, 13], vec![1, 0, 13], vec![1, 0, 3]));
}

#[test]
fn values_and_pairs_move_glyphs() {
    // Place, height and advance.
    let one = join([vec![N(1), Part(cover(&[2])), N(7), N(10), N(signed_word(-20)), N(5)]]);
    assert_eq!(placed(vec![lookup(1, 0, vec![one])], run(&[1, 2, 3]), false), (vec![[0.0, 0.0], [110.0, -20.0], [205.0, 0.0]], 305.0));
    // The change of the height is for vertical text and moves nothing here.
    let tall = join([vec![N(1), Part(cover(&[2])), N(10), N(5), N(signed_word(-250))]]);
    let own = table(b"latn", &[(TEST, &[0])], vec![lookup(1, 0, vec![tall])]);
    let tables = Tables { positioning: Some(&own), ..Tables::default() };
    let mut slots = run(&[1, 2]);
    tables.position(&tables.plan(&[*b"latn"], &[], &[], &features(), &[]), &mut slots, false);
    assert_eq!(slots.iter().map(|slot| (slot.y, slot.advance, slot.down)).collect::<Vec<_>>(), [(0.0, 100.0, 0.0), (5.0, 100.0, -250.0)]);
    let two = join([vec![N(2), Part(cover(&[2, 3])), N(4), N(2), N(7), N(signed_word(-7))]]);
    assert_eq!(placed(vec![lookup(1, 0, vec![two])], run(&[1, 2, 3]), false).1, 300.0);
    let set = |pairs: &[[u16; 3]]| build(std::iter::once(N(pairs.len() as u16)).chain(pairs.concat().into_iter().map(N)).collect());
    let rows_of = |rows: Vec<Vec<u8>>, glyphs: &[u16], second: u16| build([vec![N(1), Part(cover(glyphs)), N(4), N(second), N(rows.len() as u16)], rows.into_iter().map(Part).collect::<Vec<_>>()].into_iter().flatten().collect());
    let kern = |second| rows_of(vec![set(&[[2, signed_word(-10), 1], [5, signed_word(-20), 2], [9, 3, 3]].map(|pair| if second == 0 { [pair[0], pair[1], 0] } else { pair }))], &[1], second);
    // With a value for the second glyph the next pair starts after it.
    assert_eq!(placed(vec![lookup(2, 0, vec![kern(4)])], run(&[1, 5, 1, 2]), false).1, 400.0 - 20.0 + 2.0 - 10.0 + 1.0);
    let size = |rows: &[(u16, i16)]| build(std::iter::once(N(rows.len() as u16)).chain(rows.iter().flat_map(|(glyph, value)| [N(*glyph), N(signed_word(*value))])).collect());
    let plain = rows_of(vec![size(&[(1, -5), (2, -10)])], &[1], 0);
    assert_eq!(placed(vec![lookup(2, 8, vec![plain])], run(&[1, 1, 30, 2]), false), (vec![[0.0, 0.0], [95.0, 0.0], [185.0, 0.0], [185.0, 0.0]], 285.0));
    // Rows for the classes of the first glyph, columns for the second one.
    let grid = join([vec![N(2), Part(cover(&[1, 2])), N(4), N(0), Part(classes(2, &[1])), Part(classes(3, &[1])), N(2), N(2)], [0, 11, 22, 33].map(N).into()]);
    assert_eq!(placed(vec![lookup(2, 0, vec![grid])], run(&[1, 3, 2, 3, 2, 1, 1]), false).1, 700.0 + 11.0 + 33.0 + 22.0);
    // The first table that covers the pair ends the search.
    let own = table(b"latn", &[(b"kern", &[0])], vec![lookup(2, 0, vec![])]);
    let plan = |table: &[u8]| Tables { positioning: Some(table), ..Tables::default() }.plan(&[*b"latn"], &[], &[], &[], &[]);
    assert!(plan(&own).kerning && !plan(&table(b"latn", &[(b"mark", &[0])], vec![lookup(2, 0, vec![])])).kerning);
}

#[test]
fn marks_sit_on_letters_ligatures_and_other_marks() {
    let bases = || lookup(4, 0, vec![marks_on(&[(30, [10, 0]), (31, [20, 5])], &[(1, [50, 70]), (2, [40, 90])])]);
    let (places, width) = placed(vec![bases()], run(&[1, 30, 2, 31, 30, 3, 30]), false);
    // The third mark also goes to the letter, and the last letter has no point.
    assert_eq!((places, width), (vec![[0.0, 0.0], [40.0, 70.0], [100.0, 0.0], [120.0, 85.0], [130.0, 90.0], [200.0, 0.0], [300.0, 0.0]], 300.0));
    // From right to left the letters stand at the other end.
    assert_eq!(placed(vec![bases()], run(&[1, 30, 2]), true), (vec![[100.0, 0.0], [140.0, 70.0], [0.0, 0.0]], 200.0));
    let stack = || lookup(6, 0, vec![marks_on(&[(30, [10, 0]), (31, [20, 5])], &[(30, [15, 30])])]);
    assert_eq!(placed(vec![bases(), stack()], run(&[1, 30, 30, 31]), false).0, [[0.0, 0.0], [40.0, 70.0], [45.0, 100.0], [40.0, 125.0]]);

    // Each part of a ligature has its own point.
    let parts = build(vec![N(2), Part(point(20, 60)), Part(point(80, 65))]);
    let own = build(vec![N(1), Part(cover(&[30, 31])), Part(cover(&[20])), N(1), Part(mark_array(&[(30, [10, 0]), (31, [0, 0])])), Part(build(vec![N(1), Part(parts)]))]);
    let joined = substituted(&[0], vec![lookup(4, 8, vec![ligatures(&[(1, &[(&[2], 20)])])])], &[1, 30, 2, 31, 31]);
    assert_eq!(placed(vec![lookup(5, 0, vec![own]), stack()], joined, false).0, [[0.0, 0.0], [10.0, 60.0], [80.0, 65.0], [80.0, 65.0]]);
}

#[test]
fn cursive_letters_meet_at_their_points() {
    let ends = |glyph: u16, entry: [i16; 2], exit: [i16; 2]| build(vec![N(1), Part(cover(&[glyph])), N(1), Part(point(entry[0], entry[1])), Part(point(exit[0], exit[1]))]);
    let cursive = |flags| lookup(3, flags, vec![ends(1, [10, 0], [90, 20])]);
    // Each letter starts higher than the one before it.
    assert_eq!(placed(vec![cursive(0)], run(&[1, 1, 1]), false), (vec![[0.0, 0.0], [80.0, 20.0], [160.0, 40.0]], 260.0));
    // With the other flag the last one stays on the line.
    assert_eq!(placed(vec![cursive(1)], run(&[1, 1, 1]), false).0, [[0.0, -40.0], [80.0, -20.0], [160.0, 0.0]]);
    let rtl = lookup(3, 1, vec![ends(1, [95, 0], [5, 10])]);
    let (places, width) = placed(vec![rtl], run(&[1, 1, 1]), true);
    // The entry of each letter lies on the exit of the one to its right.
    assert_eq!(places.windows(2).map(|pair| [pair[1][0] + 95.0 - (pair[0][0] + 5.0), pair[1][1] - (pair[0][1] + 10.0)]).collect::<Vec<_>>(), [[0.0, 0.0]; 2]);
    assert_eq!((places[2][1], width), (0.0, 95.0 + 90.0 + 95.0));
}

#[test]
fn scripts_and_languages_choose_the_features() {
    let system = |required: u16, features: &[u16]| join([vec![N(0), N(required)], list(features)]);
    let script = |default: Option<Vec<u8>>, own: Vec<(&Tag, Vec<u8>)>| build([vec![default.map_or(N(0), Part), N(own.len() as u16)], own.into_iter().flat_map(|(tag, data)| [T(*tag), Part(data)]).collect()].into_iter().flatten().collect());
    let scripts = build(vec![N(3), T(*b"DFLT"), Part(script(Some(system(0xffff, &[0])), vec![])), T(*b"grek"), Part(script(None, vec![(b"PGR ", system(1, &[]))])), T(*b"latn"), Part(script(Some(system(2, &[0])), vec![(b"TRK ", system(0xffff, &[1]))]))]);
    let own = build(vec![N(1), N(0), Part(scripts), Part(feature_list(&[(TEST, &[0]), (TEST, &[1]), (b"odd ", &[2])])),
        Part(lookup_list((0..3).map(|index| lookup(1, 0, vec![single(&[(1 + index, 11 + index)])])).collect()))]);
    let tables = Tables { substitution: Some(&own), ..Tables::default() };
    let with = |scripts: &[Tag], languages: &[Tag]| {
        let mut run = run(&[1, 2, 3]);
        tables.substitute(&tables.plan(scripts, languages, &[features()], &[], &[]), &mut run, false, |_, _| {});
        glyphs(&run)
    };
    // A required feature counts with any name.
    assert_eq!(with(&[*b"latn"], &[]), [11, 2, 13]);
    assert_eq!(with(&[*b"latn"], &[*b"AZE ", *b"TRK "]), [1, 12, 3]);
    assert_eq!(with(&[*b"grek"], &[]), [1, 2, 3]);
    assert_eq!(with(&[*b"grek"], &[*b"PGR "]), [1, 12, 3]);
    assert_eq!((with(&[*b"cyrl"], &[]), with(&[*b"dev2", *b"latn"], &[])), (vec![11, 2, 3], vec![11, 2, 13]));
    assert!(Tables::default().plan(&[*b"latn"], &[], &[features()], &[], &[]).is_empty());
}

#[test]
fn damaged_tables_match_nothing_and_large_runs_end() {
    let gdef = definitions();
    let sub = table(b"latn", &[(TEST, &[0, 1, 2, 3])], vec![lookup(4, 8, vec![ligatures(&[(1, &[(&[2], 20)])])]), lookup(6, 8, vec![chained(&[&[20]], &[&[3]], &[&[4]], &[[0, 4]])]), lookup(2, 0, vec![multiple(&[(5, &[5, 6])])]), lookup(8, 0, vec![join([vec![N(1), Part(cover(&[6]))], covers(&[]), covers(&[&[7]]), list(&[9])])]), lookup(1, 0, vec![single(&[(3, 13)])])]);
    let pos = table(b"latn", &[(TEST, &[0, 1])], vec![lookup(4, 0, vec![marks_on(&[(30, [1, 2])], &[(20, [3, 4])])]), lookup(2, 0, vec![join([vec![N(2), Part(cover(&[1, 2])), N(0x45), N(1), Part(classes(2, &[1])), Part(classes(3, &[1])), N(2), N(2)], [0u16; 16].map(N).into()])])]);
    let input = [1, 30, 2, 3, 4, 5, 7, 1, 2, 30, 6, 7];
    let shape = |gdef: &[u8], sub: &[u8], pos: &[u8]| {
        let tables = Tables { definitions: Some(gdef), substitution: Some(sub), positioning: Some(pos), ..Tables::default() };
        let plan = tables.plan(&[*b"latn"], &[], &[features()], &features(), &[]);
        let mut run = run(&input);
        tables.substitute(&plan, &mut run, false, |_, _| {});
        tables.position(&plan, &mut run, false);
        assert!(run.len() < 64);
        glyphs(&run)
    };
    assert_eq!(shape(&gdef, &sub, &pos), [20, 30, 13, 4, 5, 9, 7, 20, 30, 9, 7]);
    for end in 0..gdef.len() { shape(&gdef[..end], &sub, &pos); }
    for end in 0..pos.len() { shape(&gdef, &sub, &pos[..end]); }
    for end in 0..sub.len() { shape(&gdef, &sub[..end], &pos); }
    for value in [0, 1, 0x7f, 0xff] {
        for at in 0..sub.len() { let mut sub = sub.clone(); sub[at] = value; shape(&gdef, &sub, &pos); }
        for at in 0..pos.len() { let mut pos = pos.clone(); pos[at] = value; shape(&gdef, &sub, &pos); }
    }
    // A glyph that becomes many of itself, and a rule for each place.
    let grow = |count: usize| vec![lookup(2, 0, vec![multiple(&[(1, &vec![1; count])])])];
    let long = substituted(&[0], grow(4000), &[1; 50]);
    assert_eq!(long.len(), 50);
    let nested = after(&[1], vec![lookup(2, 0, vec![multiple(&[(1, &[1, 1])])]), lookup(6, 0, vec![chained(&[], &[&[1]], &[], &[[0, 0]; 200])])], &[1; 100]);
    assert!(nested.len() <= 100 * 8 + 1024 && nested.len() > 100, "{}", nested.len());
}
