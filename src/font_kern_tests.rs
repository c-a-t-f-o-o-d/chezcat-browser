use super::*;

fn words(values: &[i32]) -> Vec<u8> {
    values.iter().flat_map(|value| (*value as u16).to_be_bytes()).collect()
}

fn pairs(coverage: i32, pairs: &[(i32, i32, i32)]) -> Vec<u8> {
    let mut out = words(&[0, 14 + 6 * pairs.len() as i32, coverage, pairs.len() as i32, 0, 0, 0]);
    pairs.iter().for_each(|pair| out.extend(words(&[pair.0, pair.1, pair.2])));
    out
}

/// Glyphs 2 and 3 on the left are classes 1 and 2, and 5 on the right is class 1.
fn classes(coverage: i32) -> Vec<u8> {
    words(&[0, 40, 0x200 | coverage, 4, 14, 22, 28, 2, 2, 32, 36, 5, 1, 2, 0, 0, 7, -20, 9, -30])
}

fn table(subtables: &[Vec<u8>]) -> Vec<u8> {
    let mut out = words(&[0, subtables.len() as i32]);
    subtables.iter().for_each(|subtable| out.extend(subtable));
    out
}

#[test]
fn kerning_classes_give_the_value_of_two_glyphs() {
    let kern = read(&table(&[classes(1)])).unwrap();
    for (left, right, expected) in [(2, 5, -20), (3, 5, -30), (2, 6, 7), (3, 4, 9), (4, 5, 0), (1, 5, 0), (0xffff, 0xffff, 0)] {
        assert_eq!(kern.value(left, right), expected, "{left} {right}");
    }
}

#[test]
fn kerning_subtables_apply_in_their_order() {
    let all = |subtables: &[Vec<u8>], left, right| read(&table(subtables)).unwrap().value(left, right);
    let first = pairs(1, &[(2, 5, -50), (3, 5, 10)]);
    // They add up, across both formats and in both orders.
    assert_eq!(all(&[first.clone(), classes(1)], 2, 5), -70);
    assert_eq!(all(&[classes(1), first.clone()], 2, 5), -70);
    // Bit 1 gives a minimum, and bit 3 replaces what came before.
    for (coverage, near, far) in [(3, -20, 10), (9, -20, -30)] {
        assert_eq!(all(&[first.clone(), classes(coverage)], 2, 5), near);
        assert_eq!(all(&[first.clone(), classes(coverage)], 3, 5), far);
        let same = pairs(coverage, &[(2, 5, -20), (3, 5, -30)]);
        assert_eq!(all(&[first.clone(), same.clone()], 2, 5), near);
        assert_eq!(all(&[first.clone(), same], 3, 5), far);
    }
    // The minimum moves with what is added after it.
    let steps = [first.clone(), pairs(3, &[(2, 5, -20)]), pairs(1, &[(2, 5, -5)])];
    assert_eq!(all(&steps, 2, 5), -25);
    assert_eq!(all(&[classes(1), steps[1].clone(), steps[2].clone()], 2, 5), -25);
    // Vertical text and movement across the line are for other consumers.
    for coverage in [0, 2, 4, 5, 13] {
        assert_eq!(all(&[first.clone(), pairs(coverage, &[(2, 5, 99)]), classes(coverage)], 2, 5), -50, "{coverage}");
    }
}

#[test]
fn damaged_kerning_classes_are_refused() {
    let good = classes(1);
    for (at, value) in [(1, 39), (4, 60), (5, 60), (6, 60), (8, 99), (12, 99)] {
        let mut wrong = good.clone();
        wrong[2 * at..2 * at + 2].copy_from_slice(&words(&[value]));
        // A shorter subtable cuts its last value, which is read as nothing.
        let read = read(&table(&[wrong]));
        assert!(read.is_err() || at == 1 && read.unwrap().value(3, 5) == 0, "{at}");
    }
    // Classes that lead out of the subtable or before its values give nothing.
    for (at, value) in [(9, 0), (9, 0xffff), (13, 0xffff), (9, 39)] {
        let mut wrong = good.clone();
        wrong[2 * at..2 * at + 2].copy_from_slice(&words(&[value]));
        let kern = read(&table(&[wrong])).unwrap();
        assert!([(2, 5), (3, 5), (2, 6)].iter().all(|pair| kern.value(pair.0, pair.1).abs() <= 30));
        assert_eq!(kern.value(2, 5), 0, "{at}");
    }
    assert!(read(&table(&vec![good.clone(); MAX_CLASSES])).is_ok());
    assert!(read(&table(&vec![good; MAX_CLASSES + 1])).unwrap_err().contains("classes exceed"));
}
