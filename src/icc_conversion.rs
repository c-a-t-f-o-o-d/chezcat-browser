//! Color transforms through a D50 XYZ connection space.
#![allow(dead_code)]
use crate::icc::*;
pub type Xyz = [f64; 3];
type Matrix = [Xyz; 3];
const WHITE: Xyz = [0.9642, 1., 0.8249];
const BLACK: Xyz = [0.003357, 0.003479, 0.002869];
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Intent {
    Perceptual,
    Relative,
    Saturation,
    Absolute,
}
#[derive(Clone, Copy, Debug)]
pub enum Standard {
    Srgb,
    DisplayP3,
    Rec2020,
    Adobe1998,
}
#[derive(Clone, Copy)]
pub enum Space<'a> {
    Standard(Standard),
    Profile(&'a Profile<'a>),
}
fn finite(x: f64) -> Result<f64> {
    if x.is_finite() {
        Ok(x)
    } else {
        Err(Error::Range)
    }
}
fn triple(v: &[f64]) -> Result<Xyz> {
    v.try_into().map_err(|_| Error::Type)
}
fn mul(m: Matrix, x: Xyz) -> Xyz {
    m.map(|r| r[0] * x[0] + r[1] * x[1] + r[2] * x[2])
}
fn transpose(m: Matrix) -> Matrix {
    std::array::from_fn(|i| std::array::from_fn(|j| m[j][i]))
}
fn product(m: Matrix, n: Matrix) -> Matrix {
    transpose(transpose(n).map(|v| mul(m, v)))
}
fn inverse(m: Matrix) -> Result<Matrix> {
    let mut a = [[0.; 6]; 3];
    for i in 0..3 {
        a[i][..3].copy_from_slice(&m[i]);
        a[i][3 + i] = 1.
    }
    for i in 0..3 {
        let mut p = i;
        for k in i + 1..3 {
            if a[k][i].abs() > a[p][i].abs() {
                p = k
            }
        }
        a.swap(i, p);
        let d = finite(a[i][i])?;
        if d.abs() < 1e-14 {
            return Err(Error::Singular);
        }
        for x in &mut a[i] {
            *x /= d
        }
        let row = a[i];
        for (j, other) in a.iter_mut().enumerate() {
            if i == j {
                continue;
            }
            let f = other[i];
            for (v, k) in other.iter_mut().zip(row) {
                *v = finite(*v - f * k)?
            }
        }
    }
    Ok(a.map(|r| [r[3], r[4], r[5]]))
}
fn diag(v: Xyz) -> Matrix {
    [[v[0], 0., 0.], [0., v[1], 0.], [0., 0., v[2]]]
}
fn xy([x, y]: [f64; 2]) -> Xyz {
    [x / y, 1., (1. - x - y) / y]
}
fn standard(s: Standard) -> Result<(Matrix, Curve)> {
    let primaries = match s {
        Standard::Srgb => [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06]],
        Standard::Adobe1998 => [[0.64, 0.33], [0.21, 0.71], [0.15, 0.06]],
        Standard::DisplayP3 => [[0.68, 0.32], [0.265, 0.69], [0.15, 0.06]],
        Standard::Rec2020 => [[0.708, 0.292], [0.17, 0.797], [0.131, 0.046]],
    };
    let curve = match s {
        Standard::Srgb | Standard::DisplayP3 => Curve::Parametric(
            3,
            [2.4, 1. / 1.055, 0.055 / 1.055, 1. / 12.92, 0.04045, 0., 0.],
        ),
        Standard::Adobe1998 => Curve::Gamma(563. / 256.),
        Standard::Rec2020 => {
            let a = 1.09929682680944;
            Curve::Parametric(
                3,
                [
                    1. / 0.45,
                    1. / a,
                    (a - 1.) / a,
                    1. / 4.5,
                    4.5 * 0.018053968510807,
                    0.,
                    0.,
                ],
            )
        }
    };
    let m = transpose(primaries.map(xy));
    let d65 = xy([0.3127, 0.329]);
    let rgb = product(m, diag(mul(inverse(m)?, d65)));
    let cone = [
        [0.8951, 0.2664, -0.1614],
        [-0.7502, 1.7135, 0.0367],
        [0.0389, -0.0685, 1.0296],
    ];
    let from = mul(cone, d65);
    let to = mul(cone, WHITE);
    let adapt = product(
        inverse(cone)?,
        product(diag(std::array::from_fn(|i| to[i] / from[i])), cone),
    );
    Ok((product(adapt, rgb), curve))
}
pub fn evaluate(c: &Curve, value: f64) -> Result<f64> {
    let x = finite(value)?.clamp(0., 1.);
    let y = match c {
        Curve::Identity => x,
        Curve::Gamma(g) => x.powf(*g),
        Curve::Samples(v) => {
            if v.len() < 2 {
                return Err(Error::Curve);
            }
            let p = x * (v.len() - 1) as f64;
            let i = (p as usize).min(v.len() - 2);
            v[i] + (v[i + 1] - v[i]) * (p - i as f64)
        }
        Curve::Parametric(k, [g, a, b, c, d, e, f]) => match k {
            0 => x.powf(*g),
            1 | 2 if *a != 0. => {
                let base = if x >= -b / a {
                    (a * x + b).max(0.).powf(*g)
                } else {
                    0.
                };
                base + if *k == 2 { *c } else { 0. }
            }
            3 | 4 => {
                if x >= *d {
                    (a * x + b).max(0.).powf(*g) + if *k == 4 { *e } else { 0. }
                } else {
                    c * x + if *k == 4 { *f } else { 0. }
                }
            }
            _ => return Err(Error::Curve),
        },
    };
    Ok(finite(y)?.clamp(0., 1.))
}
fn invert(c: &Curve, y: f64) -> Result<f64> {
    let y = finite(y)?;
    let first = evaluate(c, 0.)?;
    let last = evaluate(c, 1.)?;
    if first >= last {
        return Err(Error::Curve);
    }
    if y <= first {
        return Ok(0.);
    }
    if y >= last {
        return Ok(1.);
    }
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..48 {
        let m = (lo + hi) * 0.5;
        if evaluate(c, m)? < y {
            lo = m
        } else {
            hi = m
        }
    }
    Ok((lo + hi) * 0.5)
}
/// A simplex has one vertex per dimension plus the lower corner.
/// In three dimensions its four vertices give tetrahedral interpolation.
pub fn interpolate(grid: &Grid, x: &[f64], b: &mut Budget<'_>) -> Result<Vec<f64>> {
    if x.len() != grid.axes.len()
        || !(1..=15).contains(&x.len())
        || !(1..=15).contains(&grid.outputs)
    {
        return Err(Error::Grid);
    }
    let mut index = 0usize;
    let mut stride = grid.outputs;
    let mut order = vec![];
    for (&v, &axis) in x.iter().zip(&grid.axes).rev() {
        b.step()?;
        if !(2..=255).contains(&axis) {
            return Err(Error::Grid);
        }
        let p = finite(v)?.clamp(0., 1.) * (axis - 1) as f64;
        let j = (p as usize).min(axis - 2);
        index = index
            .checked_add(j.checked_mul(stride).ok_or(Error::Grid)?)
            .ok_or(Error::Grid)?;
        order.push((p - j as f64, stride));
        stride = stride.checked_mul(axis).ok_or(Error::Grid)?
    }
    if stride != grid.data.len() {
        return Err(Error::Grid);
    }
    order.sort_by(|a, c| c.0.total_cmp(&a.0));
    b.charge(grid.outputs)?;
    let mut out = vec![0.; grid.outputs];
    let mut weight = 1.;
    for (f, next) in order.into_iter().chain([(0., 0)]) {
        b.step()?;
        for (j, dst) in out.iter_mut().enumerate() {
            *dst += finite(grid.data[index + j])? * (weight - f)
        }
        index += next;
        weight = f
    }
    Ok(out)
}
fn curves(v: &mut [f64], c: &[Curve], b: &mut Budget<'_>) -> Result<()> {
    if c.is_empty() {
        return Ok(());
    }
    if c.len() != v.len() {
        return Err(Error::Type);
    }
    for (x, f) in v.iter_mut().zip(c) {
        b.step()?;
        *x = evaluate(f, *x)?
    }
    Ok(())
}
fn matrix(v: &mut [f64], l: &Lut) -> Result<()> {
    if let Some(m) = l.matrix {
        let y = mul(m, triple(v)?);
        for (i, x) in v.iter_mut().enumerate() {
            *x = finite(y[i] + l.offset[i])?.clamp(0., 1.)
        }
    }
    Ok(())
}
pub fn apply_lut(l: &Lut, input: &[f64], xyz_input: bool, b: &mut Budget<'_>) -> Result<Vec<f64>> {
    if input.len() != l.inputs || l.inputs > 15 || l.outputs > 15 {
        return Err(Error::Type);
    }
    let mut v = input.to_vec();
    if l.kind == *b"mBA " {
        curves(&mut v, &l.b, b)?;
        matrix(&mut v, l)?;
        curves(&mut v, &l.middle, b)?;
        if let Some(g) = &l.grid {
            v = interpolate(g, &v, b)?
        }
        curves(&mut v, &l.a, b)?
    } else {
        if xyz_input && l.kind != *b"mAB " {
            matrix(&mut v, l)?
        }
        curves(&mut v, &l.a, b)?;
        if let Some(g) = &l.grid {
            v = interpolate(g, &v, b)?
        }
        if l.kind == *b"mAB " {
            curves(&mut v, &l.middle, b)?;
            matrix(&mut v, l)?
        }
        curves(&mut v, &l.b, b)?
    }
    if v.len() != l.outputs {
        return Err(Error::Type);
    }
    Ok(v)
}
fn xyz_to_lab(v: Xyz) -> Xyz {
    let f = |i: usize| {
        let t = v[i] / WHITE[i];
        if t > 216. / 24389. {
            t.cbrt()
        } else {
            (24389. / 27. * t + 16.) / 116.
        }
    };
    [
        116. * f(1) - 16.,
        500. * (f(0) - f(1)),
        200. * (f(1) - f(2)),
    ]
}
fn lab_to_xyz([l, a, b]: Xyz) -> Xyz {
    let y = (l + 16.) / 116.;
    let t = [y + a / 500., y, y - b / 200.];
    std::array::from_fn(|i| {
        WHITE[i]
            * if t[i] > 6. / 29. {
                t[i].powi(3)
            } else {
                (116. * t[i] - 16.) * 27. / 24389.
            }
    })
}
fn pcs(v: Xyz, space: Sig, kind: Sig, encode: bool) -> Result<Xyz> {
    if space == *b"XYZ " {
        let factor = if kind == *b"mft1" {
            255. / 128.
        } else {
            65535. / 32768.
        };
        return Ok(v.map(|x| if encode { x / factor } else { x * factor }));
    }
    if space != *b"Lab " {
        return Err(Error::Unsupported);
    }
    let factor = if kind == *b"mft2" {
        65280. / 65535.
    } else {
        1.
    };
    if encode {
        let [l, a, b] = xyz_to_lab(v);
        Ok([l / 100., (a + 128.) / 255., (b + 128.) / 255.].map(|x| x * factor))
    } else {
        let [l, a, b] = v.map(|x| x / factor);
        Ok(lab_to_xyz([l * 100., a * 255. - 128., b * 255. - 128.]))
    }
}
fn xyz(p: &Profile<'_>, tag: &Sig) -> Option<Xyz> {
    if let Some(Tag::Xyz(v)) = p.tag(tag) {
        v.first().copied()
    } else {
        None
    }
}
enum Path<'a> {
    Rgb(Matrix, [CurveRef<'a>; 3]),
    Gray(&'a Curve),
    Lut(&'a Lut, Sig),
}
enum CurveRef<'a> {
    Borrowed(&'a Curve),
    Built(Curve),
}
impl CurveRef<'_> {
    fn get(&self) -> &Curve {
        match self {
            Self::Borrowed(c) => c,
            Self::Built(c) => c,
        }
    }
}
struct Endpoint<'a> {
    path: Path<'a>,
    white: Xyz,
    black: Xyz,
    v4_perceptual: bool,
}
fn trc<'a>(p: &'a Profile<'a>, name: &Sig, b: &mut Budget<'_>) -> Result<&'a Curve> {
    let Some(Tag::Curve(c)) = p.tag(name) else {
        return Err(Error::Unsupported);
    };
    if let Curve::Samples(v) = c {
        for pair in v.windows(2) {
            b.step()?;
            if pair[0] > pair[1] {
                return Err(Error::Curve);
            }
        }
    }
    Ok(c)
}
fn endpoint<'a>(
    space: Space<'a>,
    intent: Intent,
    forward: bool,
    b: &mut Budget<'_>,
) -> Result<Endpoint<'a>> {
    let mut white = WHITE;
    let mut black = [0.; 3];
    let mut v4_perceptual = false;
    let path = match space {
        Space::Standard(s) => {
            let (m, c) = standard(s)?;
            Path::Rgb(
                if forward { m } else { inverse(m)? },
                std::array::from_fn(|_| CurveRef::Built(c.clone())),
            )
        }
        Space::Profile(p) => {
            white = xyz(p, b"wtpt").unwrap_or(WHITE);
            black = xyz(p, b"bkpt").unwrap_or(black);
            let n = match intent {
                Intent::Perceptual => b'0',
                Intent::Saturation => b'2',
                _ => b'1',
            };
            let mut tag = if forward { *b"A2B0" } else { *b"B2A0" };
            let fallback = tag;
            tag[3] = n;
            if let Some(Tag::Lut(l)) = p.tag(&tag).or_else(|| p.tag(&fallback)) {
                v4_perceptual = p.header.version >> 24 == 4 && intent == Intent::Perceptual;
                Path::Lut(l, p.header.pcs)
            } else if p.header.space == *b"GRAY" {
                Path::Gray(trc(p, b"kTRC", b)?)
            } else if p.header.space == *b"RGB " {
                let mut rows = [[0.; 3]; 3];
                for (i, k) in [b"rXYZ", b"gXYZ", b"bXYZ"].into_iter().enumerate() {
                    rows[i] = xyz(p, k).ok_or(Error::Unsupported)?
                }
                let m = transpose(rows);
                let curves = [
                    CurveRef::Borrowed(trc(p, b"rTRC", b)?),
                    CurveRef::Borrowed(trc(p, b"gTRC", b)?),
                    CurveRef::Borrowed(trc(p, b"bTRC", b)?),
                ];
                Path::Rgb(if forward { m } else { inverse(m)? }, curves)
            } else {
                return Err(Error::Unsupported);
            }
        }
    };
    Ok(Endpoint {
        path,
        white,
        black,
        v4_perceptual,
    })
}
fn scale(x: Xyz, from: Xyz, to: Xyz) -> Result<Xyz> {
    let mut y = [0.; 3];
    for i in 0..3 {
        if from[i] >= WHITE[i] || to[i] >= WHITE[i] {
            return Err(Error::Range);
        }
        y[i] = finite(to[i] + (x[i] - from[i]) * (WHITE[i] - to[i]) / (WHITE[i] - from[i]))?
    }
    Ok(y)
}
pub struct Transform<'a> {
    source: Endpoint<'a>,
    target: Endpoint<'a>,
    intent: Intent,
    compensate: bool,
}
impl<'a> Transform<'a> {
    pub fn new(
        from: Space<'a>,
        to: Space<'a>,
        intent: Intent,
        compensate: bool,
        b: &mut Budget<'_>,
    ) -> Result<Self> {
        b.step()?;
        Ok(Self {
            source: endpoint(from, intent, true, b)?,
            target: endpoint(to, intent, false, b)?,
            intent,
            compensate,
        })
    }
    pub fn to_pcs(&self, input: &[f64], b: &mut Budget<'_>) -> Result<Xyz> {
        b.step()?;
        match &self.source.path {
            Path::Rgb(m, c) => {
                let mut v = triple(input)?;
                for i in 0..3 {
                    v[i] = evaluate(c[i].get(), v[i])?
                }
                Ok(mul(*m, v))
            }
            Path::Gray(c) => {
                let [x] = input else { return Err(Error::Type) };
                let y = evaluate(c, *x)?;
                Ok(WHITE.map(|k| k * y))
            }
            Path::Lut(l, space) => pcs(
                triple(&apply_lut(l, input, false, b)?)?,
                *space,
                l.kind,
                false,
            ),
        }
    }
    pub fn from_pcs(&self, v: Xyz, b: &mut Budget<'_>) -> Result<Vec<f64>> {
        b.step()?;
        match &self.target.path {
            Path::Rgb(m, c) => {
                let mut x = mul(*m, v);
                for i in 0..3 {
                    x[i] = invert(c[i].get(), x[i])?
                }
                Ok(x.to_vec())
            }
            Path::Gray(c) => Ok(vec![invert(c, v[1])?]),
            Path::Lut(l, space) => {
                apply_lut(l, &pcs(v, *space, l.kind, true)?, *space == *b"XYZ ", b)
            }
        }
    }
    pub fn convert(&self, input: &[f64], b: &mut Budget<'_>) -> Result<Vec<f64>> {
        let mut xyz = self.to_pcs(input, b)?;
        if self.intent == Intent::Absolute {
            for (i, v) in xyz.iter_mut().enumerate() {
                *v = finite(*v * self.source.white[i] / self.target.white[i])?
            }
        } else if self.source.v4_perceptual != self.target.v4_perceptual {
            xyz = if self.source.v4_perceptual {
                scale(xyz, BLACK, [0.; 3])?
            } else {
                scale(xyz, [0.; 3], BLACK)?
            }
        } else if self.compensate {
            xyz = scale(xyz, self.source.black, self.target.black)?
        }
        self.from_pcs(xyz, b)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Budget<'static> {
        Budget {
            bytes: 10000,
            tags: 100,
            values: 10000,
            work: 5000,
            stop: &|| false,
        }
    }
    fn close(a: &[f64], b: &[f64]) {
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b) {
            assert!((x - y).abs() < 1e-6, "{x} {y}")
        }
    }
    #[test]
    fn rgb_round_trip_and_white() {
        for s in [
            Standard::Srgb,
            Standard::DisplayP3,
            Standard::Adobe1998,
            Standard::Rec2020,
        ] {
            for intent in [
                Intent::Perceptual,
                Intent::Relative,
                Intent::Absolute,
                Intent::Saturation,
            ] {
                let t = Transform::new(
                    Space::Standard(s),
                    Space::Standard(s),
                    intent,
                    true,
                    &mut b(),
                )
                .unwrap();
                let v = [0.22, 0.53, 0.89];
                close(&t.convert(&v, &mut b()).unwrap(), &v);
                close(&t.to_pcs(&[1.; 3], &mut b()).unwrap(), &WHITE)
            }
        }
        let t = Transform::new(
            Space::Standard(Standard::Srgb),
            Space::Standard(Standard::DisplayP3),
            Intent::Relative,
            false,
            &mut b(),
        )
        .unwrap();
        let x = t.convert(&[1., 0., 0.], &mut b()).unwrap();
        assert!((x[0] - 0.91749).abs() < 0.001 && (x[1] - 0.20029).abs() < 0.001)
    }
    #[test]
    fn tetrahedra_and_upper_boundary() {
        let g = Grid {
            axes: vec![2; 3],
            outputs: 1,
            data: vec![0., 0., 0., 0., 0., 0., 0., 1.],
        };
        for x in [
            [0.8, 0.6, 0.2],
            [0.2, 0.6, 0.8],
            [0.8, 0.2, 0.6],
            [0.6, 0.8, 0.2],
            [0.6, 0.2, 0.8],
            [0.2, 0.8, 0.6],
        ] {
            close(&interpolate(&g, &x, &mut b()).unwrap(), &[0.2])
        }
        assert_eq!(interpolate(&g, &[1.; 3], &mut b()).unwrap(), [1.]);
        assert_eq!(interpolate(&g, &[0.; 2], &mut b()), Err(Error::Grid))
    }
    #[test]
    fn curves_and_inverse() {
        for k in 0..=4 {
            let c = Curve::Parametric(k, [2., 1., 0., 0.02, 0.02, 0., 0.]);
            let y = evaluate(&c, 0.5).unwrap();
            close(
                &[y, invert(&c, y).unwrap()],
                &[if k == 2 { 0.27 } else { 0.25 }, 0.5],
            )
        }
        close(
            &[evaluate(&Curve::Samples(vec![0., 0.25, 1.]), 0.75).unwrap()],
            &[0.625],
        );
        assert_eq!(inverse([[0.; 3]; 3]), Err(Error::Singular));
        assert_eq!(evaluate(&Curve::Identity, f64::NAN), Err(Error::Range))
    }
    #[test]
    fn black_compensation_and_lab() {
        close(&scale([0.; 3], [0.; 3], BLACK).unwrap(), &BLACK);
        close(&scale(WHITE, BLACK, [0.; 3]).unwrap(), &WHITE);
        let x = scale([0.5; 3], [0.; 3], BLACK).unwrap();
        close(&scale(x, BLACK, [0.; 3]).unwrap(), &[0.5; 3]);
        for kind in [*b"mAB ", *b"mft2", *b"mft1"] {
            let xyz = [0.3, 0.4, 0.5];
            let v = pcs(xyz, *b"Lab ", kind, true).unwrap();
            close(&pcs(v, *b"Lab ", kind, false).unwrap(), &xyz)
        }
    }
    #[test]
    fn directional_lut_order() {
        let mut lut = Lut {
            kind: *b"mAB ",
            inputs: 3,
            outputs: 3,
            a: vec![],
            grid: None,
            middle: vec![Curve::Identity; 3],
            matrix: Some(diag([0.5; 3])),
            offset: [0.; 3],
            b: vec![Curve::Gamma(2.); 3],
        };
        close(
            &apply_lut(&lut, &[1.; 3], false, &mut b()).unwrap(),
            &[0.25; 3],
        );
        lut.kind = *b"mBA ";
        close(
            &apply_lut(&lut, &[1.; 3], false, &mut b()).unwrap(),
            &[0.5; 3],
        );
        assert_eq!(
            apply_lut(
                &lut,
                &[1.; 3],
                false,
                &mut Budget {
                    stop: &|| true,
                    ..b()
                }
            ),
            Err(Error::Cancelled)
        )
    }
}
