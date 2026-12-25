//! Realm-independent graph serialization for classic History state.
use super::*;
use super::binary_data::Data as BinaryData;
use super::blob_api::SnapshotSource as BlobSnapshotSource;
use super::collections::Kind as CollectionKind;
use crate::session_history::{StateDomException, StateGraph, StateText, StateNode, StateNodeKind, StateValue};
use std::{collections::HashMap, mem::size_of, sync::{Arc, Weak}};

pub(super) struct CachedGraph {
    source: Weak<StateGraph>,
    pub(super) value: Value,
}

#[derive(Debug)]
enum QueuedGraphFailure {
    DecodeException,
    Other(Fault),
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
    fn structured_clone_receiver_refusal_keeps_senders_detached_and_refunds_storage() {
        let mut runtime = Runtime::for_test();
        let mut host = NoHost;
        let first = runtime.new_buffer(4).unwrap();
        let second = runtime.new_buffer(8).unwrap();
        let released = runtime.retained_binary;
        let before = (runtime.objects.len(), runtime.value_bytes - released);
        let limit = runtime.limits.heap.objects;
        runtime.limits.heap.objects = before.0 + 1;
        let entries = vec![Value::Object(first), Value::Object(second)];
        let error = runtime.commit_structured_clone(None, &Value::Null, None, None, entries, 0, &mut host).unwrap_err();
        assert!(error.message.contains("Object identity limit"), "{error:?}");
        assert_eq!((runtime.objects.len(), runtime.value_bytes), before);
        assert_eq!(runtime.retained_binary, 0);
        assert!(runtime.buffer_is_detached(first));
        assert!(runtime.buffer_is_detached(second));
        runtime.limits.heap.objects = limit;
        runtime.begin_job();
        let fresh = runtime.new_buffer(8).unwrap();
        assert_eq!(runtime.buffer_bytes(fresh).unwrap(), &[0; 8]);
    }

    #[test]
    fn structured_clone_pending_transfer_keeps_backing_charged_on_later_failure() {
        let mut runtime = Runtime::for_test();
        let mut host = NoHost;
        runtime.ensure_global_intrinsics("DOMException").unwrap();
        let first = runtime.new_buffer(4096).unwrap();
        let later = runtime.new_buffer(0).unwrap();
        drop(runtime.take_accounted_fixed_buffer(later));
        let retained = runtime.retained_binary;
        let baseline = runtime.value_bytes - retained;
        let objects = runtime.objects.len();
        runtime.limits.heap.retained_values = runtime.value_bytes;
        let entries = vec![Value::Object(first), Value::Object(later)];
        let error = runtime.commit_structured_clone(None, &Value::Null, None, None, entries, 0, &mut host).unwrap_err();
        assert_eq!(error.message, "DOMException retained-value limit reached.");
        assert!(error.exception.is_none());
        assert_eq!(runtime.objects.len(), objects);
        assert_eq!(runtime.retained_binary, 0);
        assert_eq!(runtime.value_bytes, baseline);
        assert!(runtime.buffer_is_detached(first));
        assert!(runtime.buffer_is_detached(later));
    }

    #[test]
    fn queued_graph_event_admission_refusal_rolls_back_the_unpublished_clone() {
        let mut runtime = Runtime::for_test();
        let mut host = NoHost;
        let Value::Object(root) = runtime.execute("({ item: [42] })", &mut host).unwrap() else { panic!() };
        let graph = runtime.serialize_history_graph(root, runtime.limits.heap.retained_values, &mut host).unwrap();
        let before = (runtime.objects.len(), runtime.properties, runtime.value_bytes);
        let error = runtime.prepare_queued_clone_graph(&graph, &[], &mut host, |_, _, value| {
            assert!(matches!(value, Value::Object(id) if *id != root));
            (Err::<(), _>(Fault::new("Event admission refused.")), false)
        }).unwrap_err();
        let QueuedGraphFailure::Other(error) = error else { panic!("Expected an admission refusal."); };
        assert_eq!(error.display(), "JavaScript error: Event admission refused.");
        assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes), before);
        assert!(runtime.history_graph_cache.is_none());

        runtime.begin_job();
        let value = runtime.prepare_queued_clone_graph(&graph, &[], &mut host, |_, _, value| (Ok(value.clone()), true)).unwrap();
        assert!(matches!(value, Value::Object(id) if id != root));
    }

    #[test]
    fn queued_graph_event_admission_refusal_does_not_cancel_microtasks() {
        let mut runtime = Runtime::for_test();
        let mut host = NoHost;
        runtime.execute("Promise.resolve().then(function() { return 42; });", &mut host).unwrap();
        assert!(runtime.has_queued_microtasks());
        let error = runtime.invoke_queued_message(
            QueuedMessageData::Primitive(&Value::Number(1.0)), &mut host,
            |_, _, _| Err("Event admission refused.".into()),
        ).unwrap_err();
        assert_eq!(error, "Event admission refused.");
        assert!(!runtime.invocation_failed_fatally());
        assert!(runtime.has_queued_microtasks());
        assert!(runtime.microtask_checkpoint(&mut host).unwrap().is_empty());
        assert!(!runtime.has_queued_microtasks());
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

    #[test]
    fn blob_and_file_snapshot_storage_refusal_rolls_back_and_recovers() {
        let mut runtime = Runtime::for_capacity_test();
        let mut host = NoHost;
        let Value::Object(root) = runtime.execute(r#"
            var bytes=new Uint8Array(8193);
            bytes[0]=11; bytes[4096]=222; bytes[8192]=17;
            var file=new File([bytes],'serialized.bin',{lastModified:109});
            var blob=file.slice(0,file.size);
            bytes.fill(99);
            [file,blob];
        "#, &mut host).unwrap() else { panic!("missing source graph") };
        let allowance = runtime.limits.heap.retained_values;
        let live = runtime.value_bytes;
        runtime.limits.heap.retained_values = live + 4096;
        let refused = runtime.serialize_history_graph(root, allowance, &mut host).unwrap_err();
        assert!(refused.display().contains("Blob snapshot storage allowance"));
        assert_eq!(runtime.history_graph_scratch_bytes, 0);
        assert_eq!(runtime.value_bytes, live);

        runtime.limits.heap.retained_values = allowance;
        runtime.begin_job();
        let graph = runtime.serialize_history_graph(root, allowance, &mut host).unwrap();
        let snapshots: Vec<_> = graph.nodes.iter().filter_map(|node| match &node.kind {
            StateNodeKind::Blob(data) => Some(data),
            _ => None,
        }).collect();
        assert_eq!(snapshots.len(), 2);
        for snapshot in snapshots {
            assert_eq!(snapshot.bytes().len(), 8193);
            assert_eq!([snapshot.bytes()[0], snapshot.bytes()[4096], snapshot.bytes()[8192]], [11, 222, 17]);
        }
        let before = (runtime.objects.len(), runtime.properties, runtime.value_bytes);
        // Keep the graph and one destination snapshot in budget. A refusal
        // on the second destination must discard the first and its storage.
        runtime.limits.heap.retained_values = before.2 + graph.payload_bytes() + 12_000;
        runtime.begin_job();
        let refused = runtime.rebuild_owned_clone_graph(&graph, &mut host).unwrap_err();
        assert!(refused.display().contains("Blob snapshot storage allowance"));
        assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes), before);

        runtime.limits.heap.retained_values = allowance;
        runtime.begin_job();
        let revived = runtime.rebuild_owned_clone_graph(&graph, &mut host).unwrap();
        runtime.define_global("revived", revived).unwrap();
        assert!(matches!(runtime.execute(
            "revived[0] instanceof File && revived[0].lastModified === 109 && revived[1] instanceof Blob;",
            &mut host,
        ).unwrap(), Value::Bool(true)));
    }

    #[test]
    fn blob_and_file_snapshot_storage_bounds_mixed_nodes_and_author_getters() {
        let mut runtime = Runtime::for_capacity_test();
        let mut host = NoHost;
        runtime.execute(r#"
            var blob=new Blob([new Uint8Array(8193)]);
            var buffer=new ArrayBuffer(12289);
            var beforeBuffer=[blob,buffer], afterBuffer=[buffer,blob];
            var withGetter={blob:blob,get later(){return new ArrayBuffer(12289);}};
        "#, &mut host).unwrap();
        let allowance = runtime.limits.heap.retained_values;
        for expression in ["beforeBuffer;", "afterBuffer;", "withGetter;"] {
            runtime.begin_job();
            let Value::Object(root) = runtime.execute(expression, &mut host).unwrap() else { panic!() };
            let used = runtime.value_bytes;
            let binary = runtime.retained_binary;
            // Either member fits alone. Keeping both live must refuse
            // regardless of traversal order or whether a getter makes one.
            runtime.limits.heap.retained_values = used + 17_000;
            let refusal = runtime.serialize_history_graph(root, allowance, &mut host).unwrap_err();
            assert_eq!(runtime.history_graph_scratch_bytes, 0);
            assert!(!runtime.history_graph_uses_heap);
            assert_eq!(runtime.retained_binary, binary);
            if expression == "withGetter;" {
                assert!(refusal.display().contains("allocating ArrayBuffer"));
                // The author call can retain its ordinary invocation metadata.
                assert!(runtime.value_bytes < used + 8193);
            } else {
                assert_eq!(runtime.value_bytes, used);
            }

            runtime.limits.heap.retained_values = allowance;
            runtime.begin_job();
            let graph = runtime.serialize_history_graph(root, allowance, &mut host).unwrap();
            let before = (runtime.objects.len(), runtime.properties, runtime.value_bytes);
            runtime.limits.heap.retained_values = before.2 + graph.payload_bytes() + 17_000;
            assert!(runtime.rebuild_owned_clone_graph(&graph, &mut host).is_err());
            assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes), before);
            runtime.limits.heap.retained_values = allowance;
        }
    }

    #[test]
    fn history_platform_reconstruction_refusal_preserves_published_native_roots() {
        let mut source = Runtime::for_test();
        let mut host = NoHost;
        let Value::Object(root) = source.execute(
            r"[new DOMException('\ud800', 'AbortError'), new ImageData(1, 1)]",
            &mut host,
        ).unwrap() else { panic!() };
        let graph = source.serialize_history_graph(root, source.limits.heap.retained_values, &mut host).unwrap();

        let mut initialized = Runtime::for_capacity_test();
        for name in ["ArrayBuffer", "DOMException", "ImageData"] {
            initialized.ensure_global_intrinsics(name).unwrap();
        }
        let before = (initialized.objects.len(), initialized.properties, initialized.value_bytes, initialized.retained_binary);
        let mut runtime = Runtime::for_capacity_test();
        let limit = runtime.limits.heap.objects;
        runtime.limits.heap.objects = before.0 + 2;
        let error = runtime.history_graph_value(&graph, &mut host).unwrap_err();
        assert!(error.message.contains("Object identity limit"), "{}", error.message);
        assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes, runtime.retained_binary), before);
        assert!(runtime.history_graph_cache.is_none());

        runtime.limits.heap.objects = limit;
        runtime.begin_job();
        let restored = runtime.history_graph_value(&graph, &mut host).unwrap();
        runtime.define_global("restored", restored).unwrap();
        runtime.execute(
            r"if (restored[0].code!==20||restored[0].message!=='\ud800'||Object.getPrototypeOf(restored[0])!==DOMException.prototype||Object.getPrototypeOf(restored[1])!==ImageData.prototype||restored[1].data.length!==4) throw 'restored native slots';",
            &mut host,
        ).unwrap();
    }

    #[test]
    fn history_rect_reconstruction_refuses_without_rolling_back_lazy_roots() {
        let mut source = Runtime::for_capacity_test();
        let mut host = NoHost;
        let Value::Object(root) = source.execute(
            "[new DOMRect(1, 2, 3, 4), new DOMRectReadOnly(5, 6, 7, 8)]",
            &mut host,
        ).unwrap() else { panic!() };
        let graph = source.serialize_history_graph(root, source.limits.heap.retained_values, &mut host).unwrap();

        let mut initialized = Runtime::for_capacity_test();
        initialized.ensure_global_intrinsics("DOMRect").unwrap();
        let before = (initialized.objects.len(), initialized.properties, initialized.value_bytes);
        let mut runtime = Runtime::for_capacity_test();
        assert!(runtime.objects.len() < before.0);
        let limit = runtime.limits.heap.objects;
        runtime.limits.heap.objects = before.0 + 2;
        let fault = runtime.history_graph_value(&graph, &mut host).unwrap_err();
        assert!(fault.message.contains("Object identity limit"), "{}", fault.message);
        assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes), before);
        assert!(runtime.history_graph_cache.is_none());

        runtime.limits.heap.objects = limit;
        runtime.begin_job();
        let restored = runtime.history_graph_value(&graph, &mut host).unwrap();
        runtime.define_global("restored", restored).unwrap();
        runtime.execute(
            "if(Object.getPrototypeOf(restored[0])!==DOMRect.prototype||restored[0].width!==3||Object.getPrototypeOf(restored[1])!==DOMRectReadOnly.prototype||restored[1].width!==7)throw 'restored geometry';",
            &mut host,
        ).unwrap();
    }

    #[test]
    fn history_binary_reconstruction_refusal_releases_buffer_and_can_retry() {
        let mut runtime = Runtime::for_test();
        let mut host = NoHost;
        let Value::Object(root) = runtime.execute(
            "var backing=new ArrayBuffer(8); [new DataView(backing), new Uint16Array(backing, 2, 2), backing]",
            &mut host,
        ).unwrap() else { panic!() };
        let graph = runtime.serialize_history_graph(root, runtime.limits.heap.retained_values, &mut host).unwrap();
        let mut initialized = Runtime::for_capacity_test();
        initialized.ensure_global_intrinsics("ArrayBuffer").unwrap();
        let before = (initialized.objects.len(), initialized.properties, initialized.value_bytes, initialized.retained_binary);
        let mut runtime = Runtime::for_capacity_test();
        assert!(runtime.objects.len() < before.0);
        let limit = runtime.limits.heap.objects;
        runtime.limits.heap.objects = before.0 + 2;
        let error = runtime.history_graph_value(&graph, &mut host).unwrap_err();
        assert!(error.message.contains("Object identity limit"), "{}", error.message);
        assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes, runtime.retained_binary), before);
        assert!(runtime.history_graph_cache.is_none());

        runtime.limits.heap.objects = limit;
        runtime.begin_job();
        let restored = runtime.history_graph_value(&graph, &mut host).unwrap();
        assert!(runtime.retained_binary >= before.3 + 8);
        runtime.define_global("restored", restored).unwrap();
        runtime.execute(
            "if(Object.getPrototypeOf(restored[0])!==DataView.prototype||Object.getPrototypeOf(restored[1])!==Uint16Array.prototype||restored[0].buffer!==restored[2]||restored[1].buffer!==restored[2])throw 'History binary prototypes or backing';",
            &mut host,
        ).unwrap();
    }

    #[test]
    fn history_error_bigint_message_obeys_storage_allowance() {
        let mut runtime = Runtime::for_test();
        let mut host = NoHost;
        let Value::Object(root) = runtime.execute(
            "var decimal=170141183460469231731687303715884105728n; var e=new Error(); e.message={toString:function(){return decimal}}; e",
            &mut host,
        ).unwrap() else { panic!() };
        let allowance = size_of::<StateGraph>() + 2 * size_of::<usize>() + size_of::<StateNode>() + 1;
        let roots = runtime.transient_registration_is_empty();
        let error = runtime.serialize_history_graph(root, allowance, &mut host).unwrap_err();
        assert!(error.message.contains("Session history state storage allowance exceeded"), "{}", error.message);
        assert_eq!(runtime.history_graph_scratch_bytes, 0);
        assert_eq!(runtime.transient_registration_is_empty(), roots);
        runtime.begin_job();
        let graph = runtime.serialize_history_graph(root, runtime.limits.heap.retained_values, &mut host).unwrap();
        let StateNodeKind::Error { message: Some(StateText::String(message)), .. } = &graph.nodes[0].kind else { panic!() };
        assert_eq!(message, "170141183460469231731687303715884105728");
    }

    #[test]
    fn history_regexp_limit_rolls_back_prior_matcher_and_can_retry() {
        let mut runtime = Runtime::for_test();
        let mut host = NoHost;
        let Value::Object(root) = runtime.execute("[/one/g, /two/y]", &mut host).unwrap() else { panic!() };
        let graph = runtime.serialize_history_graph(root, runtime.limits.heap.retained_values, &mut host).unwrap();
        let before = (runtime.objects.len(), runtime.properties, runtime.value_bytes, runtime.retained_regexp);
        let StateNodeKind::RegExp(matcher) = &graph.nodes[1].kind else { panic!() };
        let limit = runtime.limits.capacity.retained_regexp;
        runtime.limits.capacity.retained_regexp = before.3 + matcher.retained_bytes;
        assert!(runtime.history_graph_value(&graph, &mut host).unwrap_err().message.contains("Retained regexp limit"));
        assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes, runtime.retained_regexp), before);
        assert!(runtime.history_graph_cache.is_none());

        runtime.limits.capacity.retained_regexp = limit;
        runtime.begin_job();
        assert!(matches!(runtime.history_graph_value(&graph, &mut host), Ok(Value::Object(_))));
        assert!(runtime.retained_regexp > before.3 + matcher.retained_bytes);
    }

    #[test]
    fn history_collection_refused_entry_rolls_back_and_can_retry() {
        let mut runtime = Runtime::for_test();
        let mut host = NoHost;
        let Value::Object(root) = runtime.execute("new Map([[1, {}], [2, {}]])", &mut host).unwrap() else { panic!() };
        let graph = runtime.serialize_history_graph(root, runtime.limits.heap.retained_values, &mut host).unwrap();
        let before = (runtime.objects.len(), runtime.properties, runtime.value_bytes, runtime.collection_entries);
        let limit = runtime.limits.test_collection_entries;
        runtime.limits.test_collection_entries = Some((usize::MAX, before.3 + 1));
        let fault = runtime.history_graph_value(&graph, &mut host).unwrap_err();
        assert!(fault.message.contains("Collection entry limit reached"));
        assert_eq!((runtime.objects.len(), runtime.properties, runtime.value_bytes, runtime.collection_entries), before);
        assert!(runtime.history_graph_cache.is_none());
        runtime.limits.test_collection_entries = limit;
        runtime.begin_job();
        assert!(matches!(runtime.history_graph_value(&graph, &mut host), Ok(Value::Object(_))));
        assert_eq!(runtime.collection_entries, before.3 + 2);
    }
}

struct SerializeFrame {
    object: usize,
    slot: usize,
    input: FrameInput,
    backing_bytes: usize,
}

enum FrameInput {
    Properties(std::vec::IntoIter<StringKey>),
    Collection(std::vec::IntoIter<Value>),
    ErrorCause(bool),
}

enum FrameItem {
    Property(StringKey),
    CollectionValue(Value),
    ErrorCause,
}

impl FrameInput {
    fn next(&mut self) -> Option<FrameItem> {
        match self {
            Self::Properties(keys) => keys.next().map(FrameItem::Property),
            Self::Collection(values) => values.next().map(FrameItem::CollectionValue),
            Self::ErrorCause(pending) => std::mem::take(pending).then_some(FrameItem::ErrorCause),
        }
    }
}

#[derive(Default)]
struct TransferIndices {
    buffers: HashMap<usize, usize>,
    ports: HashMap<u32, usize>,
}

struct Serializer<'a> {
    nodes: Vec<StateNode>,
    seen: HashMap<usize, usize>,
    transfers: &'a TransferIndices,
    frames: Vec<SerializeFrame>,
    payload: usize,
    allowance: usize,
}

impl Serializer<'_> {
    fn charge(&mut self, bytes: usize) -> Result<(), Fault> {
        self.payload = self.payload.checked_add(bytes)
            .filter(|&payload| payload <= self.allowance)
            .ok_or_else(|| Fault::new("Session history state storage allowance exceeded."))?;
        Ok(())
    }
}

impl Runtime {
    pub(super) fn window_structured_clone(
        &mut self, args: &[Value], receiver: Value, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let Some(caller) = self.native_access_caller.flatten() else {
            return Err(Fault::exception("TypeError", "structuredClone requires an active Window caller."));
        };
        let window = match receiver {
            Value::Null | Value::Undefined => self.browser_global.map(|(window, _)| window),
            Value::Host(window) => Some(window),
            _ => None,
        }.ok_or_else(|| Fault::exception("TypeError", "structuredClone requires a Window receiver."))?;
        self.authorize_window_message(caller, window, true, host)?;
        self.validate_native_access(window, host)?;
        let realm = self.ensure_window_realm(window, host)?;
        self.with_intrinsic_realm(realm, |runtime| {
            runtime.clone_for_window(caller, window, args, host)
        })
    }

    fn clone_for_window(
        &mut self, caller: u32, window: u32, args: &[Value], host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let Some(value) = args.first() else {
            return Err(Fault::exception("TypeError", "structuredClone requires a value."));
        };
        let transfer = match args.get(1) {
            None | Some(Value::Null | Value::Undefined) => Value::Undefined,
            Some(options @ (Value::Object(_) | Value::Function(_) | Value::Host(_))) => {
                self.read_property(options, "transfer", host)?
            }
            Some(_) => return Err(Fault::exception("TypeError", "structuredClone options must be an object.")),
        };
        self.with_transfer_workspace(|runtime| {
            runtime.structured_clone_with_transfers_inner(caller, window, value, transfer, host)
        })
    }

    pub(super) fn with_transfer_workspace<T>(
        &mut self, operation: impl FnOnce(&mut Self) -> Result<T, Fault>,
    ) -> Result<T, Fault> {
        let scratch = self.history_graph_scratch_bytes;
        let uses_heap = self.history_graph_uses_heap;
        let roots = self.root_marker();
        let result = operation(self);
        self.restore_root_marker(roots);
        if self.history_graph_uses_heap {
            let retained = if uses_heap { scratch } else { 0 };
            self.value_bytes -= self.history_graph_scratch_bytes - retained;
        }
        self.history_graph_scratch_bytes = scratch;
        self.history_graph_uses_heap = uses_heap;
        result
    }

    fn structured_clone_with_transfers_inner(
        &mut self, caller: u32, window: u32, value: &Value, transfer: Value, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let entries = self.collect_structured_transfer(transfer, host)?;
        let indices = self.structured_transfer_indices(&entries, host)?;
        let root_port = match value {
            Value::Host(wrapper) => {
                let Some(&index) = indices.ports.get(wrapper) else { return Err(self.history_clone_error()?); };
                Some(index)
            }
            _ => None,
        };
        let graph = match value {
            Value::Object(root) => {
                Some(self.serialize_graph_with_transfers(*root, self.limits.heap.retained_values, &indices, host)?)
            }
            Value::Function(_) | Value::Symbol(_) => return Err(self.history_clone_error()?),
            _ => None,
        };
        // Option and graph getters can retire a caller or the receiving Window.
        self.authorize_window_message(caller, window, true, host)?;
        if entries.is_empty() {
            return if let Some(graph) = graph {
                self.rebuild_owned_clone_graph(&graph, host)
            } else {
                self.copy_value(value)
            };
        }
        self.validate_native_access(window, host)?;
        self.admit_window_port_transfers(&entries, window, host)?;
        self.commit_structured_clone(Some(window), value, graph.as_deref(), root_port, entries, indices.ports.len(), host)
    }

    fn commit_structured_clone(
        &mut self, window_destination: Option<u32>, value: &Value, graph: Option<&StateGraph>, root_port: Option<usize>,
        entries: Vec<Value>, port_count: usize, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let published = self.referenced_clone_ports(graph, root_port, port_count)?;
        self.with_staged_transfers(entries, port_count, true, host, window_destination, |runtime, moved, ports, host| {
            if !moved.is_empty() {
                runtime.ensure_global_intrinsics("ArrayBuffer")?;
            }
            if let Some(graph) = graph {
                runtime.work(graph.payload_bytes())?;
                runtime.prepare_history_graph_intrinsics(graph)?;
            }
            let reconstructed = runtime.clone_reconstruction_transaction(|runtime| {
                let result = runtime.receive_structured_transfers(value, graph, root_port, moved, ports, host);
                let keep = result.is_ok();
                (result, keep)
            });
            if reconstructed.is_ok() {
                // Only wrappers reachable from the return value are published.
                // Staging retires the other endpoints and their pending tasks.
                let mut exposed = published.into_iter();
                ports.retain(|_| !exposed.next().expect("staged port reachability"));
            }
            reconstructed
        })
    }

    fn referenced_clone_ports(
        &mut self, graph: Option<&StateGraph>, root: Option<usize>, count: usize,
    ) -> Result<Vec<bool>, Fault> {
        let mut referenced = Vec::new();
        if count == 0 {
            return Ok(referenced);
        }
        self.charge_history_graph_scratch(count.saturating_mul(size_of::<bool>()))?;
        referenced.try_reserve_exact(count).map_err(|_| Fault::new("Could not reserve MessagePort reachability."))?;
        self.charge_history_graph_scratch((referenced.capacity() - count).saturating_mul(size_of::<bool>()))?;
        referenced.resize(count, false);
        if let Some(index) = root {
            referenced[index] = true;
        }
        if let Some(graph) = graph {
            self.work(graph.payload_bytes())?;
            let mut mark = |value: &StateValue| {
                if let StateValue::TransferredPort(index) = value {
                    referenced[*index] = true;
                }
            };
            for node in &graph.nodes {
                for (_, value) in &node.properties {
                    mark(value);
                }
                if let StateNodeKind::Collection { entries, .. } = &node.kind {
                    for value in entries {
                        mark(value);
                    }
                }
            }
        }
        Ok(referenced)
    }

    fn with_staged_transfers<T>(
        &mut self, entries: Vec<Value>, port_count: usize, keep_runtime_charge: bool, host: &mut dyn Host,
        window_destination: Option<u32>,
        destination: impl FnOnce(&mut Self, Vec<Vec<u8>>, &mut Vec<u32>, &mut dyn Host) -> Result<T, Fault>,
    ) -> Result<T, Fault> {
        let mut capacity = 0;
        let mut ports = Vec::new();
        let result = (|| {
            let mut moved = Vec::new();
            let buffer_count = entries.len() - port_count;
            let bytes = buffer_count.saturating_mul(size_of::<Vec<u8>>())
                .saturating_add(port_count.saturating_mul(size_of::<u32>()));
            self.charge_history_graph_scratch(bytes)?;
            moved.try_reserve_exact(buffer_count).map_err(|_| Fault::new("Could not reserve buffer transfer records."))?;
            ports.try_reserve_exact(port_count).map_err(|_| Fault::new("Could not reserve port transfer records."))?;
            let extra = (moved.capacity() - buffer_count).saturating_mul(size_of::<Vec<u8>>())
                .saturating_add((ports.capacity() - port_count).saturating_mul(size_of::<u32>()));
            self.charge_history_graph_scratch(extra)?;
            // Sender mutations commit in list order, with backing storage
            // charged throughout the handoff to the receiver.
            for entry in entries {
                self.step()?;
                match entry {
                    Value::Object(id) => {
                        if self.buffer_is_detached(id) {
                            return Err(self.history_clone_error()?);
                        }
                        let bytes = self.take_accounted_fixed_buffer(id);
                        capacity += bytes.capacity();
                        moved.push(bytes);
                    }
                    Value::Host(wrapper) => {
                        self.validate_native_access(wrapper, host)?;
                        let Some(fresh) = host.transfer_message_port(wrapper, window_destination).map_err(Fault::new)? else {
                            return Err(self.history_clone_error()?);
                        };
                        ports.push(fresh);
                    }
                    _ => unreachable!("validated transferable"),
                }
            }
            destination(self, moved, &mut ports, host)
        })();
        if !ports.is_empty() {
            host.discard_message_ports(&ports);
        }
        if !keep_runtime_charge || result.is_err() {
            self.release_fixed_buffer_storage(capacity);
        }
        result
    }

    fn structured_transfer_indices(
        &mut self, entries: &[Value], host: &dyn Host,
    ) -> Result<TransferIndices, Fault> {
        let mut indices = TransferIndices::default();
        for entry in entries {
            match entry {
                Value::Object(id) if matches!(self.object(*id)?.binary, Some(BinaryData::Buffer(_))) => {
                    self.add_transfer_index(&mut indices.buffers, *id)?;
                }
                Value::Host(wrapper) if host.message_port_transfer_candidate(*wrapper) =>
                {
                    self.validate_native_access(*wrapper, host)?;
                    self.add_transfer_index(&mut indices.ports, *wrapper)?;
                }
                _ => return Err(self.history_clone_error()?),
            }
        }
        Ok(indices)
    }

    fn add_transfer_index<K: Eq + std::hash::Hash>(
        &mut self, indices: &mut HashMap<K, usize>, key: K,
    ) -> Result<(), Fault> {
        if indices.contains_key(&key) {
            return Err(self.history_clone_error()?);
        }
        let previous = indices.capacity();
        indices.try_reserve(1).map_err(|_| Fault::new("Could not reserve transfer identities."))?;
        self.charge_history_graph_scratch(
            (indices.capacity() - previous).saturating_mul(size_of::<(K, usize)>() + 1),
        )?;
        indices.insert(key, indices.len());
        Ok(())
    }

    pub(super) fn collect_structured_transfer(&mut self, input: Value, host: &mut dyn Host) -> Result<Vec<Value>, Fault> {
        if matches!(input, Value::Undefined) {
            return Ok(Vec::new());
        }
        if !matches!(input, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
            return Err(Fault::exception("TypeError", "Transfer must be an iterable object."));
        }
        let method = self.iterator_method(&input, host)?
            .ok_or_else(|| Fault::exception("TypeError", "Transfer must be iterable."))?;
        self.collect_structured_transfer_from_iterator(input, method, host)
    }

    pub(super) fn collect_structured_transfer_from_iterator(
        &mut self, input: Value, method: Value, host: &mut dyn Host,
    ) -> Result<Vec<Value>, Fault> {
        let mut iterator = self.iterator_from_method(input, method, host)?;
        let mut rooted = Ok(());
        iterator.reachability_edges(&mut |edge| {
            if rooted.is_ok() {
                rooted = self.push_transient_root(edge);
            }
        });
        rooted?;
        let mut entries = Vec::new();
        while let Some(entry) = self.iterator_next(&mut iterator, host)? {
            if !matches!(entry, Value::Object(_) | Value::Function(_) | Value::Host(_)) {
                return self.iterator_close(
                    &mut iterator, Err(Fault::exception("TypeError", "Transfer entries must be objects.")), host,
                );
            }
            self.step()?;
            self.push_transient_value(&entry)?;
            let capacity = entries.capacity();
            entries.try_reserve(1).map_err(|_| Fault::new("Could not reserve transfer entries."))?;
            self.charge_history_graph_scratch((entries.capacity() - capacity).saturating_mul(size_of::<Value>()))?;
            entries.push(entry);
        }
        Ok(entries)
    }

    fn admit_window_port_transfers(
        &mut self, entries: &[Value], destination: u32, host: &mut dyn Host,
    ) -> Result<(), Fault> {
        for entry in entries {
            if let Value::Host(wrapper) = entry {
                if !host.admit_window_port_move(*wrapper, destination).map_err(Fault::new)? {
                    return Err(self.history_clone_error()?);
                }
            }
        }
        Ok(())
    }

    pub(super) fn queue_transferred_message<'a>(
        &mut self, value: &'a Value, entries: Vec<Value>, host: &mut dyn Host,
        allowance: impl FnOnce(&dyn Host) -> Result<usize, String>,
        transfer_destination: impl FnOnce(&mut Self, &mut dyn Host) -> Result<Option<u32>, Fault>,
        queue: impl FnOnce(MessageSnapshot<'a>, &mut Vec<u32>, &mut dyn Host) -> Result<(), String>,
    ) -> Result<(), Fault> {
        let indices = self.structured_transfer_indices(&entries, host)?;
        let graph = match value {
            Value::Object(root) => {
                let limit = allowance(host).map_err(Fault::new)?.min(self.limits.heap.retained_values);
                let graph = self.serialize_graph_with_transfers(*root, limit, &indices, host)?;
                Some(Arc::try_unwrap(graph).map_err(|_| Fault::new("Message graph gained an unexpected owner."))?)
            }
            Value::Host(handle) if indices.ports.contains_key(handle) => None,
            Value::Host(_) | Value::Function(_) | Value::Symbol(_) => return Err(self.history_clone_error()?),
            _ => None,
        };
        let window_destination = transfer_destination(self, host)?;
        if let Some(destination) = window_destination {
            self.admit_window_port_transfers(&entries, destination, host)?;
        }
        self.with_staged_transfers(entries, indices.ports.len(), false, host, window_destination, |runtime, mut buffers, ports, host| {
            let message = if let Some(graph) = graph {
                runtime.work(graph.payload_bytes())?;
                let StateGraph { mut nodes, root, .. } = graph;
                for node in &mut nodes {
                    if let StateNodeKind::TransferredArrayBuffer(index) = node.kind {
                        let bytes = buffers.get_mut(index).ok_or_else(|| Fault::new("Missing queued ArrayBuffer backing."))?;
                        node.kind = StateNodeKind::ArrayBuffer(std::mem::take(bytes));
                    }
                }
                MessageSnapshot::Graph(Arc::new(StateGraph::from_nodes(nodes, root)))
            } else if let Value::Host(wrapper) = value {
                MessageSnapshot::Port(indices.ports[wrapper])
            } else {
                MessageSnapshot::Primitive(value)
            };
            // Unreachable transfer entries need no queue ownership.
            drop(buffers);
            queue(message, ports, host).map_err(Fault::new)
        })
    }

    fn receive_structured_transfers(
        &mut self, value: &Value, graph: Option<&StateGraph>, root_port: Option<usize>,
        moved: Vec<Vec<u8>>, ports: &[u32], host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.hold_new_objects(|runtime| {
            runtime.receive_structured_transfers_held(value, graph, root_port, moved, ports, host)
        })
    }

    fn receive_structured_transfers_held(
        &mut self, value: &Value, graph: Option<&StateGraph>, root_port: Option<usize>,
        moved: Vec<Vec<u8>>, ports: &[u32], host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        let mut buffers = Vec::new();
        buffers.try_reserve_exact(moved.len()).map_err(|_| Fault::new("Could not reserve received buffer identities."))?;
        self.charge_history_graph_scratch(buffers.capacity().saturating_mul(size_of::<usize>()))?;
        for bytes in moved {
            let id = self.new_object(None)?;
            self.install_accounted_fixed_buffer(id, bytes);
            buffers.push(id);
        }
        if let Some(graph) = graph {
            self.deserialize_history_graph_with_transfers(graph, &buffers, ports, host)
        } else if let Some(index) = root_port {
            ports.get(index).copied().map(Value::Host)
                .ok_or_else(|| Fault::new("Missing received root MessagePort identity."))
        } else {
            self.copy_value(value)
        }
    }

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
        let value = self.with_intrinsic_realm(None, |runtime| runtime.rebuild_owned_clone_graph(graph, host))?;
        self.history_graph_cache = Some(CachedGraph { source: identity, value: value.clone() });
        Ok(value)
    }

    fn rebuild_owned_clone_graph(&mut self, graph: &StateGraph, host: &mut dyn Host) -> Result<Value, Fault> {
        self.work(graph.payload_bytes())?;
        self.prepare_history_graph_intrinsics(graph)?;
        self.clone_reconstruction_transaction(|runtime| {
            let result = runtime.deserialize_history_graph(graph, host);
            let keep = result.is_ok();
            (result, keep)
        })
    }

    #[cfg(test)]
    pub(crate) fn invoke_queued_message<H: Host>(
        &mut self, data: QueuedMessageData<'_>, host: &mut H,
        mut begin: impl FnMut(&mut H, &'static str, &Value) -> Result<usize, String>,
    ) -> Result<(), String> {
        self.invoke_queued_message_with_ports(data, &[], host, &mut false, |host, event, value, _| {
            begin(host, event, value)
        })
    }

    pub(crate) fn invoke_child_window_message<H: Host>(
        &mut self, window: u32, data: QueuedMessageData<'_>, ports: &[u32],
        host: &mut H, ports_observed: &mut bool,
        begin: impl FnMut(&mut H, &'static str, &Value, Option<usize>) -> Result<usize, String>,
    ) -> Result<(), String> {
        let realm = self.ensure_window_realm(window, host).map_err(Fault::display)?;
        self.with_intrinsic_realm(realm, |runtime| {
            runtime.invoke_queued_message_with_ports(data, ports, host, ports_observed, begin)
                .map_err(Fault::new)
        }).map_err(Fault::display)
    }

    pub(crate) fn invoke_queued_message_with_ports<H: Host>(
        &mut self, data: QueuedMessageData<'_>, ports: &[u32], host: &mut H, ports_observed: &mut bool,
        mut begin: impl FnMut(&mut H, &'static str, &Value, Option<usize>) -> Result<usize, String>,
    ) -> Result<(), String> {
        self.flush_native_microtask_cancellations(host);
        let mut admitted = false;
        let mut deliver = |runtime: &mut Self, host: &mut H, event, value: &Value| {
            let roots = runtime.root_marker();
            let mut observed = false;
            let result = (|| {
                runtime.push_transient_value(value)?;
                let array = if event == "message" && !ports.is_empty() {
                    Some(runtime.with_frozen_message_ports(ports, |runtime, id| {
                        runtime.push_transient_value(&Value::Object(id))?;
                        Ok(id)
                    })?)
                } else {
                    None
                };
                let token = begin(host, event, value, array).map_err(Fault::new)?;
                admitted = true;
                let result = runtime.dispatch_event_callbacks(token, host, None, Some((value, &mut observed)));
                if let Some(id) = array.filter(|_| observed) {
                    runtime.pin_exported_value(&Value::Object(id));
                    *ports_observed = true;
                }
                result
            })();
            runtime.restore_root_marker(roots);
            (result, observed)
        };
        let result = match data {
            QueuedMessageData::Primitive(value) => {
                self.clone_reconstruction_transaction(|runtime| deliver(runtime, host, "message", value))
            }
            QueuedMessageData::Port(index) => match ports.get(index) {
                Some(&wrapper) => self.clone_reconstruction_transaction(|runtime| {
                    deliver(runtime, host, "message", &Value::Host(wrapper))
                }),
                None => Err(Fault::new("Missing received root MessagePort identity.")),
            },
            QueuedMessageData::Graph(graph) => {
                match self.prepare_queued_clone_graph(graph, ports, host, |runtime, host, value| {
                    deliver(runtime, host, "message", value)
                }) {
                    Ok(sent) => Ok(sent),
                    Err(QueuedGraphFailure::Other(fault)) => Err(fault),
                    // No partially reconstructed object can escape in this event.
                    Err(QueuedGraphFailure::DecodeException) => deliver(self, host, "messageerror", &Value::Null).0,
                }
            }
        };
        if admitted {
            self.finish_invocation(result.map(Value::Bool), host).map(|_| ())
        } else {
            // The Page owns the checkpoint when no native dispatch started.
            result.map(|_| ()).map_err(|fault| fault.message)
        }
    }

    // A successful dispatch without listeners still rolls back its unexported graph.
    fn prepare_queued_clone_graph<T, H: Host>(
        &mut self, graph: &StateGraph, ports: &[u32], host: &mut H,
        dispatch: impl FnOnce(&mut Self, &mut H, &Value) -> (Result<T, Fault>, bool),
    ) -> Result<T, QueuedGraphFailure> {
        self.work(graph.payload_bytes()).map_err(QueuedGraphFailure::Other)?;
        self.prepare_history_graph_intrinsics(graph).map_err(QueuedGraphFailure::Other)?;
        self.clone_reconstruction_transaction(|runtime| {
            match runtime.deserialize_history_graph_with_transfers(graph, &[], ports, host) {
                Ok(value) => {
                    let (result, keep) = dispatch(runtime, host, &value);
                    (result.map_err(QueuedGraphFailure::Other), keep)
                }
                Err(fault) if fault.exception.is_some() => (Err(QueuedGraphFailure::DecodeException), false),
                Err(fault) => (Err(QueuedGraphFailure::Other(fault)), false),
            }
        })
    }

    fn clone_reconstruction_transaction<T, E>(
        &mut self, rebuild: impl FnOnce(&mut Self) -> (Result<T, E>, bool),
    ) -> Result<T, E> {
        let checkpoint = (
            self.objects.checkpoint(), self.properties, self.value_bytes,
            self.collection_entries, self.retained_regexp, self.retained_binary,
        );
        let (rebuilt, keep) = rebuild(self);
        if !keep {
            // The caller only rejects reconstruction before any author can observe the fresh graph.
            self.objects.roll_back(&checkpoint.0, &mut self.free_objects);
            self.properties = checkpoint.1;
            self.value_bytes = checkpoint.2;
            self.collection_entries = checkpoint.3;
            self.retained_regexp = checkpoint.4;
            self.retained_binary = checkpoint.5;
        }
        rebuilt
    }

    pub(crate) fn history_graph_event_state(&mut self, graph: &Arc<StateGraph>, host: &mut dyn Host) -> Result<Value, String> {
        self.history_graph_value(graph, host).map_err(Fault::display)
    }

    fn prepare_history_graph_intrinsics(&mut self, graph: &StateGraph) -> Result<(), Fault> {
        // Keep published lazy roots outside the unpublished object transaction.
        if graph.nodes.iter().any(|node| matches!(node.kind, StateNodeKind::ArrayBuffer(_))) {
            self.ensure_global_intrinsics("ArrayBuffer")?;
        }
        if graph.nodes.iter().any(|node| matches!(node.kind, StateNodeKind::DomException(_))) {
            self.ensure_global_intrinsics("DOMException")?;
        }
        if graph.nodes.iter().any(|node| matches!(node.kind, StateNodeKind::DomRect { .. })) {
            self.ensure_global_intrinsics("DOMRect")?;
        }
        if graph.nodes.iter().any(|node| matches!(node.kind, StateNodeKind::DomMatrix(_) | StateNodeKind::DomQuad(_))) {
            self.ensure_global_intrinsics("DOMMatrix")?;
        }
        if graph.nodes.iter().any(|node| matches!(node.kind, StateNodeKind::ImageData { .. })) {
            self.ensure_global_intrinsics("ImageData")?;
        }
        if graph.nodes.iter().any(|node| matches!(&node.kind, StateNodeKind::Blob(data) if data.file_name().is_some())) {
            self.ensure_global_intrinsics("File")?;
        } else if graph.nodes.iter().any(|node| matches!(node.kind, StateNodeKind::Blob(_))) {
            self.ensure_global_intrinsics("Blob")?;
        }
        Ok(())
    }

    fn charge_history_graph_heap(&mut self, bytes: usize) -> Result<(), Fault> {
        self.value_bytes = self.value_bytes.checked_add(bytes)
            .filter(|&total| total <= self.limits.heap.retained_values)
            .ok_or_else(|| Fault::new("Blob snapshot storage allowance exceeded."))?;
        Ok(())
    }

    fn charge_history_graph_scratch(&mut self, bytes: usize) -> Result<(), Fault> {
        let scratch = self.history_graph_scratch_bytes.checked_add(bytes)
            .filter(|&total| total <= self.limits.heap.retained_values)
            .ok_or_else(|| Fault::new("History serialization workspace allowance exceeded."))?;
        if self.history_graph_uses_heap {
            self.charge_history_graph_heap(bytes)?;
        }
        self.history_graph_scratch_bytes = scratch;
        Ok(())
    }

    fn release_history_graph_scratch(&mut self, bytes: usize) {
        self.history_graph_scratch_bytes -= bytes;
        if self.history_graph_uses_heap {
            self.value_bytes -= bytes;
        }
    }

    fn history_graph_slot(
        &mut self, encoder: &mut Serializer, id: usize, host: &mut dyn Host,
    ) -> Result<usize, Fault> {
        if let Some(&slot) = encoder.seen.get(&id) {
            return Ok(slot);
        }
        let object = self.object(id)?;
        if object.proxy.is_some() || object.arguments.is_some() || object.window_named_properties
            || object.url.is_some() || object.headers.is_some()
            || object.response.is_some()
            || object.form_data.is_some()
            || object.request.is_some()
            || object.fetch_body_stream.is_some()
            || object.writable_stream.is_some()
            || object.stream_strategy.is_some()
            || object.promise.is_some()
            || object.iterator.is_some() || object.generator.is_some()
            || object.text.is_some()
        {
            return Err(self.history_clone_error()?);
        }
        self.push_transient_value(&Value::Object(id))?;
        encoder.charge(size_of::<StateNode>())?;
        let kind = if let Some(matcher) = &self.object(id)?.regexp {
            // Copy the compiled matcher after admission. Author properties and
            // the mutable lastIndex are separate from its internal state.
            let bytes = size_of::<regexp::Regex>().saturating_add(matcher.retained_bytes);
            encoder.charge(bytes)?;
            self.charge_history_graph_scratch(bytes)?;
            self.work(bytes)?;
            let matcher = self.object(id)?.regexp.as_deref().expect("admitted History matcher");
            StateNodeKind::RegExp(Box::new(matcher.clone()))
        } else if self.object(id)?.dom_exception.is_some() {
            self.history_dom_exception_kind(encoder, id)?
        } else if let Some(rect) = self.object(id)?.rect {
            // Charge the boxed coordinate payload only to rectangle nodes.
            let bytes = size_of::<[f64; 4]>();
            encoder.charge(bytes)?;
            self.charge_history_graph_scratch(bytes)?;
            self.work(bytes)?;
            let (coordinates, mutable) = rect.snapshot();
            StateNodeKind::DomRect { coordinates: Box::new(coordinates), mutable, shape: rect.shape() }
        } else if let Some(geometry) = self.object(id)?.geometry.as_deref() {
            match *geometry {
                matrix_api::Geometry::Matrix(matrix) => {
                    let bytes = size_of::<Matrix>();
                    encoder.charge(bytes)?;
                    self.charge_history_graph_scratch(bytes)?;
                    self.work(bytes)?;
                    StateNodeKind::DomMatrix(Box::new(matrix.stored()))
                }
                matrix_api::Geometry::List(_) => return Err(self.history_clone_error()?),
                matrix_api::Geometry::Quad(points) => {
                    let mut slots = [0; 4];
                    for (slot, point) in slots.iter_mut().zip(points) { *slot = self.history_graph_slot(encoder, point, host)?; }
                    StateNodeKind::DomQuad(slots)
                }
            }
        } else if self.object(id)?.error_data {
            self.history_error_kind(encoder, id, host)?
        } else if self.object(id)?.binary.is_some() {
            self.history_binary_kind(encoder, id, host)?
        } else if self.object(id)?.blob.is_some() {
            if !self.history_graph_uses_heap {
                // Keep the snapshot and any subsequent scratch charged across
                // the rest of capture, including nested author getter calls.
                self.charge_history_graph_heap(self.history_graph_scratch_bytes)?;
                self.history_graph_uses_heap = true;
            }
            let room = self.limits.heap.retained_values.saturating_sub(self.value_bytes)
                .min(encoder.allowance - encoder.payload);
            let snapshot = self.copy_blob_snapshot(BlobSnapshotSource::Object(id), room)?;
            let bytes = snapshot.retained_bytes()?;
            encoder.charge(bytes)?;
            self.charge_history_graph_scratch(bytes)?;
            StateNodeKind::Blob(Box::new(snapshot))
        } else {
            let kind = self.history_node_kind(id)?;
            let payload = kind.payload_bytes();
            encoder.charge(payload)?;
            self.charge_history_graph_scratch(payload)?;
            kind
        };
        let (input, backing_bytes) = match &kind {
            StateNodeKind::Collection { .. } => {
                let values = self.history_collection_snapshot(id)?;
                let backing = values.capacity().saturating_mul(size_of::<Value>());
                (FrameInput::Collection(values.into_iter()), backing)
            }
            StateNodeKind::Error { .. } => (FrameInput::ErrorCause(true), 0),
            _ => {
                // Built-in slots do not include ordinary own properties.
                let keys = if matches!(kind, StateNodeKind::Ordinary | StateNodeKind::Array(_)) {
                    self.own_string_keys(id, true)?
                } else {
                    Vec::new()
                };
                let backing = keys.capacity().saturating_mul(size_of::<StringKey>());
                let bytes = keys.iter().fold(backing, |total, key| total.saturating_add(key.capacity_bytes()));
                self.charge_history_graph_scratch(bytes)?;
                (FrameInput::Properties(keys.into_iter()), backing)
            }
        };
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
        encoder.frames.push(SerializeFrame { object: id, slot, input, backing_bytes });
        Ok(slot)
    }

    fn history_node_kind(&mut self, id: usize) -> Result<StateNodeKind, Fault> {
        let object = self.object(id)?;
        if let Some(data) = &object.collection {
            return match data.kind {
                CollectionKind::Map => Ok(StateNodeKind::Collection { map: true, entries: Vec::new() }),
                CollectionKind::Set => Ok(StateNodeKind::Collection { map: false, entries: Vec::new() }),
                _ => Err(self.history_clone_error()?),
            };
        }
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

    fn history_own_data_value(&self, id: usize, name: &str) -> Result<Option<&Value>, Fault> {
        self.object(id)?.properties.get(name)
            .filter(|property| property.getter.is_none() && property.accessor.is_none())
            .map(|property| property.value.as_value()).transpose()
    }

    fn history_error_kind(
        &mut self, encoder: &mut Serializer, id: usize, host: &mut dyn Host,
    ) -> Result<StateNodeKind, Fault> {
        let name = match self.read_property(&Value::Object(id), "name", host)? {
            Value::String(name) => match name.as_str() {
                "EvalError" => "EvalError",
                "RangeError" => "RangeError",
                "ReferenceError" => "ReferenceError",
                "SyntaxError" => "SyntaxError",
                "TypeError" => "TypeError",
                "URIError" => "URIError",
                _ => "Error",
            },
            _ => "Error",
        };
        // Reading name can change message. Snapshot the current own data
        // descriptor without invoking a message accessor.
        self.materialize_native_property(id, "message")?;
        let Some(value) = self.history_own_data_value(id, "message")? else {
            return Ok(StateNodeKind::Error { name, message: None });
        };
        self.work_as(value.bytes(), WorkKind::ValueCopy)?;
        let value = self.history_own_data_value(id, "message")?.expect("admitted Error message").clone();
        let primitive = self.primitive_with_hint(value, true, host)?;
        let mut admitted = 0;
        let message = match primitive {
            Value::String(text) => StateText::String(text),
            Value::StringUnits(units) => StateText::StringUnits(units),
            Value::BigInt(decimal) => {
                // ToPrimitive can return a large retained decimal string.
                // Admit the new message copy before duplicating that buffer.
                admitted = decimal.len();
                encoder.charge(admitted)?;
                self.charge_history_graph_scratch(admitted)?;
                self.work_as(admitted, WorkKind::ValueCopy)?;
                StateText::String(decimal.to_string())
            }
            value => StateText::String(value.script_text()?),
        };
        let kind = StateNodeKind::Error { name, message: Some(message) };
        let remaining = kind.payload_bytes().saturating_sub(admitted);
        encoder.charge(remaining)?;
        self.charge_history_graph_scratch(remaining)?;
        Ok(kind)
    }

    fn history_dom_exception_kind(&mut self, encoder: &mut Serializer, id: usize) -> Result<StateNodeKind, Fault> {
        let data = self.object(id)?.dom_exception.as_ref().expect("known History DOMException");
        let bytes = size_of::<StateDomException>()
            .saturating_add(data.name.used_bytes())
            .saturating_add(data.message.used_bytes());
        encoder.charge(bytes)?;
        self.charge_history_graph_scratch(bytes)?;
        self.work(bytes)?;
        let data = self.object(id)?.dom_exception.as_ref().expect("admitted History DOMException");
        let kind = StateNodeKind::DomException(Box::new(StateDomException {
            name: data.name.try_clone().map_err(Fault::new)?,
            message: data.message.try_clone().map_err(Fault::new)?,
        }));
        let excess = kind.payload_bytes().saturating_sub(bytes);
        encoder.charge(excess)?;
        self.charge_history_graph_scratch(excess)?;
        Ok(kind)
    }

    fn history_binary_kind(
        &mut self, encoder: &mut Serializer, id: usize, host: &mut dyn Host,
    ) -> Result<StateNodeKind, Fault> {
        if let Some(&index) = encoder.transfers.buffers.get(&id) {
            return Ok(StateNodeKind::TransferredArrayBuffer(index));
        }
        match self.object(id)?.binary.as_ref().expect("known History binary object") {
            BinaryData::Buffer(Some(source)) => {
                let length = source.len();
                encoder.charge(length)?;
                self.charge_history_graph_scratch(length)?;
                self.work(length)?;
                let mut snapshot = Vec::new();
                snapshot.try_reserve_exact(length).map_err(|_| Fault::new("Could not reserve History ArrayBuffer bytes."))?;
                let excess = snapshot.capacity() - length;
                encoder.charge(excess)?;
                self.charge_history_graph_scratch(excess)?;
                snapshot.extend_from_slice(self.buffer_bytes(id)?);
                Ok(StateNodeKind::ArrayBuffer(snapshot))
            }
            BinaryData::Buffer(None) => Err(self.history_clone_error()?),
            BinaryData::Typed(view) => {
                let view = *view;
                if self.buffer_is_detached(view.buffer) {
                    return Err(self.history_clone_error()?);
                }
                let buffer = self.history_graph_slot(encoder, view.buffer, host)?;
                Ok(StateNodeKind::TypedArray { buffer, offset: view.offset, length: view.length, kind: view.kind })
            }
            BinaryData::View(view) => {
                let view = *view;
                if self.buffer_is_detached(view.buffer) {
                    return Err(self.history_clone_error()?);
                }
                let buffer = self.history_graph_slot(encoder, view.buffer, host)?;
                Ok(StateNodeKind::DataView { buffer, offset: view.offset, length: view.length })
            }
            BinaryData::ImageData(image) => {
                let image = *image;
                let view = self.history_graph_slot(encoder, image.view, host)?;
                Ok(StateNodeKind::ImageData { view, width: image.width, height: image.height })
            }
        }
    }

    fn history_collection_snapshot(&mut self, id: usize) -> Result<Vec<Value>, Fault> {
        let count = self.object(id)?.collection.as_ref().expect("known History collection").history_slot_count();
        let backing = count.saturating_mul(size_of::<Value>());
        self.work(backing)?;
        self.charge_history_graph_scratch(backing)?;
        let payload = self.object(id)?.collection.as_ref().expect("known History collection")
            .history_entry_values().fold(0usize, |bytes, value| bytes.saturating_add(value.bytes()));
        self.work(payload)?;
        self.charge_history_graph_scratch(payload)?;
        let mut values = Vec::new();
        values.try_reserve_exact(count).map_err(|_| Fault::new("Could not reserve history collection snapshot."))?;
        self.charge_history_graph_scratch(values.capacity().saturating_mul(size_of::<Value>()) - backing)?;
        values.extend(self.object(id)?.collection.as_ref().expect("known History collection").history_entry_values().cloned());
        // A getter reached through an earlier entry may delete later entries.
        // The snapshot owns their values and must keep their JS edges alive.
        for value in &values {
            self.push_transient_value(value)?;
        }
        Ok(values)
    }

    pub(super) fn serialize_history_graph(
        &mut self, root: usize, allowance: usize, host: &mut dyn Host,
    ) -> Result<Arc<StateGraph>, Fault> {
        self.serialize_graph_with_transfers(root, allowance, &TransferIndices::default(), host)
    }

    fn serialize_graph_with_transfers(
        &mut self, root: usize, allowance: usize, transfers: &TransferIndices, host: &mut dyn Host,
    ) -> Result<Arc<StateGraph>, Fault> {
        self.with_transfer_workspace(|runtime| runtime.capture_history_graph(root, allowance, transfers, host))
    }

    fn capture_history_graph(
        &mut self, root: usize, allowance: usize, transfers: &TransferIndices, host: &mut dyn Host,
    ) -> Result<Arc<StateGraph>, Fault> {
        let mut encoder = Serializer {
            nodes: Vec::new(),
            seen: HashMap::new(),
            transfers,
            frames: Vec::new(),
            payload: 0,
            allowance,
        };
        let graph_overhead = size_of::<StateGraph>() + 2 * size_of::<usize>();
        encoder.charge(graph_overhead)?;
        self.charge_history_graph_scratch(graph_overhead)?;
        let root = self.history_graph_slot(&mut encoder, root, host)?;
        while let Some(frame) = encoder.frames.last_mut() {
            self.step()?;
            let Some(item) = frame.input.next() else {
                self.release_history_graph_scratch(frame.backing_bytes);
                encoder.frames.pop();
                continue;
            };
            let object = frame.object;
            let slot = frame.slot;
            let (key, value) = match item {
                FrameItem::Property(key) => {
                    let properties = &self.object(object)?.properties;
                    // Earlier getter calls may have deleted this own key.
                    let own = match &key {
                        StringKey::Scalar(name) => properties.get(name),
                        StringKey::Units(units) => properties.get_units(units),
                    };
                    if own.is_none() {
                        self.release_history_graph_scratch(key.capacity_bytes());
                        continue;
                    }
                    encoder.charge(size_of::<(StateText, StateValue)>() + key.capacity_bytes())?;
                    let receiver = Value::Object(object);
                    let value = match &key {
                        StringKey::Scalar(name) => self.read_property(&receiver, name, host)?,
                        StringKey::Units(units) => self.read_units_property(&receiver, units, host)?,
                    };
                    let key = match key {
                        StringKey::Scalar(name) => StateText::String(name),
                        StringKey::Units(units) => StateText::StringUnits(units),
                    };
                    (key, value)
                }
                FrameItem::ErrorCause => {
                    // Use the own data descriptor without invoking an accessor.
                    // The Error is already in the identity map, so causes may form cycles.
                    let Some(value) = self.history_own_data_value(object, "cause")? else {
                        continue;
                    };
                    let bytes = value.bytes();
                    self.work_as(bytes, WorkKind::ValueCopy)?;
                    self.charge_history_graph_scratch(bytes)?;
                    let value = self.history_own_data_value(object, "cause")?
                        .expect("admitted Error cause").clone();
                    self.release_history_graph_scratch(bytes);
                    let key = String::from("cause");
                    encoder.charge(size_of::<(StateText, StateValue)>() + key.capacity())?;
                    self.charge_history_graph_scratch(key.capacity())?;
                    (StateText::String(key), value)
                }
                FrameItem::CollectionValue(value) => {
                    self.release_history_graph_scratch(value.bytes());
                    encoder.charge(size_of::<StateValue>())?;
                    let value = self.encode_history_value(&mut encoder, value, host)?;
                    let StateNodeKind::Collection { entries, .. } = &mut encoder.nodes[slot].kind else {
                        unreachable!("history collection frame without collection node");
                    };
                    let previous = entries.capacity();
                    entries.try_reserve(1).map_err(|_| Fault::new("Could not reserve history collection data."))?;
                    self.charge_history_graph_scratch((entries.capacity() - previous).saturating_mul(size_of::<StateValue>()))?;
                    entries.push(value);
                    continue;
                }
            };
            let value = self.encode_history_value(&mut encoder, value, host)?;
            let properties = &mut encoder.nodes[slot].properties;
            let previous_properties = properties.capacity();
            properties.try_reserve(1).map_err(|_| Fault::new("Could not reserve history graph properties."))?;
            self.charge_history_graph_scratch((properties.capacity() - previous_properties)
                .saturating_mul(size_of::<(StateText, StateValue)>()))?;
            properties.push((key, value));
        }
        let graph = StateGraph::from_nodes(encoder.nodes, root);
        if graph.payload_bytes() > allowance {
            return Err(Fault::new("Session history state storage allowance exceeded."));
        }
        Ok(Arc::new(graph))
    }

    fn encode_history_value(
        &mut self, encoder: &mut Serializer, value: Value, host: &mut dyn Host,
    ) -> Result<StateValue, Fault> {
        Ok(match value {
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
                let bytes = value.capacity().saturating_mul(size_of::<u16>());
                encoder.charge(bytes)?;
                self.charge_history_graph_scratch(bytes)?;
                StateValue::StringUnits(value)
            }
            Value::BigInt(value) => {
                encoder.charge(value.len())?;
                self.charge_history_graph_scratch(value.len())?;
                StateValue::BigInt(value)
            }
            Value::Object(id) => StateValue::Reference(self.history_graph_slot(encoder, id, host)?),
            Value::Host(wrapper) if encoder.transfers.ports.contains_key(&wrapper) => {
                StateValue::TransferredPort(encoder.transfers.ports[&wrapper])
            }
            Value::Symbol(_) | Value::Function(_) | Value::Host(_) => {
                return Err(self.history_clone_error()?);
            }
        })
    }

    pub(super) fn deserialize_history_graph(
        &mut self, graph: &StateGraph, host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        self.deserialize_history_graph_with_transfers(graph, &[], &[], host)
    }

    fn deserialize_history_graph_with_transfers(
        &mut self, graph: &StateGraph, buffers: &[usize], ports: &[u32], host: &mut dyn Host,
    ) -> Result<Value, Fault> {
        if !graph.nodes.iter().any(|node| matches!(node.kind, StateNodeKind::Blob(_))) {
            return self.hold_new_objects(|runtime| runtime.reconstruct_history_graph(graph, buffers, ports, host));
        }
        // All destination allocations share the budget with the input graph,
        // including later nodes and collection entries. Release before dispatch.
        let graph_bytes = graph.payload_bytes();
        self.charge_history_graph_heap(graph_bytes)?;
        let value = self.hold_new_objects(|runtime| runtime.reconstruct_history_graph(graph, buffers, ports, host));
        self.value_bytes -= graph_bytes;
        value
    }

    fn reconstruct_history_graph(
        &mut self, graph: &StateGraph, buffers: &[usize], ports: &[u32], host: &mut dyn Host,
    ) -> Result<Value, Fault> {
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
                StateNodeKind::RegExp(matcher) => {
                    self.retain_regexp(matcher.retained_bytes)?;
                    self.regexp_object(Rc::new((**matcher).clone()))?
                }
                StateNodeKind::Error { name, message } => {
                    let id = self.new_error_object(name, self.error_prototype(name))?;
                    if let Some(message) = message {
                        let value = match message {
                            StateText::String(text) => Value::String(text.clone()),
                            StateText::StringUnits(units) => Value::StringUnits(units.clone()),
                        };
                        self.store_property(id, "message".into(), value, Some((false, true, true)))?;
                    }
                    Value::Object(id)
                }
                StateNodeKind::ArrayBuffer(snapshot) => {
                    let id = self.new_buffer(snapshot.len())?;
                    self.buffer_bytes_mut(id)?.copy_from_slice(snapshot);
                    Value::Object(id)
                }
                StateNodeKind::Blob(snapshot) => self.restore_blob_snapshot(snapshot)?,
                StateNodeKind::TransferredArrayBuffer(index) => Value::Object(
                    *buffers.get(*index).ok_or_else(|| Fault::new("Missing received ArrayBuffer identity."))?,
                ),
                StateNodeKind::TypedArray { buffer, offset, length, kind } => {
                    let backing = *objects.get(*buffer).ok_or_else(|| Fault::new("Missing History array backing."))?;
                    Value::Object(self.new_typed_view(*kind, backing, *offset, *length)?)
                }
                StateNodeKind::DataView { buffer, offset, length } => {
                    let backing = *objects.get(*buffer).ok_or_else(|| Fault::new("Missing History DataView backing."))?;
                    Value::Object(self.new_data_view(backing, *offset, *length)?)
                }
                StateNodeKind::DomException(data) => self.restore_dom_exception(&data.name, &data.message)?,
                StateNodeKind::DomRect { coordinates, mutable, shape } => self.new_shape_value(**coordinates, *mutable, *shape)?,
                StateNodeKind::DomMatrix(matrix) => self.new_matrix_value(**matrix)?,
                StateNodeKind::DomQuad(slots) => {
                    let mut points = [0; 4];
                    for (point, slot) in points.iter_mut().zip(slots) {
                        *point = *objects.get(*slot).ok_or_else(|| Fault::new("Missing History DOMQuad point."))?;
                    }
                    self.new_geometry_value(matrix_api::Geometry::Quad(points))?
                }
                StateNodeKind::ImageData { view, width, height } => {
                    let data = *objects.get(*view).ok_or_else(|| Fault::new("Missing History ImageData view."))?;
                    self.image_data_record(*width, *height, data)?
                }
                StateNodeKind::Collection { map, .. } => self.construct_collection(
                    if *map { CollectionKind::Map } else { CollectionKind::Set }, &[], None, host,
                )?,
            };
            let Value::Object(id) = value else {
                return Err(Fault::new("History reconstruction did not produce an object."));
            };
            objects.push(id);
        }
        for (slot, node) in graph.nodes.iter().enumerate() {
            let id = objects[slot];
            let receiver = Value::Object(id);
            if let StateNodeKind::Collection { map, entries } = &node.kind {
                let mut entries = entries.iter();
                while let Some(key) = entries.next() {
                    self.step()?;
                    let key = decode_history_value(key, &objects, ports)?;
                    if *map {
                        let value = entries.next().ok_or_else(|| Fault::new("Stored History map has an incomplete entry."))?;
                        let value = decode_history_value(value, &objects, ports)?;
                        self.collection_put(id, CollectionKind::Map, &key, &value)?;
                    } else {
                        self.collection_put(id, CollectionKind::Set, &key, &Value::Undefined)?;
                    }
                }
            }
            for (key, value) in &node.properties {
                self.step()?;
                let value = decode_history_value(value, &objects, ports)?;
                if let (StateNodeKind::Error { .. }, StateText::String(name)) = (&node.kind, key) {
                    self.store_property(id, name.clone(), value, Some((false, true, true)))?;
                    continue;
                }
                let key = match key {
                    StateText::String(name) => PropertyKey::String(name.clone()),
                    StateText::StringUnits(units) => PropertyKey::StringUnits(units.clone()),
                };
                self.create_data_property(&receiver, key, value, host)?;
            }
        }
        objects.get(graph.root).copied().map(Value::Object)
            .ok_or_else(|| Fault::new("Stored history graph has no root."))
    }
}

fn decode_history_value(value: &StateValue, objects: &[usize], ports: &[u32]) -> Result<Value, Fault> {
    Ok(match value {
        StateValue::Null => Value::Null,
        StateValue::Undefined => Value::Undefined,
        StateValue::Bool(value) => Value::Bool(*value),
        StateValue::Number(value) => Value::Number(*value),
        StateValue::String(value) => Value::String(value.clone()),
        StateValue::StringUnits(value) => Value::StringUnits(value.clone()),
        StateValue::BigInt(value) => Value::BigInt(value.clone()),
        StateValue::TransferredPort(index) => Value::Host(*ports.get(*index)
            .ok_or_else(|| Fault::new("Missing received MessagePort identity."))?),
        StateValue::Reference(slot) => Value::Object(*objects.get(*slot)
            .ok_or_else(|| Fault::new("Invalid stored history graph reference."))?),
    })
}
