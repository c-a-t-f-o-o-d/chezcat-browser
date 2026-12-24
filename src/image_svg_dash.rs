//! Dash outlines along flattened paths.
//! https://www.w3.org/TR/SVG2/painting.html#StrokeShape
use super::*;

/// Parse a dash list into user units. The outer result reports unsupported
/// units and the inner one an invalid list. An all-zero list is solid.
pub(super) fn parse(text: &str, measure: &dyn Fn(&str) -> ImageResult<Option<f64>>) -> ImageResult<Option<Option<Arc<[f64]>>>> {
    let text = text.trim();
    if text == "none" {
        return Ok(Some(None));
    }
    let mut out = Vec::new();
    for part in length::pieces(text, |c| c == ',') {
        let mut any = false;
        for word in length::pieces(part, |c| c.is_ascii_whitespace()).filter(|word| !word.is_empty()) {
            let Some(value) = measure(word)? else {
                return Ok(None);
            };
            if out.len() >= 1024 {
                return Err("SVG dash list limit reached (1024).".into());
            }
            out.push(value);
            any = true;
        }
        if !any {
            return Ok(None);
        }
    }
    if out.len() % 2 == 1 {
        out.extend_from_within(..);
    }
    let total: f64 = out.iter().sum();
    Ok(Some((total > 0.).then(|| out.into())))
}

pub(super) fn path_length(path: &Path, work: &mut Work<'_>) -> ImageResult<f64> {
    let mut total = 0.;
    for contour in path {
        work.tick(contour.points.len())?;
        total += contour.points.windows(2).map(|p| (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1)).sum::<f64>();
        if let (true, Some(a), Some(b)) = (contour.closed, contour.points.last(), contour.points.first()) {
            total += (b.0 - a.0).hypot(b.1 - a.1);
        }
    }
    Ok(total)
}

/// Split each subpath into its dashes. The pattern restarts at every subpath.
/// `dot` is the marker length that gives a zero-length dash its direction.
pub(super) fn split(path: &Path, pattern: &[f64], offset: f64, dot: Option<f64>, work: &mut Work<'_>) -> ImageResult<Path> {
    let total: f64 = pattern.iter().sum();
    let mut out = Vec::new();
    if !total.is_finite() || total <= 0. {
        return Err("SVG dash pattern exceeds its finite length.".into());
    }
    let mut phase = offset.rem_euclid(total);
    let mut first = 0;
    // An offset at the end of a dash still leaves its zero-length end.
    while phase > pattern[first] {
        phase -= pattern[first];
        first = (first + 1) % pattern.len();
        // Rounding can leave the phase at the full period.
        if first == 0 {
            phase = 0.;
            break;
        }
    }
    for contour in path {
        let mut points: Vec<Point> = Vec::new();
        for &point in contour.points.iter().chain(contour.points.first().filter(|_| contour.closed)) {
            work.tick(1)?;
            if points.last() != Some(&point) {
                points.push(point);
            }
        }
        if points.len() < 2 {
            // A zero-length subpath keeps its own cap rules.
            out.push(Contour { points: contour.points.clone(), closed: contour.closed });
            continue;
        }
        let mut index = first;
        let mut left = pattern[index] - phase;
        let mut dash = (index % 2 == 0).then(|| vec![points[0]]);
        // A closed subpath joins its last dash to a dash that began on.
        let mut opening: Option<Vec<Point>> = None;
        let mut interrupted = false;
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let size = (b.0 - a.0).hypot(b.1 - a.1);
            let direction = ((b.0 - a.0) / size, (b.1 - a.1) / size);
            let mut at = 0.;
            while size - at > left {
                work.tick(1)?;
                at += left;
                let point = (a.0 + direction.0 * at, a.1 + direction.1 * at);
                if let Some(mut done) = dash.take() {
                    if done.last() != Some(&point) {
                        work.segment()?;
                        done.push(point);
                    }
                    if done.len() == 1 {
                        if let Some(dot) = dot {
                            work.segment()?;
                            done = vec![
                                (point.0 - direction.0 * dot, point.1 - direction.1 * dot),
                                (point.0 + direction.0 * dot, point.1 + direction.1 * dot),
                            ];
                        }
                    }
                    if done.len() > 1 {
                        if contour.closed && !interrupted && first % 2 == 0 {
                            opening = Some(done);
                        } else {
                            out.push(Contour { points: done, closed: false });
                        }
                    }
                } else {
                    dash = Some(vec![point]);
                }
                interrupted = true;
                index = (index + 1) % pattern.len();
                left = pattern[index];
            }
            left -= size - at;
            if let Some(dash) = &mut dash {
                work.segment()?;
                dash.push(b);
            }
        }
        match (dash.filter(|dash| dash.len() > 1), opening) {
            (Some(_), None) if contour.closed && !interrupted => {
                out.push(Contour { points: contour.points.clone(), closed: true });
            }
            (Some(mut last), Some(opening)) => {
                last.extend_from_slice(&opening[1..]);
                out.push(Contour { points: last, closed: false });
            }
            (last, opening) => {
                out.extend(last.into_iter().chain(opening).map(|points| Contour { points, closed: false }));
            }
        }
    }
    Ok(out)
}
