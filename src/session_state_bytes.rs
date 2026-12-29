//! Stored values as bytes. Objects name each other by their place in the list,
//! so the reader checks that every place holds what it is used for.
use super::{Data, StateDomException, StateGraph, StateNode, StateNodeKind, StateText, StateValue};
use crate::javascript::binary_data::Kind;
use crate::wire::{wire, Broken, Input, Wire};
#[cfg(test)]
use crate::wire::Pick;

wire!(enum Data { Null, Undefined, Bool(value), Number(value), String(text), StringUnits(units), BigInt(text), Graph(graph) });
wire!(enum StateText { String(text), StringUnits(units) });
wire!(enum StateValue {
    Null, Undefined, Bool(value), Number(value), String(text), StringUnits(units), BigInt(text), Reference(slot),
    TransferredPort(port),
});
wire!(struct StateNode { kind, properties });
wire!(struct StateDomException { name, message });
wire!(enum StateNodeKind {
    Ordinary, Array(length), Date(time), BooleanObject(value), NumberObject(value), BigIntObject(text),
    StringObject(text), StringUnitsObject(units), RegExp(matcher), Error { name, message }, ArrayBuffer(bytes),
    Blob(data), TransferredArrayBuffer(index), TypedArray { buffer, offset, length, kind },
    DataView { buffer, offset, length }, DomException(data), DomRect { coordinates, mutable, shape },
    DomMatrix(matrix), DomQuad(points), ImageData { view, width, height }, Collection { map, entries },
});

const ERRORS: [&str; 7] = ["Error", "EvalError", "RangeError", "ReferenceError", "SyntaxError", "TypeError", "URIError"];

fn sound(nodes: &[StateNode], root: usize) -> bool {
    // An array of elements lies whole in the bytes of a buffer that comes before it.
    let within = |slot: usize, buffer: usize, offset: usize, length: usize, size: usize| {
        let Some(StateNode { kind: StateNodeKind::ArrayBuffer(bytes), .. }) = nodes[..slot].get(buffer) else { return false };
        offset % size == 0 && length.checked_mul(size).and_then(|length| length.checked_add(offset))
            .is_some_and(|end| end <= bytes.len())
    };
    // Handles of one page mean nothing in another one.
    let value = |value: &StateValue| match value {
        StateValue::Reference(slot) => *slot < nodes.len(),
        StateValue::TransferredPort(_) => false,
        _ => true,
    };
    root < nodes.len() && nodes.iter().enumerate().all(|(slot, node)| {
        node.properties.iter().all(|(_, stored)| value(stored)) && match &node.kind {
            StateNodeKind::Array(length) => u32::try_from(*length).is_ok(),
            StateNodeKind::Error { name, .. } => ERRORS.contains(name),
            StateNodeKind::TransferredArrayBuffer(_) => false,
            StateNodeKind::TypedArray { buffer, offset, length, kind } => within(slot, *buffer, *offset, *length, kind.size()),
            StateNodeKind::DataView { buffer, offset, length } => within(slot, *buffer, *offset, *length, 1),
            StateNodeKind::DomQuad(points) => points.iter().all(|point| nodes[..slot].get(*point).is_some_and(|node|
                matches!(node.kind, StateNodeKind::DomRect { shape: crate::javascript::Shape::Point, .. }))),
            StateNodeKind::ImageData { view, width, height } => nodes[..slot].get(*view).is_some_and(|node|
                matches!(node.kind, StateNodeKind::TypedArray { length, kind: Kind::U8Clamped, .. }
                    if *width > 0 && *height > 0 && length as u128 == 4 * u128::from(*width) * u128::from(*height))),
            StateNodeKind::Collection { map, entries } => (!map || entries.len() % 2 == 0) && entries.iter().all(value),
            _ => true,
        }
    })
}

impl Wire for StateGraph {
    fn write(&self, out: &mut crate::wire::Output) {
        self.nodes.write(out);
        self.root.write(out);
    }

    fn read(input: &mut Input<'_>) -> Result<Self, Broken> {
        let (nodes, root) = (Vec::read(input)?, usize::read(input)?);
        if sound(&nodes, root) { Ok(Self::from_nodes(nodes, root)) } else { Err(Broken::Value) }
    }

    #[cfg(test)]
    fn any(pick: &mut Pick) -> Self {
        let point = || StateNode {
            kind: StateNodeKind::DomRect { coordinates: Box::new([0.; 4]), mutable: true, shape: crate::javascript::Shape::Point },
            properties: Vec::new(),
        };
        let pixels = StateNodeKind::TypedArray { buffer: 0, offset: 8, length: 8, kind: Kind::U8Clamped };
        let mut nodes = vec![
            StateNode { kind: StateNodeKind::ArrayBuffer(vec![7; 64]), properties: Vec::new() },
            StateNode { kind: pixels, properties: Vec::new() }, point(),
        ];
        nodes.extend((0..pick.below(4)).map(|_| StateNode::any(pick)));
        let count = nodes.len();
        let fit = |value: &mut StateValue| match value {
            StateValue::Reference(slot) => *slot %= count,
            StateValue::TransferredPort(_) => *value = StateValue::Reference(0),
            _ => {}
        };
        for node in nodes.iter_mut().skip(3) {
            node.properties.iter_mut().for_each(|(_, value)| fit(value));
            match &mut node.kind {
                StateNodeKind::Array(length) => *length = pick.below(9),
                StateNodeKind::Error { name, .. } => *name = ERRORS[pick.below(ERRORS.len())],
                StateNodeKind::TransferredArrayBuffer(_) => node.kind = StateNodeKind::Ordinary,
                StateNodeKind::TypedArray { buffer, offset, length, .. } => (*buffer, *offset, *length) = (0, 16, pick.below(4)),
                StateNodeKind::DataView { buffer, offset, length } => (*buffer, *offset, *length) = (0, 3, pick.below(9)),
                StateNodeKind::DomQuad(points) => *points = [2; 4],
                StateNodeKind::ImageData { view, width, height } => (*view, *width, *height) = (1, 2, 1),
                StateNodeKind::Collection { map, entries } => {
                    if *map && entries.len() % 2 == 1 { entries.pop(); }
                    entries.iter_mut().for_each(fit);
                }
                _ => {}
            }
        }
        Self::from_nodes(nodes, pick.below(count))
    }
}

#[cfg(test)]
fn node(kind: StateNodeKind) -> StateNode { StateNode { kind, properties: Vec::new() } }

#[cfg(test)]
fn back(nodes: Vec<StateNode>, root: usize) -> Result<StateGraph, Broken> {
    let mut bytes = crate::wire::Output::new();
    StateGraph::from_nodes(nodes, root).write(&mut bytes);
    StateGraph::read(&mut Input::new(&bytes))
}

#[test]
fn stored_values_cross_as_bytes() {
    let mut pick = Pick::default();
    for _ in 0..60 { crate::wire::check(&Data::any(&mut pick), Data::write, Data::read); }
    while !pick.unseen().is_empty() { crate::wire::check(&Data::any(&mut pick), Data::write, Data::read); }
}

#[test]
fn a_graph_whose_places_do_not_fit_is_refused() {
    let buffer = || node(StateNodeKind::ArrayBuffer(vec![0; 8]));
    let view = |buffer, offset, length, kind| node(StateNodeKind::TypedArray { buffer, offset, length, kind });
    assert!(back(vec![buffer(), view(0, 4, 1, Kind::U32)], 1).is_ok());
    let list = |value| vec![node(StateNodeKind::Collection { map: false, entries: vec![value] })];
    assert!(back(list(StateValue::Reference(0)), 0).is_ok());
    for (nodes, root) in [
        (vec![], 0),
        (vec![buffer()], 1),
        (vec![buffer(), view(0, 4, 2, Kind::U32)], 1),
        (vec![buffer(), view(0, 2, 1, Kind::U32)], 1),
        (vec![buffer(), view(0, 8, usize::MAX, Kind::F64)], 1),
        (vec![view(1, 0, 1, Kind::U8), buffer()], 0),
        (vec![buffer(), node(StateNodeKind::DataView { buffer: 1, offset: 0, length: 0 })], 1),
        (vec![buffer(), node(StateNodeKind::DomQuad([0; 4]))], 1),
        (vec![buffer(), view(0, 0, 8, Kind::U8Clamped), node(StateNodeKind::ImageData { view: 1, width: 3, height: 1 })], 2),
        (vec![node(StateNodeKind::Collection { map: true, entries: vec![StateValue::Null] })], 0),
        (list(StateValue::Reference(1)), 0),
        (list(StateValue::TransferredPort(0)), 0),
        (vec![node(StateNodeKind::TransferredArrayBuffer(0))], 0),
        (vec![node(StateNodeKind::Error { name: "loop", message: None })], 0),
        (vec![node(StateNodeKind::Array(usize::MAX))], 0),
    ] {
        assert_eq!(back(nodes, root).err(), Some(Broken::Value));
    }
}
