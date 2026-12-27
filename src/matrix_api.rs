//! DOMMatrix and DOMMatrixReadOnly, and what the engine keeps for matrices and
//! quadrilaterals.
//! https://www.w3.org/TR/geometry-1/#DOMMatrix
use super::binary_data::Kind;
use super::engine_interface_tables::{Objects, Run};
use super::function_reachability::Edge;
use super::{Declaration, Fault, Host, Ordinary, Runtime, Value};
use crate::interface_description::{Argument, DefaultValue, Dictionary, Exposure, Field, Interface, LiveProperties, Member, Parent, Place, Signature, Type};

#[path = "matrix_transform_list.rs"]
mod transform_list;

/// The native data of an object of the geometry interfaces, except for those
/// that consist of four numbers.
pub(super) enum Geometry {
    Matrix(Matrix),
    /// The points of a quadrilateral.
    Quad([usize; 4]),
    /// The number of rectangles in a list, which are its indexed properties.
    List(usize),
}

impl Geometry {
    pub(super) const BYTES: usize = size_of::<Self>();

    pub(super) fn reachability_edges(&self, add: &mut impl FnMut(Edge)) {
        if let Self::Quad(points) = self { for &id in points { add(Edge::Object(id)); } }
    }
}

/// Sixteen elements, column after column: m11, m12, m13, m14, m21 and so on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Matrix {
    elements: [f64; 16],
    /// The matrix is 2D: elements that need depth have their initial values.
    flat: bool,
    mutable: bool,
}

#[cfg(test)]
crate::wire::wire!(struct Matrix { elements, flat, mutable });

const IDENTITY: [f64; 16] = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];
/// The places of a, b, c, d, e and f.
const FLAT: [usize; 6] = [0, 1, 4, 5, 12, 13];

/// Sine and cosine of degrees. Quarter turns are exact.
fn turn(degrees: f64) -> (f64, f64) {
    let quarters = degrees / 90.;
    if quarters.is_finite() && quarters.fract() == 0. {
        return [(0., 1.), (1., 0.), (0., -1.), (-1., 0.)][quarters.rem_euclid(4.) as usize];
    }
    degrees.to_radians().sin_cos()
}

impl Matrix {
    pub(super) const IDENTITY: Self = Self { elements: IDENTITY, flat: true, mutable: true };

    pub(crate) fn flat(values: [f64; 6]) -> Self {
        let mut elements = IDENTITY;
        for (place, value) in FLAT.into_iter().zip(values) { elements[place] = value; }
        Self { elements, ..Self::IDENTITY }
    }

    fn deep(elements: [f64; 16]) -> Self { Self { elements, flat: false, mutable: true } }

    fn from_numbers(values: &[f64]) -> Option<Self> {
        if let Ok(values) = values.try_into() { return Some(Self::flat(values)); }
        values.try_into().ok().map(Self::deep)
    }

    fn changeable(self, mutable: bool) -> Self { Self { mutable, ..self } }

    fn six(&self) -> [f64; 6] { FLAT.map(|place| self.elements[place]) }

    /// What a copy of the object in another place has.
    pub(super) fn stored(&self) -> Self { if self.flat { Self::flat(self.six()).changeable(self.mutable) } else { *self } }

    /// Self · other. Flat matrices do not touch the elements for depth, so that
    /// infinite numbers do not spread through products with zero.
    fn times(&self, other: &Self) -> Self {
        if self.flat && other.flat {
            let ([a, b, c, d, e, f], [g, h, i, j, k, l]) = (self.six(), other.six());
            let product = Self::flat([a * g + c * h, b * g + d * h, a * i + c * j, b * i + d * j, a * k + c * l + e, b * k + d * l + f]);
            return product.changeable(self.mutable);
        }
        let mut elements = [0.; 16];
        for (at, element) in elements.iter_mut().enumerate() {
            *element = (0..4).map(|step| self.elements[step * 4 + at % 4] * other.elements[at / 4 * 4 + step]).sum();
        }
        Self { elements, flat: false, mutable: self.mutable }
    }

    fn translate(&mut self, [x, y, z]: [f64; 3]) {
        if z != 0. { self.flat = false; }
        if x == 0. && y == 0. && z == 0. { return; }
        for row in 0..4 {
            if self.flat && row > 1 { break; }
            let depth = if self.flat { 0. } else { self.elements[8 + row] * z };
            self.elements[12 + row] += self.elements[row] * x + self.elements[4 + row] * y + depth;
        }
    }

    fn scale(&mut self, factors: [f64; 3]) {
        for (column, factor) in factors.into_iter().enumerate() {
            if factor == 1. { continue; }
            // Adding zero keeps a negative factor from making a negative zero.
            for element in &mut self.elements[column * 4..column * 4 + 4] { *element = *element * factor + 0.; }
        }
    }

    fn scale_around(&mut self, factors: [f64; 3], origin: [f64; 3], deep: bool) {
        self.translate(origin);
        self.scale(factors);
        if deep { self.flat = false; }
        self.translate(origin.map(|value| -value));
    }

    /// Turn the columns `from` and `to` into each other.
    fn mix(&mut self, from: usize, to: usize, (sine, cosine): (f64, f64)) {
        for row in 0..4 {
            let (a, b) = (self.elements[from * 4 + row], self.elements[to * 4 + row]);
            self.elements[from * 4 + row] = a * cosine + b * sine + 0.;
            self.elements[to * 4 + row] = b * cosine - a * sine + 0.;
        }
    }

    fn rotate(&mut self, [x, y, z]: [f64; 3]) {
        if x != 0. || y != 0. { self.flat = false; }
        for (angle, from, to) in [(z, 0, 1), (y, 2, 0), (x, 1, 2)] {
            if angle != 0. { self.mix(from, to, turn(angle)); }
        }
    }

    fn rotate_around([x, y, z]: [f64; 3], angle: f64) -> Self {
        let flat = x == 0. && y == 0.;
        let length = x.hypot(y).hypot(z);
        let mut out = Self { flat, ..Self::IDENTITY };
        // An axis without a direction turns nothing.
        if length == 0. || angle == 0. { return out; }
        if flat && !length.is_nan() { out.rotate([0., 0., if z < 0. { -angle } else { angle }]); return out; }
        let [x, y, z] = [x, y, z].map(|part| part / length);
        let ((sine, cosine), rest) = (turn(angle), 1. - turn(angle).1);
        out.elements = [
            cosine + x * x * rest, x * y * rest + z * sine, x * z * rest - y * sine, 0.,
            x * y * rest - z * sine, cosine + y * y * rest, y * z * rest + x * sine, 0.,
            x * z * rest + y * sine, y * z * rest - x * sine, cosine + z * z * rest, 0.,
            0., 0., 0., 1.];
        out
    }

    fn inverse(&self) -> Self {
        let none = Self { mutable: self.mutable, ..Self::deep([f64::NAN; 16]) };
        if self.flat {
            let [a, b, c, d, e, f] = self.six();
            let size = a * d - b * c;
            if size == 0. || !size.is_finite() { return none; }
            let out = [d / size, -b / size, -c / size, a / size, (c * f - d * e) / size, (b * e - a * f) / size];
            return Self::flat(out.map(|value| value + 0.)).changeable(self.mutable);
        }
        let m = &self.elements;
        // Determinants of the first two rows and of the last two rows, for each
        // pair of columns.
        let pair = |row: usize, one: usize, two: usize| m[one * 4 + row] * m[two * 4 + row + 1] - m[two * 4 + row] * m[one * 4 + row + 1];
        let upper = [pair(0, 0, 1), pair(0, 0, 2), pair(0, 0, 3), pair(0, 1, 2), pair(0, 1, 3), pair(0, 2, 3)];
        let lower = [pair(2, 0, 1), pair(2, 0, 2), pair(2, 0, 3), pair(2, 1, 2), pair(2, 1, 3), pair(2, 2, 3)];
        let size = upper[0] * lower[5] - upper[1] * lower[4] + upper[2] * lower[3] + upper[3] * lower[2] - upper[4] * lower[1] + upper[5] * lower[0];
        if size == 0. || !size.is_finite() { return none; }
        let at = |column: usize, row: usize| m[column * 4 + row];
        let mut elements = [0.; 16];
        for row in 0..4 {
            // The column of the source that this row of the result leaves out.
            let others: [usize; 3] = [[1, 2, 3], [0, 2, 3], [0, 1, 3], [0, 1, 2]][row];
            let find = |table: &[f64; 6], one: usize, two: usize| table[match (one, two) { (0, 1) => 0, (0, 2) => 1, (0, 3) => 2, (1, 2) => 3, (1, 3) => 4, _ => 5 }];
            for column in 0..4 {
                // The rows without `column` are one row and a pair of rows.
                let (single, table) = [(1, &lower), (0, &lower), (3, &upper), (2, &upper)][column];
                let [p, q, r] = others;
                let minor = at(p, single) * find(table, q, r) - at(q, single) * find(table, p, r) + at(r, single) * find(table, p, q);
                let sign = if (row + column) % 2 == 0 { 1. } else { -1. };
                elements[column * 4 + row] = sign * minor / size + 0.;
            }
        }
        Self { elements, flat: false, mutable: self.mutable }
    }

    pub(super) fn point(&self, [x, y, z, w]: [f64; 4]) -> [f64; 4] {
        if self.flat && z == 0. && w == 1. {
            let [a, b, c, d, e, f] = self.six();
            return [a * x + c * y + e, b * x + d * y + f, z, w];
        }
        std::array::from_fn(|row| [x, y, z, w].iter().enumerate().map(|(column, value)| self.elements[column * 4 + row] * value).sum())
    }

    fn set(&mut self, place: usize, value: f64) {
        self.elements[place] = value;
        if !FLAT.contains(&place) && value != IDENTITY[place] { self.flat = false; }
    }

    fn text(&self) -> Option<String> {
        if self.elements.iter().any(|value| !value.is_finite()) { return None; }
        let list = |values: &[f64]| values.iter().map(|&value| super::number_text(value)).collect::<Vec<_>>().join(", ");
        Some(if self.flat { format!("matrix({})", list(&self.six())) } else { format!("matrix3d({})", list(&self.elements)) })
    }
}

const DOUBLE: Type = Type::UNRESTRICTED_DOUBLE;

/// The names of the elements in the order of their attributes, with the places
/// of the elements. The first six are other names of flat elements.
const NAMES: [(&str, usize); 22] = [("a", 0), ("b", 1), ("c", 4), ("d", 5), ("e", 12), ("f", 13),
    ("m11", 0), ("m12", 1), ("m13", 2), ("m14", 3), ("m21", 4), ("m22", 5), ("m23", 6), ("m24", 7),
    ("m31", 8), ("m32", 9), ("m33", 10), ("m34", 11), ("m41", 12), ("m42", 13), ("m43", 14), ("m44", 15)];

static FLAT_INIT: Dictionary = Dictionary {
    name: "DOMMatrix2DInit",
    parent: None,
    fields: &[Field::new("a", DOUBLE), Field::new("b", DOUBLE), Field::new("c", DOUBLE), Field::new("d", DOUBLE), Field::new("e", DOUBLE), Field::new("f", DOUBLE),
        Field::new("m11", DOUBLE), Field::new("m12", DOUBLE), Field::new("m21", DOUBLE), Field::new("m22", DOUBLE), Field::new("m41", DOUBLE), Field::new("m42", DOUBLE)],
};

const fn element_of(name: &'static str, value: f64) -> Field { Field::or(name, DOUBLE, DefaultValue::Number(value)) }

pub(super) static MATRIX_INIT: Dictionary = Dictionary {
    name: "DOMMatrixInit",
    parent: Some(&FLAT_INIT),
    fields: &[Field::new("is2D", Type::Boolean), element_of("m13", 0.), element_of("m14", 0.), element_of("m23", 0.), element_of("m24", 0.), element_of("m31", 0.),
        element_of("m32", 0.), element_of("m33", 1.), element_of("m34", 0.), element_of("m43", 0.), element_of("m44", 1.)],
};

pub(super) const OTHER: Argument = Argument::or("other", Type::Dictionary(&MATRIX_INIT), DefaultValue::EmptyDictionary).converts_itself();

const TEXT_OR_NUMBERS: Type = Type::Union(&[Type::DomString, Type::Sequence(&DOUBLE)]);
const NEW: &[Signature] = &[Signature::new(&[Argument::optional("init", TEXT_OR_NUMBERS).converts_itself()], Type::Undefined)];
const MATRIX: Type = Type::Interface("DOMMatrix");

const fn number(name: &'static str, value: f64) -> Argument { Argument::or(name, DOUBLE, DefaultValue::Number(value)).converts_itself() }
const fn maybe(name: &'static str) -> Argument { Argument::optional(name, DOUBLE).converts_itself() }

/// A change of a matrix. Each has a method that returns a new matrix, or one
/// that changes its own, or both.
#[derive(Clone, Copy)]
enum Change { Translate, Scale, ScaleNonUniform, Scale3d, Rotate, RotateFromVector, RotateAxisAngle, SkewX, SkewY, Multiply, PreMultiply, FlipX, FlipY, Invert }

macro_rules! change {
    ($name:literal, $change:ident, [$($argument:expr),*], new) => {
        Member::operation($name, &[Signature::new(&[$($argument),*], MATRIX)], Run::Member(|runtime, id, args, host| {
            let matrix = runtime.changed_matrix(id, Change::$change, &args, host)?;
            runtime.new_matrix_value(matrix.changeable(true))
        }))
    };
    ($name:literal, $change:ident, [$($argument:expr),*], own) => {
        Member::operation($name, &[Signature::new(&[$($argument),*], MATRIX)], Run::Member(|runtime, id, args, host| {
            let matrix = runtime.changed_matrix(id, Change::$change, &args, host)?;
            runtime.set_matrix(id, matrix);
            Ok(Value::Object(id))
        }))
    };
}

const ARRAY_32: Argument = Argument::new("array32", Type::Interface("Float32Array")).converts_itself();
const ARRAY_64: Argument = Argument::new("array64", Type::Interface("Float64Array")).converts_itself();
const READ: Type = Type::Interface("DOMMatrixReadOnly");

fn made<const MUTABLE: bool>(runtime: &mut Runtime, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
    let matrix = runtime.matrix_init(args.first().unwrap_or(&Value::Undefined), host)?;
    runtime.new_matrix_value(matrix.changeable(MUTABLE))
}

const fn from_matrix<const MUTABLE: bool>(signatures: &'static [Signature]) -> Member<Objects> {
    Member::operation("fromMatrix", signatures, Run::Static(|runtime, args, host| made::<MUTABLE>(runtime, args, host))).at(Place::Constructor)
}

const fn from_array_32<const MUTABLE: bool>(signatures: &'static [Signature]) -> Member<Objects> {
    Member::operation("fromFloat32Array", signatures, Run::Static(|runtime, args, _| runtime.matrix_from_array(args, Kind::F32, MUTABLE))).at(Place::Constructor)
}

const fn from_array_64<const MUTABLE: bool>(signatures: &'static [Signature]) -> Member<Objects> {
    Member::operation("fromFloat64Array", signatures, Run::Static(|runtime, args, _| runtime.matrix_from_array(args, Kind::F64, MUTABLE))).at(Place::Constructor)
}

fn element<const INDEX: usize>(runtime: &mut Runtime, id: usize, _: Vec<Value>, _: &mut dyn Host) -> Result<Value, Fault> {
    Ok(Value::Number(runtime.matrix(id).elements[NAMES[INDEX].1]))
}

fn set_element<const INDEX: usize>(runtime: &mut Runtime, id: usize, args: Vec<Value>, _: &mut dyn Host) -> Result<Value, Fault> {
    let mut matrix = runtime.matrix(id);
    matrix.set(NAMES[INDEX].1, args[0].to_number());
    runtime.set_matrix(id, matrix);
    Ok(Value::Undefined)
}

const fn read<const INDEX: usize>() -> Member<Objects> { Member::read_only(NAMES[INDEX].0, DOUBLE, Run::Member(element::<INDEX>)) }
const fn both<const INDEX: usize>() -> Member<Objects> { Member::attribute(NAMES[INDEX].0, DOUBLE, Run::Member(element::<INDEX>), Run::Member(set_element::<INDEX>)) }

pub(super) static READ_ONLY: Interface<Objects> = Interface {
    name: "DOMMatrixReadOnly",
    parent: Parent::None,
    exposed: Exposure::EVERYWHERE,
    secure_context: false,
    is: |runtime, id| runtime.known_matrix(id).is_some(),
    constructor: Some((NEW, Run::Constructor(|runtime, args, _, host| runtime.construct_matrix(args, false, host)))),
    mixins: &[],
    members: &[
        from_matrix::<false>(&[Signature::new(&[OTHER], READ)]),
        from_array_32::<false>(&[Signature::new(&[ARRAY_32], READ)]),
        from_array_64::<false>(&[Signature::new(&[ARRAY_64], READ)]),
        read::<0>(), read::<1>(), read::<2>(), read::<3>(), read::<4>(), read::<5>(), read::<6>(), read::<7>(), read::<8>(), read::<9>(), read::<10>(),
        read::<11>(), read::<12>(), read::<13>(), read::<14>(), read::<15>(), read::<16>(), read::<17>(), read::<18>(), read::<19>(), read::<20>(), read::<21>(),
        Member::read_only("is2D", Type::Boolean, Run::Member(|runtime, id, _, _| Ok(Value::Bool(runtime.matrix(id).flat)))),
        Member::read_only("isIdentity", Type::Boolean, Run::Member(|runtime, id, _, _| Ok(Value::Bool(runtime.matrix(id).elements == IDENTITY)))),
        change!("translate", Translate, [number("tx", 0.), number("ty", 0.), number("tz", 0.)], new),
        change!("scale", Scale, [number("scaleX", 1.), maybe("scaleY"), number("scaleZ", 1.), number("originX", 0.), number("originY", 0.), number("originZ", 0.)], new),
        change!("scaleNonUniform", ScaleNonUniform, [number("scaleX", 1.), number("scaleY", 1.)], new),
        change!("scale3d", Scale3d, [number("scale", 1.), number("originX", 0.), number("originY", 0.), number("originZ", 0.)], new),
        change!("rotate", Rotate, [number("rotX", 0.), maybe("rotY"), maybe("rotZ")], new),
        change!("rotateFromVector", RotateFromVector, [number("x", 0.), number("y", 0.)], new),
        change!("rotateAxisAngle", RotateAxisAngle, [number("x", 0.), number("y", 0.), number("z", 0.), number("angle", 0.)], new),
        change!("skewX", SkewX, [number("sx", 0.)], new),
        change!("skewY", SkewY, [number("sy", 0.)], new),
        change!("multiply", Multiply, [OTHER], new),
        change!("flipX", FlipX, [], new),
        change!("flipY", FlipY, [], new),
        change!("inverse", Invert, [], new),
        Member::operation("transformPoint", &[Signature::new(&[super::point_api::GIVEN], Type::Interface("DOMPoint"))], Run::Member(|runtime, id, args, host| {
            let point = runtime.point_init(args.first().unwrap_or(&Value::Undefined), host)?;
            let point = runtime.matrix(id).point(point);
            runtime.new_point_value(point, true)
        })),
        Member::operation("toFloat32Array", &[Signature::new(&[], Type::Interface("Float32Array"))], Run::Member(|runtime, id, _, _| runtime.matrix_array(id, Kind::F32))),
        Member::operation("toFloat64Array", &[Signature::new(&[], Type::Interface("Float64Array"))], Run::Member(|runtime, id, _, _| runtime.matrix_array(id, Kind::F64))),
        Member::operation("toString", &[Signature::new(&[], Type::DomString)], Run::Member(|runtime, id, _, _| {
            let Some(text) = runtime.matrix(id).text() else {
                return Err(Fault::thrown(runtime.native_dom_exception("InvalidStateError", "A matrix with numbers that are not finite has no text.")?));
            };
            runtime.work(text.len())?;
            Ok(Value::String(text))
        })),
        Member::operation("toJSON", &[Signature::new(&[], Type::Object)], Run::Member(|runtime, id, _, _| {
            let matrix = runtime.matrix(id);
            let json = runtime.new_object(None)?;
            for (name, place) in NAMES { runtime.set_property(json, name.into(), Value::Number(matrix.elements[place]))?; }
            runtime.set_property(json, "is2D".into(), Value::Bool(matrix.flat))?;
            runtime.set_property(json, "isIdentity".into(), Value::Bool(matrix.elements == IDENTITY))?;
            Ok(Value::Object(json))
        })),
    ],
    live: LiveProperties::NONE,
};

pub(super) static MUTABLE: Interface<Objects> = Interface {
    name: "DOMMatrix",
    parent: Parent::Described(&READ_ONLY),
    exposed: Exposure::EVERYWHERE,
    secure_context: false,
    is: |runtime, id| runtime.known_matrix(id).is_some_and(|matrix| matrix.mutable),
    constructor: Some((NEW, Run::Constructor(|runtime, args, _, host| runtime.construct_matrix(args, true, host)))),
    mixins: &[],
    members: &[
        from_matrix::<true>(&[Signature::new(&[OTHER], MATRIX)]),
        from_array_32::<true>(&[Signature::new(&[ARRAY_32], MATRIX)]),
        from_array_64::<true>(&[Signature::new(&[ARRAY_64], MATRIX)]),
        both::<0>(), both::<1>(), both::<2>(), both::<3>(), both::<4>(), both::<5>(), both::<6>(), both::<7>(), both::<8>(), both::<9>(), both::<10>(),
        both::<11>(), both::<12>(), both::<13>(), both::<14>(), both::<15>(), both::<16>(), both::<17>(), both::<18>(), both::<19>(), both::<20>(), both::<21>(),
        change!("multiplySelf", Multiply, [OTHER], own),
        change!("preMultiplySelf", PreMultiply, [OTHER], own),
        change!("translateSelf", Translate, [number("tx", 0.), number("ty", 0.), number("tz", 0.)], own),
        change!("scaleSelf", Scale, [number("scaleX", 1.), maybe("scaleY"), number("scaleZ", 1.), number("originX", 0.), number("originY", 0.), number("originZ", 0.)], own),
        change!("scale3dSelf", Scale3d, [number("scale", 1.), number("originX", 0.), number("originY", 0.), number("originZ", 0.)], own),
        change!("rotateSelf", Rotate, [number("rotX", 0.), maybe("rotY"), maybe("rotZ")], own),
        change!("rotateFromVectorSelf", RotateFromVector, [number("x", 0.), number("y", 0.)], own),
        change!("rotateAxisAngleSelf", RotateAxisAngle, [number("x", 0.), number("y", 0.), number("z", 0.), number("angle", 0.)], own),
        change!("skewXSelf", SkewX, [number("sx", 0.)], own),
        change!("skewYSelf", SkewY, [number("sy", 0.)], own),
        change!("invertSelf", Invert, [], own),
        Member::operation("setMatrixValue", &[Signature::new(&[Argument::new("transformList", Type::DomString).converts_itself()], MATRIX)], Run::Member(|runtime, id, args, host| {
            let matrix = runtime.matrix_text(&args[0], host)?;
            runtime.set_matrix(id, matrix);
            Ok(Value::Object(id))
        })),
    ],
    live: LiveProperties::NONE,
};

impl Runtime {
    /// The prototypes of read-only and of changeable matrices.
    pub(super) fn initialize_matrix_api(&mut self) -> Result<[usize; 2], Fault> {
        let read_only = self.new_object(None)?;
        let general = self.install_described_interface("DOMMatrixReadOnly", read_only)?;
        let matrix = self.new_object(None)?;
        self.objects[matrix].prototype = Some(Ordinary::Object(read_only));
        let constructor = self.install_described_interface("DOMMatrix", matrix)?;
        self.objects[self.function_properties[constructor]].prototype = Some(Ordinary::Function(general));
        // [LegacyWindowAlias]
        for alias in ["SVGMatrix", "WebKitCSSMatrix"] {
            self.put_binding(self.global_environment, alias.into(), Some(Value::Function(constructor)), Declaration::Var, false)?;
        }
        Ok([read_only, matrix])
    }

    /// An object with native data that a collection can free with it.
    pub(super) fn new_geometry_value(&mut self, geometry: Geometry) -> Result<Value, Fault> {
        self.ensure_global_intrinsics("DOMMatrix")?;
        self.work(Geometry::BYTES)?;
        if self.value_bytes.saturating_add(Geometry::BYTES) > self.limits.heap.retained_values { return Err(Fault::new("Geometry retained-value limit reached.")); }
        let object = self.new_object(None)?;
        let roots = &self.rect_roots;
        self.objects[object].prototype = match &geometry {
            Geometry::Matrix(matrix) => roots.matrices.map(|matrices| matrices[usize::from(matrix.mutable)]),
            Geometry::Quad(_) => roots.quad,
            Geometry::List(_) => roots.list,
        }.map(Ordinary::Object);
        self.objects[object].geometry = Some(Box::new(geometry));
        // The new object can have started a collection.
        self.value_bytes += Geometry::BYTES;
        Ok(Value::Object(object))
    }

    pub(super) fn new_matrix_value(&mut self, matrix: Matrix) -> Result<Value, Fault> { self.new_geometry_value(Geometry::Matrix(matrix)) }

    fn known_matrix(&self, id: usize) -> Option<Matrix> {
        match self.objects[id].geometry.as_deref() { Some(&Geometry::Matrix(matrix)) => Some(matrix), _ => None }
    }

    fn matrix(&self, id: usize) -> Matrix { self.known_matrix(id).expect("the receiver was checked") }

    /// Elements of a matrix that stays the same kind of object.
    fn set_matrix(&mut self, id: usize, matrix: Matrix) {
        let mutable = self.matrix(id).mutable;
        if let Some(Geometry::Matrix(own)) = self.objects[id].geometry.as_deref_mut() { *own = matrix.changeable(mutable); }
    }

    fn construct_matrix(&mut self, args: &[Value], mutable: bool, host: &mut dyn Host) -> Result<Value, Fault> {
        let init = args.first().unwrap_or(&Value::Undefined);
        let matrix = match init {
            Value::Undefined => Matrix::IDENTITY,
            Value::Object(_) | Value::Function(_) | Value::Host(_) => self.geometry_call(|runtime| match runtime.iterator_method(init, host)? {
                Some(method) => runtime.matrix_sequence(init, method, host),
                None => runtime.matrix_text(init, host),
            })?,
            _ => self.matrix_text(init, host)?,
        };
        self.new_matrix_value(matrix.changeable(mutable))
    }

    fn matrix_sequence(&mut self, source: &Value, method: Value, host: &mut dyn Host) -> Result<Matrix, Fault> {
        let source = self.copy_value(source)?;
        let mut iterator = self.iterator_from_method(source, method, host)?;
        let (mut values, mut count) = ([0.; 16], 0);
        // Every entry is converted, also those of a list that is too long.
        while let Some(entry) = self.iterator_next(&mut iterator, host)? {
            self.step()?;
            let value = self.coordinate(&entry, host)?;
            if let Some(place) = values.get_mut(count) { *place = value; }
            count += 1;
        }
        values.get(..count).and_then(Matrix::from_numbers)
            .ok_or_else(|| Fault::exception("TypeError", "A matrix needs 6 or 16 numbers."))
    }

    /// The matrix of a list of CSS transforms.
    fn matrix_text(&mut self, value: &Value, host: &mut dyn Host) -> Result<Matrix, Fault> {
        let value = self.copy_value(value)?;
        let text = match self.geometry_call(|runtime| runtime.primitive_with_hint(value, true, host))? {
            Value::StringUnits(units) => self.usv_string_units(&units)?,
            value => value.script_text()?,
        };
        self.work(text.len())?;
        match transform_list::parse(&text) {
            Some(matrix) => Ok(matrix),
            None => Err(Fault::thrown(self.native_dom_exception("SyntaxError", "The text is not a list of transforms with absolute lengths.")?)),
        }
    }

    fn matrix_from_array(&mut self, args: &[Value], kind: Kind, mutable: bool) -> Result<Value, Fault> {
        let view = match args.first() { Some(&Value::Object(id)) => self.typed_view(id).filter(|view| view.kind == kind), _ => None };
        let Some(view) = view else { return Err(Fault::exception("TypeError", "A matrix needs an array of this type.")) };
        let size = if kind == Kind::F32 { 4 } else { 8 };
        // An array whose buffer was handed over has no numbers.
        let bytes = if self.buffer_is_detached(view.buffer) { &[][..] } else { &self.buffer_bytes(view.buffer)?[view.offset..view.offset + view.length * size] };
        let mut values = [0.; 16];
        if view.length <= 16 {
            for (value, bytes) in values.iter_mut().zip(bytes.chunks_exact(size)) {
                *value = if kind == Kind::F32 { f32::from_le_bytes(bytes.try_into().unwrap()).into() } else { f64::from_le_bytes(bytes.try_into().unwrap()) };
            }
        }
        let count = bytes.len() / size;
        let matrix = values.get(..count).and_then(Matrix::from_numbers).ok_or_else(|| Fault::exception("TypeError", "A matrix needs 6 or 16 numbers."))?;
        self.new_matrix_value(matrix.changeable(mutable))
    }

    fn matrix_array(&mut self, id: usize, kind: Kind) -> Result<Value, Fault> {
        let elements = self.matrix(id).elements;
        let bytes: Vec<u8> = elements.iter().flat_map(|&value| if kind == Kind::F32 { (value as f32).to_le_bytes().to_vec() } else { value.to_le_bytes().to_vec() }).collect();
        self.work(bytes.len())?;
        self.hold_new_objects(|runtime| {
            let array = runtime.new_typed(kind, elements.len())?;
            let buffer = runtime.typed_view(array).expect("a new array").buffer;
            runtime.buffer_bytes_mut(buffer)?.copy_from_slice(&bytes);
            Ok(Value::Object(array))
        })
    }

    /// The matrix of a DOMMatrixInit dictionary.
    pub(super) fn matrix_init(&mut self, source: &Value, host: &mut dyn Host) -> Result<Matrix, Fault> {
        if matches!(source, Value::Null | Value::Undefined) { return Ok(Matrix::IDENTITY); }
        if !matches!(source, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return Err(Fault::exception("TypeError", "DOMMatrixInit requires an object dictionary."));
        }
        let (mut short, mut long, mut flat) = ([None; 6], [None; 16], None);
        for field in MATRIX_INIT.reads() {
            let value = self.geometry_call(|runtime| runtime.read_property(source, field.name, host))?;
            if matches!(value, Value::Undefined) { continue; }
            if field.name == "is2D" { flat = Some(value.truthy()); continue; }
            let index = NAMES.iter().position(|(name, _)| *name == field.name).expect("a matrix has this element");
            let value = Some(self.coordinate(&value, host)?);
            if index < 6 { short[index] = value; } else { long[NAMES[index].1] = value; }
        }
        for (value, place) in short.into_iter().zip(FLAT) {
            if let (Some(one), Some(two)) = (value, long[place]) {
                if one != two && !(one.is_nan() && two.is_nan()) {
                    return Err(Fault::exception("TypeError", format!("Two names of the matrix element m{}{} have different values.", place / 4 + 1, place % 4 + 1)));
                }
            }
            long[place] = long[place].or(value);
        }
        let elements: [f64; 16] = std::array::from_fn(|place| long[place].unwrap_or(IDENTITY[place]));
        let deep = (0..16).any(|place| !FLAT.contains(&place) && elements[place] != IDENTITY[place]);
        if deep && flat == Some(true) { return Err(Fault::exception("TypeError", "A 2D matrix has no elements for depth.")); }
        Ok(if flat.unwrap_or(!deep) { Matrix::flat(FLAT.map(|place| elements[place])) } else { Matrix::deep(elements) })
    }

    /// The matrix of an object after a change. The arguments are converted
    /// first, which can change the object itself.
    fn changed_matrix(&mut self, id: usize, change: Change, args: &[Value], host: &mut dyn Host) -> Result<Matrix, Fault> {
        if matches!(change, Change::Multiply | Change::PreMultiply) {
            let other = self.matrix_init(args.first().unwrap_or(&Value::Undefined), host)?;
            let matrix = self.matrix(id);
            return Ok(if matches!(change, Change::Multiply) { matrix.times(&other) } else { other.times(&matrix) });
        }
        let mut given = [None; 6];
        for (value, argument) in given.iter_mut().zip(args) {
            if !matches!(argument, Value::Undefined) { *value = Some(self.coordinate(argument, host)?); }
        }
        let or = |index: usize, value: f64| given[index].unwrap_or(value);
        let mut matrix = self.matrix(id);
        match change {
            Change::Translate => matrix.translate([or(0, 0.), or(1, 0.), or(2, 0.)]),
            Change::Scale => {
                let x = or(0, 1.);
                matrix.scale_around([x, or(1, x), or(2, 1.)], [or(3, 0.), or(4, 0.), or(5, 0.)], or(2, 1.) != 1.);
            }
            Change::ScaleNonUniform => matrix.scale([or(0, 1.), or(1, 1.), 1.]),
            Change::Scale3d => matrix.scale_around([or(0, 1.); 3], [or(1, 0.), or(2, 0.), or(3, 0.)], or(0, 1.) != 1.),
            // One angle alone turns in the plane.
            Change::Rotate if given[1].is_none() && given[2].is_none() => matrix.rotate([0., 0., or(0, 0.)]),
            Change::Rotate => matrix.rotate([or(0, 0.), or(1, 0.), or(2, 0.)]),
            Change::RotateFromVector => {
                let (x, y) = (or(0, 0.), or(1, 0.));
                if x != 0. || y != 0. { matrix.rotate([0., 0., y.atan2(x).to_degrees()]); }
            }
            Change::RotateAxisAngle => matrix = matrix.times(&Matrix::rotate_around([or(0, 0.), or(1, 0.), or(2, 0.)], or(3, 0.))),
            Change::SkewX => matrix = matrix.times(&Matrix::flat([1., 0., or(0, 0.).to_radians().tan(), 1., 0., 0.])),
            Change::SkewY => matrix = matrix.times(&Matrix::flat([1., or(0, 0.).to_radians().tan(), 0., 1., 0., 0.])),
            Change::FlipX => matrix.scale([-1., 1., 1.]),
            Change::FlipY => matrix.scale([1., -1., 1.]),
            Change::Invert => matrix = matrix.inverse(),
            Change::Multiply | Change::PreMultiply => unreachable!("done above"),
        }
        Ok(matrix)
    }
}

#[cfg(test)]
#[path = "matrix_api_tests.rs"]
pub(super) mod tests;
