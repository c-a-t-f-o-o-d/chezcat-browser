//! The CSS object, a namespace with two functions for scripts that write or
//! choose style sheets.
//! https://drafts.csswg.org/cssom/#namespacedef-css
use super::engine_interface_tables::{Objects, Run};
use super::{Fault, Host, Runtime, Value};
use crate::interface_description::{Argument, Exposure, Interface, LiveProperties, Member, Parent, Place, Signature, Type};

const fn text(name: &'static str) -> Argument { Argument::new(name, Type::DomString).converts_itself() }

pub(super) static NAMESPACE: Interface<Objects> = Interface {
    name: "CSS",
    parent: Parent::Namespace,
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |_, _| false,
    constructor: None,
    mixins: &[],
    members: &[
        Member::operation("escape", &[Signature::new(&[text("ident")], Type::DomString)], Run::Static(|runtime, args, host| {
            let name = argument(runtime, args, "escape", host)?;
            // Nothing takes more than the four characters of an escaped number.
            runtime.work(name.len().saturating_mul(4))?;
            let written = crate::css::syntax::written_name(&name).into_owned();
            runtime.checked_value(Value::String(written))
        })).at(Place::Constructor),
        Member::operation("supports", &[
            Signature::new(&[text("property"), text("value")], Type::Boolean),
            Signature::new(&[text("conditionText")], Type::Boolean),
        ], Run::Static(|runtime, args, host| {
            let first = argument(runtime, args, "supports", host)?;
            let second = match args.get(1) {
                Some(value) => Some(runtime.headers_hold(first.capacity(), |runtime| {
                    let value = runtime.copy_value(value)?;
                    runtime.fetch_usv(value, host)
                })?),
                None => None,
            };
            let answer = host.css_supports(&first, second.as_deref());
            runtime.native_result(answer, host).map(Value::Bool)
        })).at(Place::Constructor),
    ],
    live: LiveProperties::NONE,
};

/// The first argument as text. A half of a character becomes the sign for an
/// unknown one, as in the text of a style sheet.
fn argument(runtime: &mut Runtime, args: &[Value], name: &str, host: &mut dyn Host) -> Result<String, Fault> {
    let value = args.first().ok_or_else(|| Fault::exception("TypeError", format!("CSS.{name} requires an argument.")))?;
    let value = runtime.copy_value(value)?;
    runtime.fetch_usv(value, host)
}

#[cfg(test)]
#[path = "css_object_api_tests.rs"]
mod tests;
