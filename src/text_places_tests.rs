use super::*;

/// A line of glyphs with these inks, one after the other.
fn line(start: f32, glyphs: &[(f32, [f32; 2], [f32; 2])]) -> Vec<Ink> {
    let mut pen = start;
    glyphs.iter().map(|&(advance, ideal, drawn)| {
        let ink = Ink { pen, ideal: Some(ideal), drawn, column: false };
        pen += advance;
        ink
    }).collect()
}

/// The sum that the places try to keep small.
fn cost(all: &[Ink], places: &[i32]) -> f32 {
    let errors: Vec<[f32; 2]> = all.iter().zip(places).map(|(ink, &place)| ink.errors(place as f32)).collect();
    let own: f32 = all.iter().zip(places).enumerate().map(|(at, (ink, &place))| ink.own(place as f32, [at == 0, at + 1 == all.len()])).sum();
    own + errors.windows(2).map(|pair| (pair[1][0] - pair[0][1]).powi(2)).sum::<f32>()
}

/// Letters whose programs change their width in different ways.
const LETTERS: [(f32, [f32; 2], [f32; 2]); 4] = [
    (6.4, [0.5, 5.9], [0.0, 7.0]),
    (3.2, [0.9, 2.3], [1.0, 2.0]),
    (7.7, [0.3, 7.4], [1.0, 7.0]),
    (9.1, [0.8, 8.2], [1.0, 9.0]),
];

#[test]
fn places_have_the_smallest_error_of_all_that_are_tried() {
    let mut seed = 7usize;
    for round in 0..60 {
        let glyphs: Vec<_> = (0..7).map(|_| { seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345) % (1 << 31); LETTERS[seed >> 16 & 3] }).collect();
        let all = line(round as f32 * 0.17, &glyphs);
        let found = cost(&all, &places(&all));
        let least = (0..3usize.pow(7)).map(|code| {
            let tried: Vec<i32> = all.iter().enumerate().map(|(at, ink)| (ink.nearest() + TRIES[code / 3usize.pow(at as u32) % 3]) as i32).collect();
            cost(&all, &tried)
        }).fold(f32::INFINITY, f32::min);
        assert!((found - least).abs() < 1e-3, "{round} {found} {least}");
    }
}

#[test]
fn letters_that_become_wider_do_not_touch() {
    // A letter of 5.4 pixels becomes one of 7 in a place of 6.4.
    let all = line(0.0, &[LETTERS[0]; 24]);
    let alone: Vec<i32> = all.iter().map(|ink| ink.pen.round() as i32).collect();
    let gaps = |places: &[i32]| places.windows(2).map(|pair| pair[1] - pair[0] - 7).collect::<Vec<_>>();
    assert_eq!(gaps(&alone).iter().filter(|gap| **gap < 0).count(), 14);
    let together = places(&all);
    // There is no room for all of them. No letter leaves its place for good.
    assert!(cost(&all, &together) < cost(&all, &alone));
    assert!(all.iter().zip(&together).all(|(ink, &place)| (place as f32 - ink.pen).abs() < 2.0));
}

#[test]
fn words_keep_the_spaces_beside_them() {
    // Each letter becomes wider by 1.8 pixels, most of it at its right side. The
    // last one moves into the word, where its place alone would be the next pixel.
    let all = line(10.0, &[(6.0, [0.5, 5.5], [0.0, 6.8]); 3]);
    assert_eq!(all[2].nearest(), 22.0);
    assert_eq!(places(&all), [10, 16, 21]);
    // Between other letters it stays.
    let all = line(10.0, &[(6.0, [0.5, 5.5], [0.0, 6.8]); 12]);
    assert_eq!(places(&all)[2..5], [22, 28, 34]);
}

#[test]
fn glyphs_without_changes_keep_their_gaps_within_a_pixel() {
    let all: Vec<Ink> = line(0.3, &[(6.4, [0.5, 5.9], [0.5, 5.9]); 40]);
    let found = places(&all);
    assert!(found.windows(2).all(|pair| (6..=7).contains(&(pair[1] - pair[0]))));
    assert!(all.iter().zip(&found).all(|(ink, &place)| (place as f32 - ink.pen).abs() <= 1.0));
    // On whole pixels they stay where they are.
    let all = line(5.0, &[(6.0, [0.5, 5.5], [0.5, 5.5]); 9]);
    assert_eq!(places(&all), (0..9).map(|at| 5 + 6 * at).collect::<Vec<_>>());
}

#[test]
fn columns_have_the_same_places_in_every_line() {
    let column = |letters: &[usize]| {
        let mut all = line(0.0, &letters.iter().map(|&letter| (6.6, LETTERS[letter].1, LETTERS[letter].2)).collect::<Vec<_>>());
        all.iter_mut().for_each(|ink| ink.column = true);
        places(&all)
    };
    let (first, second) = (column(&[0, 1, 0, 3, 1, 2, 0]), column(&[2, 3, 0, 0, 1, 1, 0]));
    assert_eq!([2, 4, 6].map(|at| first[at]), [2, 4, 6].map(|at| second[at]));
}

#[test]
fn accents_and_empty_glyphs_do_not_disturb_the_gaps() {
    let letters = line(0.0, &[LETTERS[0], LETTERS[3], LETTERS[0], LETTERS[2]]);
    let alone = places(&letters);
    // An accent over the second letter, and a space after it.
    let mut all = letters.clone();
    all.insert(2, Ink { pen: letters[1].pen + 3.2, ideal: Some([0.2, 2.6]), drawn: [0.2, 2.6], column: false });
    all.insert(3, Ink { pen: letters[2].pen, ideal: None, drawn: [0.0; 2], column: false });
    let found = places(&all);
    assert_eq!([found[0], found[1], found[4], found[5]], alone[..]);
    // The accent has moved as its letter has.
    let [left, right] = letters[1].errors(alone[1] as f32);
    assert!((found[2] as f32 - all[2].pen - (left + right) / 2.0).abs() <= 0.5);
    assert_eq!(found[3], letters[2].pen.round() as i32);
    assert!(places(&[]).is_empty());
}

#[test]
fn long_lines_keep_their_fractions() {
    let all = line(0.0, &LETTERS.repeat(8_000));
    let found = places(&all);
    let short = places(&all[..400]);
    assert_eq!(found[..390], short[..390]);
    assert!(all.iter().zip(&found).all(|(ink, &place)| (place as f32 - ink.pen).abs() < 2.0));
}
