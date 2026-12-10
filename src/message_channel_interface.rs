//! Native entry points for document-owned HTML channel messaging.

pub(crate) const CHANNEL: &str = "MessageChannel";
pub(crate) const BROADCAST: &str = "BroadcastChannel";
pub(crate) const BROADCAST_NAME: &str = "\0BroadcastChannel.get.name";
pub(crate) const BROADCAST_POST: &str = "\0BroadcastChannel.postMessage";
pub(crate) const BROADCAST_CLOSE: &str = "\0BroadcastChannel.close";
pub(crate) const BROADCAST_MESSAGE: &str = "\0BroadcastChannel.get.onmessage";
pub(crate) const BROADCAST_SET_MESSAGE: &str = "\0BroadcastChannel.set.onmessage";
pub(crate) const BROADCAST_ERROR: &str = "\0BroadcastChannel.get.onmessageerror";
pub(crate) const BROADCAST_SET_ERROR: &str = "\0BroadcastChannel.set.onmessageerror";
pub(crate) const PORT: &str = "MessagePort";
pub(crate) const EVENT: &str = "MessageEvent";
pub(crate) const PORT1: &str = "\0MessageChannel.get.port1";
pub(crate) const PORT2: &str = "\0MessageChannel.get.port2";
pub(crate) const POST: &str = "\0MessagePort.postMessage";
pub(crate) const START: &str = "\0MessagePort.start";
pub(crate) const CLOSE: &str = "\0MessagePort.close";
pub(crate) const MESSAGE: &str = "\0MessagePort.get.onmessage";
pub(crate) const SET_MESSAGE: &str = "\0MessagePort.set.onmessage";
pub(crate) const MESSAGE_ERROR: &str = "\0MessagePort.get.onmessageerror";
pub(crate) const SET_MESSAGE_ERROR: &str = "\0MessagePort.set.onmessageerror";
pub(crate) const DATA: &str = "\0MessageEvent.get.data";
pub(crate) const ORIGIN: &str = "\0MessageEvent.get.origin";
pub(crate) const SOURCE: &str = "\0MessageEvent.get.source";
pub(crate) const PORTS: &str = "\0MessageEvent.get.ports";
pub(crate) const INIT: &str = "\0MessageEvent.initMessageEvent";
pub(crate) const LAST_ID: &str = "\0MessageEvent.get.lastEventId";

pub(crate) fn operation(method: &str) -> bool {
    matches!(method, CHANNEL | PORT | EVENT | PORT1 | PORT2 | POST | START | CLOSE
        | MESSAGE | SET_MESSAGE | MESSAGE_ERROR | SET_MESSAGE_ERROR | DATA | ORIGIN | SOURCE | LAST_ID | PORTS | INIT
        | BROADCAST | BROADCAST_NAME | BROADCAST_POST | BROADCAST_CLOSE | BROADCAST_MESSAGE
        | BROADCAST_SET_MESSAGE | BROADCAST_ERROR | BROADCAST_SET_ERROR)
}
