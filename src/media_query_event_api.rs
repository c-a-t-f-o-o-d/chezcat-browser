//! The constructor of MediaQueryListEvent. The events are native objects,
//! which have their fields from the description over handles.
//! https://drafts.csswg.org/cssom-view/#mediaquerylistevent
use super::engine_interface_tables::{Objects, Run};
use super::{Fault, Host, Ordinary, Runtime, Value};
use crate::interface_description::{Argument, DefaultValue, Dictionary, Exposure, Field, Interface, LiveProperties, Parent, Signature, Type};

const NAME: &str = "MediaQueryListEvent";

static INIT: Dictionary = Dictionary {
    name: "MediaQueryListEventInit",
    parent: None,
    fields: &[Field::or("bubbles", Type::Boolean, DefaultValue::Boolean(false)), Field::or("cancelable", Type::Boolean, DefaultValue::Boolean(false)),
        Field::or("composed", Type::Boolean, DefaultValue::Boolean(false)), Field::or("matches", Type::Boolean, DefaultValue::Boolean(false)),
        Field::or("media", Type::DomString, DefaultValue::Text(""))],
};

pub(super) static INTERFACE: Interface<Objects> = Interface {
    name: NAME,
    parent: Parent::Named("Event"),
    exposed: Exposure::WINDOW,
    secure_context: false,
    is: |_, _| false,
    constructor: Some((&[Signature::new(&[
        Argument::new("type", Type::DomString).converts_itself(),
        Argument::or("eventInitDict", Type::Dictionary(&INIT), DefaultValue::EmptyDictionary).converts_itself(),
    ], Type::Undefined)], Run::Constructor(|runtime, args, _, host| runtime.construct_media_query_event(args, host)))),
    mixins: &[],
    members: &[],
    live: LiveProperties::NONE,
};

impl Runtime {
    pub(crate) fn define_media_query_event_interface(&mut self, window: u32) -> Result<(), String> {
        let marker = self.inhibit_transient_collection();
        let result = (|| {
            let parent = *self.native_constructor_prototypes.get(&(window, "Event")).ok_or_else(|| Fault::new("The Event interface is missing."))?;
            let Value::Function(parent_constructor) = *self.objects[parent].properties["constructor"].value.as_value()? else {
                return Err(Fault::new("Invalid Event constructor."));
            };
            let prototype = self.new_object(None)?;
            self.objects[prototype].prototype = Some(Ordinary::Object(parent));
            let constructor = self.install_described_interface(NAME, prototype)?;
            self.objects[self.function_properties[constructor]].prototype = Some(Ordinary::Function(parent_constructor));
            self.define_described_members(prototype, window, NAME)?;
            self.native_constructor_prototypes.insert((window, NAME), prototype);
            self.global_attributes.insert(NAME.into(), (false, true, true));
            Ok(())
        })();
        self.restore_transient_marker(marker);
        result.map_err(Fault::display)
    }

    fn construct_media_query_event(&mut self, args: &[Value], host: &mut dyn Host) -> Result<Value, Fault> {
        let Some(name) = args.first() else { return Err(Fault::exception("TypeError", "MediaQueryListEvent requires a type.")) };
        let name = self.copy_value(name)?;
        let name = self.message_event_string(name, false, host)?;
        let (mut flags, mut media) = ([false; 4], Value::String(String::new()));
        match args.get(1) {
            None | Some(Value::Undefined | Value::Null) => {}
            Some(Value::Object(_) | Value::Function(_) | Value::Host(_)) => {
                for (flag, field) in flags.iter_mut().zip(["bubbles", "cancelable", "composed", "matches"]) { *flag = self.read_property(&args[1], field, host)?.truthy(); }
                let given = self.read_property(&args[1], "media", host)?;
                if !matches!(given, Value::Undefined) { media = self.message_event_string(given, false, host)?; }
            }
            Some(_) => return Err(Fault::exception("TypeError", "MediaQueryListEventInit requires an object dictionary.")),
        }
        host.make_media_query_event(name, flags, media).map(Value::Host).map_err(Fault::new)
    }
}
