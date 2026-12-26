use super::*;

fn device(bytes: &[u8]) -> Device<'_> {
    // A font with 64 units for a pixel, at 12 pixels.
    Device { bytes, scale: 1.0, ppem: 12, gray: true, variable: false, place: &[] }
}

fn zone(points: &[[f64; 2]]) -> Zone {
    let mut zone = Zone::default();
    points.iter().for_each(|&point| zone.add(point, true));
    zone.ends = vec![points.len() - 1];
    // The four points for metrics.
    for _ in 0..4 { zone.add([0.0; 2], true); }
    zone
}

/// A square with its corners off the grid, from the lower left one upward.
const SQUARE: [[f64; 2]; 4] = [[20.0, 10.0], [20.0, 210.0], [150.0, 210.0], [150.0, 10.0]];

fn ran<'a>(code: &'a [u8], points: &[[f64; 2]]) -> (Run<()>, Machine<'a>) {
    let mut machine = Machine::new(device(code), Phase::Glyph, Definitions::default());
    machine.zones = [Zone::free(4), zone(points)];
    (machine.values, machine.storage) = (vec![100, -100, 64, 300], vec![0; 4]);
    (machine.run(0..code.len()), machine)
}

/// The stack after a program.
fn stack(code: &[u8]) -> Vec<i32> {
    let (end, machine) = ran(code, &SQUARE);
    assert_eq!(end, Ok(()), "{code:02x?}");
    machine.stack
}

/// The points after a program.
fn moved(code: &[u8]) -> Vec<Pair> {
    let (end, machine) = ran(code, &SQUARE);
    assert_eq!(end, Ok(()), "{code:02x?}");
    machine.zones[1].now[..4].to_vec()
}

#[test]
fn programs_calculate_and_compare() {
    // PUSHB[1] 10 3, then an instruction with two operands.
    for (code, expected) in [(0x50, 0), (0x51, 0), (0x52, 1), (0x53, 1), (0x54, 0), (0x55, 1), (0x5a, 1), (0x5b, 1), (0x60, 13), (0x61, 7), (0x8b, 10), (0x8c, 3)] {
        assert_eq!(stack(&[0xb1, 10, 3, code]), [expected], "{code:02x}");
    }
    // A quotient of -1.5 by 0.625 loses its rest, and a product is rounded.
    assert_eq!(stack(&[0xb9, 0xff, 0xa0, 0, 40, 0x62]), [-153]);
    assert_eq!(stack(&[0xb1, 100, 33, 0x63]), [52]);
    for (code, expected) in [(0x64, 100), (0x65, 100), (0x66, -128), (0x67, -64), (0x5c, 0), (0x68, -128), (0x6c, -100), (0x56, 0), (0x57, 1)] {
        assert_eq!(stack(&[0xb8, 0xff, 0x9c, code]), [expected], "{code:02x}");
    }
    // One pixel is odd, and so is one and a quarter after rounding.
    assert_eq!(stack(&[0xb0, 80, 0x56]), [1]);
    assert_eq!(stack(&[0xb0, 80, 0x57]), [0]);
}

#[test]
fn programs_arrange_their_stack_and_memory() {
    let all = |rest: &[u8]| stack(&[&[0x40, 4, 1, 2, 3, 4][..], rest].concat());
    assert_eq!(all(&[0x20]), [1, 2, 3, 4, 4]);
    assert_eq!(all(&[0x21]), [1, 2, 3]);
    assert_eq!(all(&[0x22]), []);
    assert_eq!(all(&[0x23]), [1, 2, 4, 3]);
    assert_eq!(all(&[0x24]), [1, 2, 3, 4, 4]);
    // The operand counts from the top: the third one from there.
    assert_eq!(all(&[0xb0, 3, 0x25]), [1, 2, 3, 4, 2]);
    assert_eq!(all(&[0xb0, 3, 0x26]), [1, 3, 4, 2]);
    assert_eq!(all(&[0x8a]), [1, 3, 4, 2]);
    assert_eq!(stack(&[0x41, 2, 0xff, 0xfe, 1, 0]), [-2, 256]);
    // Storage, control values in pixels and in units of the font.
    assert_eq!(stack(&[0xb1, 2, 77, 0x42, 0xb0, 2, 0x43]), [77]);
    assert_eq!(stack(&[0xb1, 1, 77, 0x44, 0xb0, 1, 0x45]), [77]);
    let code = [0xb1, 1, 77, 0x70, 0xb0, 1, 0x45];
    let mut machine = Machine::new(Device { scale: 0.5, ..device(&code) }, Phase::Control, Definitions::default());
    machine.values = vec![0; 2];
    machine.run(0..code.len()).unwrap();
    assert_eq!(machine.stack, [39]);
}

#[test]
fn programs_branch_repeat_and_call() {
    // The data of a push looks like EIF here.
    let choice = |value| stack(&[0xb0, value, 0x58, 0xb1, 0x59, 1, 0x58, 0xb0, 7, 0x59, 0x1b, 0xb1, 0x1b, 0x59, 0x59, 0xb0, 9]);
    assert_eq!(choice(1), [0x59, 7, 9]);
    assert_eq!(choice(0), [0x1b, 0x59, 9]);
    // Jumps count from their own place.
    assert_eq!(stack(&[0xb0, 3, 0x1c, 0xb0, 5, 0xb0, 6]), [6]);
    assert_eq!(stack(&[0xb1, 3, 1, 0x78, 0xb0, 5, 0xb0, 6]), [6]);
    assert_eq!(stack(&[0xb1, 3, 1, 0x79, 0xb0, 5, 0xb0, 6]), [5, 6]);
    // Function 5 adds one. It runs three times, and once more.
    let code = [0xb0, 5, 0x2c, 0xb0, 1, 0x60, 0x2d, 0xb2, 10, 3, 5, 0x2a, 0xb0, 5, 0x2b];
    let mut machine = Machine::new(device(&code), Phase::Font, Definitions::default());
    machine.run(0..code.len()).unwrap();
    assert_eq!(machine.stack, [14]);
    // The font defines an instruction. One that exists keeps its meaning.
    let code = [0xb0, 0xa0, 0x89, 0xb0, 42, 0x2d, 0xb0, 0x20, 0x89, 0x2d, 0xa0, 0x20];
    let mut machine = Machine::new(device(&code), Phase::Control, Definitions::default());
    machine.run(0..code.len()).unwrap();
    assert_eq!(machine.stack, [42, 42]);
}

#[test]
fn distances_are_rounded_as_the_state_says() {
    let round = |state: &[u8], value: i32| stack(&[state, &[0xb8, (value >> 8) as u8, value as u8, 0x68]].concat())[0];
    for (state, values) in [
        (&[0x18][..], [(31, 0), (32, 64), (100, 128), (-32, -64), (-31, 0)]),
        (&[0x19], [(0, 32), (63, 32), (64, 96), (-1, -32), (-70, -96)]),
        (&[0x3d], [(15, 0), (16, 32), (47, 32), (48, 64), (-16, -32)]),
        (&[0x7d], [(63, 0), (64, 64), (127, 64), (-63, 0), (-64, -64)]),
        (&[0x7c], [(1, 64), (64, 64), (65, 128), (0, 0), (-1, -64)]),
        (&[0x7a], [(1, 1), (77, 77), (-5, -5), (0, 0), (64, 64)]),
        // The example of the standard: 0.25, 1.25, 2.25. A positive distance
        // stays positive.
        (&[0xb0, 0b0101_1000, 0x76], [(0, 16), (47, 16), (48, 80), (111, 80), (112, 144)]),
        // Two pixels with the largest threshold below the period.
        (&[0xb0, 0b1000_0000, 0x76], [(0, 0), (1, 128), (128, 128), (129, 256), (-1, -128)]),
        // The diagonal grid has 45.25 of 64 parts of a pixel.
        (&[0xb0, 0b0100_1000, 0x77], [(22, 0), (23, 45), (67, 45), (68, 91), (-23, -45)]),
    ] {
        for (value, expected) in values { assert_eq!(round(state, value), expected, "{state:02x?} {value}"); }
    }
}

#[test]
fn points_move_to_absolute_places() {
    // Upward, point 1 goes to the grid: 3.28 pixels become 3.
    assert_eq!(moved(&[0x00, 0xb0, 1, 0x2f])[1], [20, 192]);
    assert_eq!(moved(&[0x00, 0xb0, 1, 0x2e])[1], [20, 210]);
    // The control value of 300 is 90 away, which is more than 17/16 of a pixel.
    assert_eq!(moved(&[0x00, 0xb1, 1, 3, 0x3f])[1], [20, 192]);
    assert_eq!(moved(&[0x00, 0xb1, 1, 3, 0x3e])[1], [20, 300]);
    assert_eq!(moved(&[0x00, 0xb0, 100, 0x1d, 0xb1, 1, 3, 0x3f])[1], [20, 320]);
    // SCFS and SHPIX.
    assert_eq!(moved(&[0xb1, 2, 99, 0x48])[2], [99, 210]);
    assert_eq!(moved(&[0xb0, 2, 0x17, 0xb2, 1, 2, 80, 0x38])[1..3], [[100, 210], [230, 210]]);
}

#[test]
fn points_keep_their_distance_from_a_reference() {
    // SVTCA[x], point 0 on the grid as reference, then point 3 relative to it.
    let after = |code: &[u8]| moved(&[&[0x01, 0xb0, 0, 0x2f][..], code].concat())[3][0];
    // The outline has 130, that is two pixels when rounded.
    assert_eq!(after(&[0xb0, 3, 0xc0]), 130);
    assert_eq!(after(&[0xb0, 3, 0xc4]), 128);
    // At least three pixels, by the state.
    assert_eq!(after(&[0xb0, 192, 0x1a, 0xb0, 3, 0xcc]), 192);
    // The single width of 120 is near enough within 20 parts.
    assert_eq!(after(&[0xb0, 120, 0x1f, 0xb0, 20, 0x1e, 0xb0, 3, 0xc0]), 120);
    assert_eq!(after(&[0xb0, 120, 0x1f, 0xb0, 10, 0x1e, 0xb0, 3, 0xc0]), 130);
    // MIRP with values: 100 is near, 300 is not.
    assert_eq!(after(&[0xb1, 3, 0, 0xe0]), 100);
    assert_eq!(after(&[0xb1, 3, 0, 0xe4]), 128);
    assert_eq!(after(&[0xb1, 3, 3, 0xe4]), 128);
    assert_eq!(after(&[0xb1, 3, 3, 0xe0]), 300);
    // The sign comes from the outline, unless FLIPOFF says otherwise.
    assert_eq!(after(&[0xb1, 3, 1, 0xe0]), 100);
    assert_eq!(after(&[0x4e, 0xb1, 3, 1, 0xe0]), -100);
    // MSIRP and ALIGNRP.
    assert_eq!(after(&[0xb1, 3, 70, 0x3a]), 70);
    assert_eq!(after(&[0xb0, 3, 0x3c]), 0);
    // The operand says whether the point is the next reference.
    assert_eq!(after(&[0xb1, 2, 50, 0x3b, 0xb1, 3, 10, 0x3a]), 60);
    assert_eq!(after(&[0xb1, 2, 50, 0x3a, 0xb1, 3, 10, 0x3a]), 10);
}

#[test]
fn points_follow_others() {
    // Points 0 and 2 move, and 1 keeps its relation to them. Upward, its
    // height is that of point 2.
    let shifted = [0xb1, 0, 64, 0x38, 0xb2, 2, 64, 64, 0x60, 0x38];
    let all = moved(&[&[0x01][..], &shifted, &[0xb1, 0, 2, 0x12, 0x11, 0xb0, 3, 0x39]].concat());
    assert_eq!((all[0], all[2], all[3]), ([84, 10], [278, 210], [278, 10]));
    // IUP does the same for all points between those that have moved.
    let points = [[0.0, 0.0], [50.0, 0.0], [100.0, 0.0], [120.0, 0.0], [-10.0, 0.0]];
    let (end, machine) = ran(&[0x01, 0xb1, 0, 10, 0x38, 0xb1, 2, 110, 0x38, 0x31], &points);
    assert_eq!(end, Ok(()));
    assert_eq!(machine.zones[1].now[..5].iter().map(|place| place[0]).collect::<Vec<_>>(), [10, 110, 210, 230, 0]);
    // Without a touched point nothing moves, and UTP takes the mark away.
    let (_, machine) = ran(&[0x01, 0xb1, 0, 10, 0x38, 0xb0, 0, 0x29, 0x31], &points);
    assert_eq!(machine.zones[1].now[1][0], 50);
    // SHP, SHC and SHZ take over the step of the reference point.
    let start = [0x01, 0xb1, 0, 64, 0x38, 0xb0, 0, 0x12];
    assert_eq!(moved(&[&start[..], &[0xb0, 3, 0x32]].concat())[3], [214, 10]);
    for code in [&[0xb0, 0, 0x34][..], &[0xb0, 1, 0x36]] { assert_eq!(moved(&[&start[..], code].concat()), [[84, 10], [84, 210], [214, 210], [214, 10]]); }
    // Two points meet in the middle.
    assert_eq!(moved(&[0x01, 0xb1, 0, 3, 0x27]), [[85, 10], [20, 210], [150, 210], [85, 10]]);
    // The diagonals cross in the middle, and parallel sides do not cross.
    assert_eq!(moved(&[0xb4, 1, 0, 2, 1, 3, 0x0f])[1], [85, 110]);
    assert_eq!(moved(&[0xb4, 1, 0, 1, 3, 2, 0x0f])[1], [85, 110]);
}

#[test]
fn directions_come_from_axes_lines_and_the_stack() {
    let vector = |code: &[u8]| stack(&[code, &[0x0c, 0x0d]].concat());
    assert_eq!(vector(&[0x00]), [0, 0x4000, 0, 0x4000]);
    assert_eq!(vector(&[0x02]), [0, 0x4000, 0x4000, 0]);
    assert_eq!(vector(&[0x04]), [0x4000, 0, 0, 0x4000]);
    // From point 0, on top of the stack, toward point 1, and square to that.
    assert_eq!(vector(&[0xb1, 1, 0, 0x06]), [0, 0x4000, 0x4000, 0]);
    assert_eq!(vector(&[0xb1, 1, 0, 0x07]), [-0x4000, 0, 0x4000, 0]);
    assert_eq!(vector(&[0xb1, 1, 0, 0x08, 0x0e]), [0x4000, 0, 0x4000, 0]);
    assert_eq!(vector(&[0xb9, 0x30, 0, 0x40, 0, 0x0a]), [9830, 13107, 0x4000, 0]);
    // Two points in one place have no direction.
    assert_eq!(vector(&[0xb1, 1, 1, 0x07]), [0x4000, 0, 0x4000, 0]);
    // Point 2 goes up. The line from 0 to it was 130 wide and 200 high. GC
    // with the outline measures along that one, and else along the new line.
    let code = [0x00, 0xb1, 2, 100, 0x38, 0xb1, 2, 0, 0x86, 0xb0, 2, 0x47, 0xb0, 2, 0x46];
    let along = |x: f64, y: f64, line: [f64; 2]| ((x * line[0] + y * line[1]) / line[0].hypot(line[1])).round() as i32;
    assert_eq!(stack(&code), [along(150.0, 210.0, [130.0, 200.0]), along(150.0, 310.0, [130.0, 300.0])]);
    // MD: now and in the outline, from the point on top to the other one.
    let start = [0x01, 0xb1, 3, 30, 0x38];
    assert_eq!(stack(&[&start[..], &[0xb1, 3, 0, 0x49]].concat()), [160]);
    assert_eq!(stack(&[&start[..], &[0xb1, 3, 0, 0x4a]].concat()), [130]);
    // A point moves along the freedom until its projection is right.
    assert_eq!(moved(&[0x01, 0xb9, 0x2d, 0x41, 0x2d, 0x41, 0x0b, 0xb1, 0, 40, 0x48])[0], [40, 30]);
    // Nearly square directions do not throw points away.
    assert_eq!(moved(&[0x03, 0x04, 0xb0, 0, 0x2f])[0], [20, -10]);
}

#[test]
fn single_sizes_have_exceptions() {
    // The example of the standard: point 1 up by an eighth at 12 pixels.
    assert_eq!(moved(&[0x00, 0xb2, 56, 1, 1, 0x5d])[1], [20, 218]);
    // Other sizes, other ranges and the largest steps.
    assert_eq!(moved(&[0x00, 0xb2, 0x48, 1, 1, 0x5d])[1], [20, 210]);
    assert_eq!(moved(&[0x00, 0xb2, 56, 1, 1, 0x71])[1], [20, 210]);
    for (code, base) in [(0x71, 0u8), (0x72, 0)] {
        let low = 12u8.wrapping_sub(if code == 0x71 { 16 } else { 32 });
        assert_eq!(moved(&[0x00, 0xb8, 0xff, low, 0x5e, 0xb0, 0, 0x5f, 0xb2, base, 1, 1, code])[1], [20, 210 - 512]);
    }
    assert_eq!(moved(&[0x00, 0xb0, 0, 0x5f, 0xb2, 63, 1, 1, 0x5d])[1], [20, 210 + 512]);
    // Two exceptions, and one for a control value.
    assert_eq!(moved(&[0x00, 0xb4, 56, 1, 55, 2, 2, 0x5d])[1..3], [[20, 218], [150, 202]]);
    assert_eq!(stack(&[0xb2, 56, 3, 1, 0x73, 0xb0, 3, 0x45]), [308]);
}

#[test]
fn programs_learn_what_is_true_of_this_browser() {
    let ask = |device: Device, code: &[u8]| {
        let mut machine = Machine::new(Device { bytes: code, ..device }, Phase::Control, Definitions::default());
        machine.run(0..code.len()).map(|()| machine.stack)
    };
    let own = device(&[]);
    // Everything at once. Nothing is turned, stretched or for ClearType, whose
    // answers are bits 13 to 19.
    let all = [0xb8, 0x7f, 0xff, 0x88];
    assert_eq!(ask(own, &all).unwrap(), [64 | 1 << 11 | 1 << 12]);
    assert_eq!(ask(Device { gray: false, variable: true, ..own }, &all).unwrap(), [64 | 1 << 10 | 1 << 11]);
    assert_eq!(ask(own, &[0xb0, 6, 0x88]).unwrap(), [0]);
    // Pixels of the em square, and points of a 72nd of an inch.
    assert_eq!(ask(own, &[0x4b, 0x4c]).unwrap(), [12, 9 * 64]);
    // The place on the axes, which other fonts can define for themselves.
    let place = [0x4000, -0x2000];
    assert_eq!(ask(Device { variable: true, place: &place, ..own }, &[0x91]).unwrap(), [0x4000, -0x2000]);
    assert_eq!(ask(own, &[0x91]), Err(Fault));
    assert_eq!(ask(own, &[0xb0, 0x91, 0x89, 0xb1, 0, 0, 0x2d, 0x91]).unwrap(), [0, 0]);
}

#[test]
fn only_the_control_program_turns_programs_off() {
    let control = |phase, code: &[u8]| {
        let mut machine = Machine::new(device(code), phase, Definitions::default());
        machine.run(0..code.len()).map(|()| machine.control)
    };
    for phase in [Phase::Control, Phase::Glyph] {
        let own = phase == Phase::Control;
        assert_eq!(control(phase, &[0xb1, 1, 1, 0x8e]), Ok([own, false]));
        assert_eq!(control(phase, &[0xb1, 2, 2, 0x8e]), Ok([false, own]));
        assert_eq!(control(phase, &[0xb1, 1, 1, 0x8e, 0xb1, 0, 1, 0x8e]), Ok([false, false]));
        // The way of ClearType is known, and has no effect.
        assert_eq!(control(phase, &[0xb1, 4, 3, 0x8e]), Ok([false, false]));
    }
    assert_eq!(control(Phase::Control, &[0xb1, 3, 1, 0x8e]), Err(Fault));
}

#[test]
fn points_of_the_twilight_zone_start_where_they_are_put() {
    // Point 1 of zone 0 at control value 3, rounded, and point 2 half a pixel on.
    let code = [0x00, 0xb0, 0, 0x16, 0xb1, 1, 3, 0x3f, 0xb1, 2, 32, 0x3a, 0xb0, 2, 0x47, 0xb0, 2, 0x46, 0xb0, 1, 0x47];
    let (end, machine) = ran(&code, &SQUARE);
    assert_eq!(end, Ok(()));
    assert_eq!(machine.stack, [332, 352, 300]);
    assert_eq!(machine.zones[1], zone(&SQUARE));
    // A distance between the zones has nothing to compare its value with.
    let code = [0x00, 0xb0, 0, 0x13, 0xb1, 0, 2, 0x3e, 0xb1, 1, 3, 0xe4];
    assert_eq!(moved(&code)[1], [20, 64 + 320]);
}

#[test]
fn a_control_program_can_name_points_without_a_glyph() {
    let code = [0x00, 0xb0, 5, 0x2f, 0xb1, 7, 3, 0x3f, 0x30, 0xb0, 9, 0x46];
    let mut machine = Machine::new(device(&code), Phase::Control, Definitions::default());
    machine.values = vec![0, 0, 0, 50];
    assert_eq!(machine.run(0..code.len()), Ok(()));
    assert_eq!(machine.stack, [0]);
}

#[test]
fn invalid_programs_end() {
    for code in [
        &[0x21][..], &[0xb1, 1], &[0x40], &[0x41, 2, 0, 0], &[0xb0, 0, 0x58], &[0xb0, 1, 0x58, 0x1b], &[0x28], &[0x2d],
        &[0xb0, 9, 0x2b], &[0xb0, 9, 0x2c, 0x2d], &[0xb0, 0xa0, 0x89, 0x2d], &[0xb0, 99, 0x2f], &[0xb8, 0xff, 0xff, 0x2f],
        &[0xb0, 4, 0x45], &[0xb0, 4, 0x43], &[0xb1, 4, 1, 0x42], &[0xb1, 5, 0, 0x62], &[0xb0, 2, 0x13], &[0xb0, 1, 0x25], &[0xb0, 0, 0x25],
        &[0xb8, 0xff, 0xff, 0x17], &[0xb0, 9, 0x17, 0x3c], &[0xb0, 0xc0, 0x76], &[0xb0, 1, 0x34], &[0xb0, 9, 0x1c], &[0xb8, 0xff, 0xf0, 0x1c],
        // Loops without an end: a jump to itself, and a push before it.
        &[0xb8, 0xff, 0xfd, 0x1c], &[0xb0, 1, 0x20, 0xb8, 0xff, 0xfc, 0x1c],
        // A point that leaves every bound.
        &[0x01, 0xb9, 0x7f, 0xff, 0x7f, 0xff, 0x63, 0x20, 0x60, 0xb0, 0, 0x23, 0x38],
    ] {
        assert_eq!(ran(code, &SQUARE).0, Err(Fault), "{code:02x?}");
    }
    // A function that calls itself, and an unfinished one.
    for code in [&[0xb0, 1, 0x2c, 0xb0, 1, 0x2b, 0x2d, 0xb0, 1, 0x2b][..], &[0xb0, 1, 0x2c, 0xb0], &[0xb0, 1, 0x2c, 0xb0, 1, 0x2c, 0x2d, 0x2d]] {
        assert_eq!(Machine::new(device(code), Phase::Font, Definitions::default()).run(0..code.len()), Err(Fault), "{code:02x?}");
    }
    assert_eq!(Machine::new(device(&[]), Phase::Font, Definitions::default()).run(0..1), Err(Fault));
}

#[test]
fn no_program_leaves_the_machine() {
    // Any bytes end with a result, within the work of one program.
    let mut seed = 0x2545_f491u32;
    let mut next = || { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; seed };
    let mut good = 0;
    for _ in 0..30_000 {
        // Some operands that fit, and then instructions.
        let mut code = vec![0x40, 12];
        code.extend((0..12).map(|_| (next() % 5) as u8));
        code.extend((0..1 + next() % 12).map(|_| (next() >> 11) as u8));
        let (end, machine) = ran(&code, &SQUARE);
        good += usize::from(end.is_ok());
        assert!(machine.zones[1].now.iter().flatten().all(|side| i64::from(*side).abs() <= MAX_PLACE));
        assert_eq!(machine.zones[1].now.len(), 8);
    }
    assert!(good > 1000, "{good}");
}
