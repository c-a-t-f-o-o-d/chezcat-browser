//! The ordinary-object and array branch of History storage serialization.
use super::*;
use crate::session_history::{StateGraph, StateKey, StateNode, StateNodeKind, StateValue};
use std::{collections::HashMap, mem::size_of, sync::{Arc, Weak}};

pub(super) struct CachedGraph {
    source: Weak<StateGraph>,
    pub(super) value: Value,
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoHost;
    impl Host for NoHost {
        fn get(&mut self, _: u32, _: &str) -> Result<Value, String> { Err("Unexpected host get".into()) }
        fn set(&mut self, _: u32, _: &str, _: Value) -> Result<(), String> { Err("Unexpected host set".into()) }
        fn call(&mut self, _: u32, _: &str, _: &[Value]) -> Result<Value, String> { Err("Unexpected host call".into()) }
    }

    #[test]
    fn history_graph_refused_reconstruction_and_workspace_recover() {
        let mut runtime = Runtime::for_test();
        let mut host = NoHost;
        let Value::Object(root) = runtime.execute("({ item: [42] })", &mut host).unwrap() else { panic!() };
        let allowance = runtime.limits.heap.retained_values;
        let roots = runtime.transient_registration_is_empty();
        runtime.history_graph_scratch_bytes = allowance - 1;
        assert!(runtime.serialize_history_graph(root, allowance, &mut host).is_err());
        assert_eq!(runtime.history_graph_scratch_bytes, allowance - 1);
        assert_eq!(runtime.transient_registration_is_empty(), roots);
        runtime.history_graph_scratch_bytes = 0;
        runtime.begin_job();
        let graph = runtime.serialize_history_graph(root, allowance, &mut host).unwrap();

        let before = (runtime.objects.len(), runtime.properties, runtime.value_bytes);
        let limit = runtime.limits.heap.objects;
        runtime.limits.heap.objects = before.0 + 1;
        assert!(runtime.history_graph_value(&graph, &mut host).is_err());
        assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes), before);
        assert!(runtime.history_graph_cache.is_none());

        runtime.limits.heap.objects = limit;
        runtime.begin_job();
        let rebuilt = runtime.history_graph_value(&graph, &mut host).unwrap();
        assert!(!strict_equal(&rebuilt, &Value::Object(root)));
        assert!(strict_equal(&rebuilt, &runtime.history_graph_value(&graph, &mut host).unwrap()));
    }
}

struct SerializeFrame {
    object: usize,
    slot: usize,
    keys: std::vec::IntoIter<StringKey>,
    key_slots: usize,
}

struct Serializer {
    nodes: Vec<StateNode>,
    seen: HashMap<usize, usize>,
    frames: Vec<SerializeFrame>,
    payload: usize,
    allowance: usize,
}

impl Serializer {
    fn charge(&mut self, bytes: usize) -> Result<(), Fault> {
        self.payload = self.payload.checked_add(bytes)
            .filter(|&payload| payload <= self.allowance)
            .ok_or_else(|| Fault::new("Session history state storage allowance exceeded."))?;
        Ok(())
    }
}

impl Runtime {
    pub(super) fn history_clone_error(&mut self) -> Result<Fault, Fault> {
        Ok(Fault::thrown(self.native_dom_exception(
            "DataCloneError", "This value cannot be serialized as session history state.",
        )?))
    }

    pub(crate) fn clear_history_graph_cache(&mut self) {
        self.history_graph_cache = None;
    }

    pub(super) fn history_graph_value(&mut self, graph: &Arc<StateGraph>, host: &mut dyn Host) -> Result<Value, Fault> {
        let identity = Arc::downgrade(graph);
        if let Some(cached) = &self.history_graph_cache {
            if cached.source.ptr_eq(&identity) {
                return Ok(cached.value.clone());
            }
        }
        let checkpoint = (self.objects.len(), self.properties, self.value_bytes);
        let value = match self.with_intrinsic_realm(None, |runtime| runtime.deserialize_history_graph(graph, host)) {
            Ok(value) => value,
            Err(error) => {
                // Fresh ordinary objects have no author or host callbacks during
                // reconstruction. Nothing can observe them until it succeeds.
                self.objects.truncate(checkpoint.0);
                self.properties = checkpoint.1;
                self.value_bytes = checkpoint.2;
                return Err(error);
            }
        };
        self.history_graph_cache = Some(CachedGraph { source: identity, value: value.clone() });
        Ok(value)
    }

    pub(crate) fn history_graph_event_state(&mut self, graph: &Arc<StateGraph>, host: &mut dyn Host) -> Result<Value, String> {
        self.history_graph_value(graph, host).map_err(Fault::display)
    }

    fn charge_history_graph_scratch(&mut self, bytes: usize) -> Result<(), Fault> {
        self.history_graph_scratch_bytes = self.history_graph_scratch_bytes.checked_add(bytes)
            .filter(|&total| total <= self.limits.heap.retained_values)
            .ok_or_else(|| Fault::new("History serialization workspace allowance exceeded."))?;
        Ok(())
    }

    fn history_graph_slot(&mut self, encoder: &mut Serializer, id: usize) -> Result<usize, Fault> {
        if let Some(&slot) = encoder.seen.get(&id) {
            return Ok(slot);
        }
        let object = self.object(id)?;
        if object.proxy.is_some() || object.arguments.is_some() || object.window_named_properties
            || object.url.is_some() || object.headers.is_some()
            || object.response.is_some() || object.rect.is_some() || object.dom_exception.is_some()
            || object.promise.is_some() || object.binary.is_some()
            || object.collection.is_some() || object.iterator.is_some() || object.generator.is_some()
            || object.text.is_some() || object.error_data || object.regexp.is_some()
        {
            return Err(self.history_clone_error()?);
        }
        let kind = self.history_node_kind(id)?;
        let payload = kind.payload_bytes();
        encoder.charge(size_of::<StateNode>().saturating_add(payload))?;
        self.charge_history_graph_scratch(payload)?;
        self.push_transient_value(&Value::Object(id))?;
        // Date and primitive wrappers are serialized by their internal slot.
        // Their own properties, including getters, are outside that payload.
        let keys = if matches!(kind, StateNodeKind::Ordinary | StateNodeKind::Array(_)) {
            self.own_string_keys(id, true)?
        } else {
            Vec::new()
        };
        let key_slots = keys.capacity().saturating_mul(size_of::<StringKey>());
        let key_bytes = keys.iter().fold(key_slots, |total, key| total.saturating_add(key.capacity_bytes()));
        self.charge_history_graph_scratch(key_bytes)?;
        let previous_nodes = encoder.nodes.capacity();
        let previous_identities = encoder.seen.capacity();
        let previous_frames = encoder.frames.capacity();
        encoder.nodes.try_reserve(1).map_err(|_| Fault::new("Could not reserve history graph nodes."))?;
        encoder.seen.try_reserve(1).map_err(|_| Fault::new("Could not reserve history graph identities."))?;
        encoder.frames.try_reserve(1).map_err(|_| Fault::new("Could not reserve history graph traversal."))?;
        self.charge_history_graph_scratch(
            (encoder.nodes.capacity() - previous_nodes).saturating_mul(size_of::<StateNode>())
                .saturating_add((encoder.seen.capacity() - previous_identities).saturating_mul(size_of::<(usize, usize)>() + 1))
                .saturating_add((encoder.frames.capacity() - previous_frames).saturating_mul(size_of::<SerializeFrame>())),
        )?;
        let slot = encoder.nodes.len();
        encoder.nodes.push(StateNode { kind, properties: Vec::new() });
        encoder.seen.insert(id, slot);
        encoder.frames.push(SerializeFrame { object: id, slot, keys: keys.into_iter(), key_slots });
        Ok(slot)
    }

    fn history_node_kind(&mut self, id: usize) -> Result<StateNodeKind, Fault> {
        let object = self.object(id)?;
        if let Some(time) = object.date {
            return Ok(StateNodeKind::Date(time));
        }
        if object.primitive.is_some() {
            return match self.wrapped_primitive(&Value::Object(id))? {
                Some(Value::Bool(value)) => Ok(StateNodeKind::BooleanObject(value)),
                Some(Value::Number(value)) => Ok(StateNodeKind::NumberObject(value)),
                Some(Value::BigInt(value)) => Ok(StateNodeKind::BigIntObject(value)),
                Some(Value::String(value)) => Ok(StateNodeKind::StringObject(value)),
                Some(Value::StringUnits(value)) => Ok(StateNodeKind::StringUnitsObject(value)),
                _ => Err(self.history_clone_error()?),
            };
        }
        Ok(object.length.map_or(StateNodeKind::Ordinary, StateNodeKind::Array))
    }

    pub(super) fn serialize_history_graph(
        &mut self, root: usize, allowance: usize, host: &mut dyn Host,
    ) -> Result<Arc<StateGraph>, Fault> {
        let scratch = self.history_graph_scratch_bytes;
        let roots = self.root_marker();
        let result = self.capture_history_graph(root, allowance, host);
        self.restore_root_marker(roots);
        self.history_graph_scratch_bytes = scratch;
        result
    }

    fn capture_history_graph(&mut self, root: usize, allowance: usize, host: &mut dyn Host) -> Result<Arc<StateGraph>, Fault> {
        let mut encoder = Serializer {
            nodes: Vec::new(),
            seen: HashMap::new(),
            frames: Vec::new(),
            payload: 0,
            allowance,
        };
        encoder.charge(size_of::<StateGraph>() + 2 * size_of::<usize>())?;
        self.history_graph_slot(&mut encoder, root)?;
        while let Some(frame) = encoder.frames.last_mut() {
            self.step()?;
            let Some(key) = frame.keys.next() else {
                self.history_graph_scratch_bytes -= frame.key_slots;
                encoder.frames.pop();
                continue;
            };
            let object = frame.object;
            let slot = frame.slot;
            let properties = &self.object(object)?.properties;
            // Earlier getter calls may have deleted this own key.
            let own = match &key {
                StringKey::Scalar(name) => properties.get(name),
                StringKey::Units(units) => properties.get_units(units),
            };
            if own.is_none() {
                self.history_graph_scratch_bytes -= key.capacity_bytes();
                continue;
            }
            encoder.charge(size_of::<(StateKey, StateValue)>() + key.capacity_bytes())?;
            let receiver = Value::Object(object);
            let value = match &key {
                StringKey::Scalar(name) => self.read_property(&receiver, name, host)?,
                StringKey::Units(units) => self.read_units_property(&receiver, units, host)?,
            };
            let value = match value {
                Value::Null => StateValue::Null,
                Value::Undefined => StateValue::Undefined,
                Value::Bool(value) => StateValue::Bool(value),
                Value::Number(value) => StateValue::Number(value),
                Value::String(value) => {
                    encoder.charge(value.capacity())?;
                    self.charge_history_graph_scratch(value.capacity())?;
                    StateValue::String(value)
                }
                Value::StringUnits(value) => {
                    encoder.charge(value.capacity().saturating_mul(size_of::<u16>()))?;
                    self.charge_history_graph_scratch(value.capacity().saturating_mul(size_of::<u16>()))?;
                    StateValue::StringUnits(value)
                }
                Value::BigInt(value) => {
                    encoder.charge(value.len())?;
                    self.charge_history_graph_scratch(value.len())?;
                    StateValue::BigInt(value)
                }
                Value::Object(id) => StateValue::Reference(self.history_graph_slot(&mut encoder, id)?),
                Value::Symbol(_) | Value::Function(_) | Value::Host(_) => {
                    return Err(self.history_clone_error()?);
                }
            };
            let key = match key {
                StringKey::Scalar(name) => StateKey::String(name),
                StringKey::Units(units) => StateKey::StringUnits(units),
            };
            let properties = &mut encoder.nodes[slot].properties;
            let previous_properties = properties.capacity();
            properties.try_reserve(1).map_err(|_| Fault::new("Could not reserve history graph properties."))?;
            self.charge_history_graph_scratch((properties.capacity() - previous_properties)
                .saturating_mul(size_of::<(StateKey, StateValue)>()))?;
            properties.push((key, value));
        }
        let graph = StateGraph::from_nodes(encoder.nodes);
        if graph.payload_bytes() > allowance {
            return Err(Fault::new("Session history state storage allowance exceeded."));
        }
        Ok(Arc::new(graph))
    }

    pub(super) fn deserialize_history_graph(
        &mut self, graph: &StateGraph, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.work(graph.payload_bytes())?;
        let mut objects = Vec::new();
        objects.try_reserve_exact(graph.nodes.len()).map_err(|_| Fault::new("Could not reserve history reconstruction identities."))?;
        for node in &graph.nodes {
            let value = match &node.kind {
                StateNodeKind::Ordinary => Value::Object(self.new_object(None)?),
                StateNodeKind::Array(length) => Value::Object(self.new_object(Some(*length))?),
                StateNodeKind::Date(time) => self.date_object(*time)?,
                StateNodeKind::BooleanObject(value) => self.box_primitive(Value::Bool(*value))?,
                StateNodeKind::NumberObject(value) => self.box_primitive(Value::Number(*value))?,
                StateNodeKind::BigIntObject(value) => self.box_primitive(Value::BigInt(value.clone()))?,
                StateNodeKind::StringObject(value) => self.box_primitive(Value::String(value.clone()))?,
                StateNodeKind::StringUnitsObject(value) => self.box_primitive(Value::StringUnits(value.clone()))?,
            };
            let Value::Object(id) = value else {
                return Err(Fault::new("History reconstruction did not produce an object."));
            };
            objects.push(id);
        }
        for (slot, node) in graph.nodes.iter().enumerate() {
            let receiver = Value::Object(objects[slot]);
            for (key, value) in &node.properties {
                self.step()?;
                let key = match key {
                    StateKey::String(name) => PropertyKey::String(name.clone()),
                    StateKey::StringUnits(units) => PropertyKey::StringUnits(units.clone()),
                };
                let value = match value {
                    StateValue::Null => Value::Null,
                    StateValue::Undefined => Value::Undefined,
                    StateValue::Bool(value) => Value::Bool(*value),
                    StateValue::Number(value) => Value::Number(*value),
                    StateValue::String(value) => Value::String(value.clone()),
                    StateValue::StringUnits(value) => Value::StringUnits(value.clone()),
                    StateValue::BigInt(value) => Value::BigInt(value.clone()),
                    StateValue::Reference(slot) => Value::Object(*objects.get(*slot)
                        .ok_or_else(|| Fault::new("Invalid stored history graph reference."))?),
                };
                self.create_data_property(&receiver, key, value, host)?;
            }
        }
        objects.first().copied().map(Value::Object)
            .ok_or_else(|| Fault::new("Stored history graph has no root."))
    }
}
