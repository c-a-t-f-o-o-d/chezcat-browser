//! Bounded DER identifier, length, and content framing (X.690, 8.1 and 10.1).
//! Callers apply the ASN.1 schema to the returned tag and value.

use std::cmp::Ordering;

pub(crate) mod base64url {
    include!("crypto_base64url.rs");
}

pub(crate) mod keyformat {
    include!("crypto_keyformat.rs");
}

pub const MAX_VALUE_BYTES: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TagClass {
    Universal,
    Application,
    ContextSpecific,
    Private,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Tag {
    pub class: TagClass,
    pub constructed: bool,
    pub number: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Tlv<'a> {
    pub tag: Tag,
    pub value: &'a [u8],
    pub full: &'a [u8],
}

fn valid_tag(tag: Tag) -> Result<(), String> {
    if tag.class == TagClass::Universal && tag.number == 0 {
        return Err("DER end-of-contents tag is forbidden.".into());
    }
    Ok(())
}

pub fn decode_prefix(input: &[u8]) -> Result<Tlv<'_>, String> {
    let first = *input.first().ok_or("Truncated DER identifier.")?;
    let class = match first >> 6 {
        0 => TagClass::Universal,
        1 => TagClass::Application,
        2 => TagClass::ContextSpecific,
        _ => TagClass::Private,
    };
    let constructed = first & 0x20 != 0;
    let mut cursor = 1usize;
    let mut number = u32::from(first & 0x1f);
    if number == 0x1f {
        number = 0;
        let mut groups = 0;
        loop {
            let byte = *input.get(cursor).ok_or("Truncated DER high-tag identifier.")?;
            cursor += 1;
            groups += 1;
            if groups > 5 || (groups == 1 && byte & 0x7f == 0) {
                return Err("Non-minimal or oversized DER high-tag identifier.".into());
            }
            number = number
                .checked_mul(128)
                .and_then(|value| value.checked_add(u32::from(byte & 0x7f)))
                .ok_or("DER tag number overflow.")?;
            if byte & 0x80 == 0 {
                break;
            }
        }
        if number < 31 {
            return Err("Non-minimal DER high-tag identifier.".into());
        }
    }
    let tag = Tag { class, constructed, number };
    valid_tag(tag)?;

    let first_length = *input.get(cursor).ok_or("Truncated DER length.")?;
    cursor += 1;
    let length = if first_length < 0x80 {
        usize::from(first_length)
    } else {
        let count = usize::from(first_length & 0x7f);
        if count == 0 || count > 3 {
            return Err("Indefinite or oversized DER length.".into());
        }
        let encoded = input.get(cursor..cursor + count).ok_or("Truncated DER length.")?;
        if encoded[0] == 0 {
            return Err("DER length has a redundant leading zero.".into());
        }
        cursor += count;
        let length = encoded.iter().fold(0usize, |value, byte| (value << 8) | usize::from(*byte));
        if length < 128 {
            return Err("DER length uses a non-minimal long form.".into());
        }
        length
    };
    if length > MAX_VALUE_BYTES {
        return Err("DER value exceeds the finite size limit.".into());
    }
    let end = cursor.checked_add(length).ok_or("DER length overflow.")?;
    let value = input.get(cursor..end).ok_or("Truncated DER value.")?;
    Ok(Tlv { tag, value, full: &input[..end] })
}

pub fn decode_exact(input: &[u8]) -> Result<Tlv<'_>, String> {
    let parsed = decode_prefix(input)?;
    if parsed.full.len() != input.len() {
        return Err("Trailing data after DER value.".into());
    }
    Ok(parsed)
}

pub fn encode(tag: Tag, value: &[u8]) -> Result<Vec<u8>, String> {
    valid_tag(tag)?;
    if value.len() > MAX_VALUE_BYTES {
        return Err("DER value exceeds the finite size limit.".into());
    }
    let class = match tag.class {
        TagClass::Universal => 0,
        TagClass::Application => 0x40,
        TagClass::ContextSpecific => 0x80,
        TagClass::Private => 0xc0,
    };
    let form = if tag.constructed { 0x20 } else { 0 };
    let mut header = Vec::with_capacity(10);
    if tag.number < 31 {
        header.push(class | form | tag.number as u8);
    } else {
        header.push(class | form | 0x1f);
        let mut groups = [0u8; 5];
        let mut number = tag.number;
        let mut count = 0;
        loop {
            groups[4 - count] = (number & 0x7f) as u8;
            count += 1;
            number >>= 7;
            if number == 0 { break; }
        }
        for (index, byte) in groups[5 - count..].iter().enumerate() {
            header.push(*byte | if index + 1 == count { 0 } else { 0x80 });
        }
    }
    if value.len() < 128 {
        header.push(value.len() as u8);
    } else {
        let bytes = value.len().to_be_bytes();
        let first = bytes.iter().position(|byte| *byte != 0).unwrap();
        let count = bytes.len() - first;
        header.push(0x80 | count as u8);
        header.extend_from_slice(&bytes[first..]);
    }
    let mut output = Vec::new();
    output.try_reserve_exact(header.len() + value.len()).map_err(|_| "DER allocation failed.")?;
    output.extend_from_slice(&header);
    output.extend_from_slice(value);
    Ok(output)
}

const BOOLEAN_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 1 };

/// Read a canonical DER BOOLEAN after the enclosing schema has selected this field.
pub fn boolean_value(tlv: Tlv<'_>) -> Result<bool, String> {
    if tlv.tag != BOOLEAN_TAG {
        return Err("Expected primitive universal DER BOOLEAN.".into());
    }
    match tlv.value {
        [0] => Ok(false),
        [0xff] => Ok(true),
        _ => Err("Invalid canonical DER BOOLEAN contents.".into()),
    }
}

pub fn decode_boolean(input: &[u8]) -> Result<bool, String> {
    boolean_value(decode_exact(input)?)
}

pub fn encode_boolean(value: bool) -> Result<Vec<u8>, String> {
    encode(BOOLEAN_TAG, &[if value { 0xff } else { 0 }])
}

fn tagged_form(tagged: Tag, base: Tag, explicit: bool) -> Result<(), String> {
    valid_tag(tagged)?;
    valid_tag(base)?;
    if tagged.class == TagClass::Universal
        || tagged.constructed != (explicit || base.constructed)
    {
        return Err("Wrong DER tagged value class or constructed form.".into());
    }
    Ok(())
}

/// EXPLICIT tagging encloses one complete, schema-checked base encoding.
pub fn decode_explicit<'a>(input: &'a [u8], tagged: Tag, base: Tag,
    validate: for<'b> fn(Tlv<'b>) -> Result<(), String>) -> Result<Tlv<'a>, String>
{
    tagged_form(tagged, base, true)?;
    let outer = decode_exact(input)?;
    if outer.tag != tagged {
        return Err("Wrong DER explicit tag.".into());
    }
    let inner = decode_exact(outer.value)?;
    if inner.tag != base {
        return Err("Wrong DER explicit base type.".into());
    }
    validate(inner)?;
    Ok(inner)
}

pub fn encode_explicit(tagged: Tag, base: Tag,
    validate: for<'a> fn(Tlv<'a>) -> Result<(), String>, value: &[u8])
    -> Result<Vec<u8>, String>
{
    tagged_form(tagged, base, true)?;
    let inner = decode_exact(value)?;
    if inner.tag != base {
        return Err("Wrong DER explicit base type.".into());
    }
    validate(inner)?;
    encode(tagged, value)
}

/// IMPLICIT tagging replaces the identifier, retaining the base value and form.
/// Return a canonical complete base frame so the selected schema can read it.
pub fn decode_implicit(input: &[u8], tagged: Tag, base: Tag,
    validate: for<'a> fn(Tlv<'a>) -> Result<(), String>) -> Result<Vec<u8>, String>
{
    tagged_form(tagged, base, false)?;
    let outer = decode_exact(input)?;
    if outer.tag != tagged {
        return Err("Wrong DER implicit tag.".into());
    }
    let restored = encode(base, outer.value)?;
    validate(decode_exact(&restored)?)?;
    Ok(restored)
}

pub fn encode_implicit(tagged: Tag, base: Tag,
    validate: for<'a> fn(Tlv<'a>) -> Result<(), String>, value: &[u8])
    -> Result<Vec<u8>, String>
{
    tagged_form(tagged, base, false)?;
    let inner = decode_exact(value)?;
    if inner.tag != base {
        return Err("Wrong DER implicit base type.".into());
    }
    validate(inner)?;
    encode(tagged, inner.value)
}

pub const MAX_CHOICE_ALTERNATIVES: usize = 64;

/// A CHOICE schema admits only these exact selected tags and validators.
/// An open type or unknown algorithm identifier is not an alternative.
#[derive(Clone, Copy)]
pub struct ChoiceAlternative {
    pub tag: Tag,
    pub validate: for<'a> fn(Tlv<'a>) -> Result<(), String>,
}

fn check_choice_schema(alternatives: &[ChoiceAlternative]) -> Result<(), String> {
    if alternatives.is_empty() || alternatives.len() > MAX_CHOICE_ALTERNATIVES {
        return Err("DER CHOICE has no alternatives or exceeds the finite schema limit.".into());
    }
    for (index, alternative) in alternatives.iter().enumerate() {
        valid_tag(alternative.tag)?;
        if alternatives[..index].iter().any(|other| other.tag == alternative.tag) {
            return Err("Ambiguous DER CHOICE alternative tag.".into());
        }
    }
    Ok(())
}

/// CHOICE has no universal wrapper: its complete encoding is that of the
/// selected declared alternative. Return its schema index and complete frame.
pub fn decode_choice<'a>(input: &'a [u8], alternatives: &[ChoiceAlternative])
    -> Result<(usize, Tlv<'a>), String>
{
    check_choice_schema(alternatives)?;
    let selected = decode_exact(input)?;
    let index = alternatives.iter().position(|item| item.tag == selected.tag)
        .ok_or("Unknown DER CHOICE alternative tag or form.")?;
    (alternatives[index].validate)(selected)?;
    Ok((index, selected))
}

/// Validate and copy exactly the selected alternative's complete canonical
/// encoding. Explicit tagging, when declared, uses the shared tagged codec.
pub fn encode_choice(alternatives: &[ChoiceAlternative], index: usize, value: &[u8])
    -> Result<Vec<u8>, String>
{
    check_choice_schema(alternatives)?;
    let alternative = alternatives.get(index).ok_or("Unknown DER CHOICE alternative index.")?;
    let selected = decode_exact(value)?;
    if selected.tag != alternative.tag {
        return Err("Wrong DER CHOICE selected alternative tag or form.".into());
    }
    (alternative.validate)(selected)?;
    let mut output = Vec::new();
    output.try_reserve_exact(value.len()).map_err(|_| "DER CHOICE allocation failed.")?;
    output.extend_from_slice(value);
    Ok(output)
}

/// The governing ASN.1 schema selects an actual type before an open value is
/// read. Its validator must check that type's complete canonical DER value.
/// The tag alone does not identify an open type: distinct schema selections
/// may have the same tag and different content constraints.
#[derive(Clone, Copy)]
pub struct OpenValueSchema {
    pub tag: Tag,
    pub validate: for<'a> fn(Tlv<'a>) -> Result<(), String>,
}

/// Read one complete open value as the selected actual type, with no invented
/// universal wrapper. The caller chooses the schema from its governing table.
pub fn decode_open_value<'a>(input: &'a [u8], selected: OpenValueSchema)
    -> Result<Tlv<'a>, String>
{
    valid_tag(selected.tag)?;
    let actual = decode_exact(input)?;
    if actual.tag != selected.tag {
        return Err("Wrong selected DER open-value type or form.".into());
    }
    (selected.validate)(actual)?;
    Ok(actual)
}

/// Validate and copy the complete encoding of the selected actual type.
/// Encoding preserves its identifier, length and content octets exactly.
pub fn encode_open_value(selected: OpenValueSchema, value: &[u8])
    -> Result<Vec<u8>, String>
{
    decode_open_value(value, selected)?;
    let mut output = Vec::new();
    output.try_reserve_exact(value.len()).map_err(|_| "DER open-value allocation failed.")?;
    output.extend_from_slice(value);
    Ok(output)
}

const INSTANCE_OF_TAG: Tag = Tag { class: TagClass::Universal, constructed: true, number: 8 };
const INSTANCE_VALUE_TAG: Tag = Tag { class: TagClass::ContextSpecific, constructed: true, number: 0 };
pub const MAX_INSTANCE_BINDINGS: usize = 256;
pub const MAX_INSTANCE_CONSTRAINT_SETS: usize = 128;

/// One resolved TYPE-IDENTIFIER object. `oid_der` is the object's complete
/// canonical OBJECT IDENTIFIER encoding; `value_schema` validates its &Type.
/// The caller freezes this descriptor for the duration of one operation.
#[derive(Clone, Copy)]
pub struct InstanceBinding<'a> {
    pub oid_der: &'a [u8],
    pub value_schema: OpenValueSchema,
}

/// An already instantiated TYPE-IDENTIFIER object set. A caller with no table
/// constraint may pass a binding for the actual object with `constrained=false`.
/// This codec neither discovers nor admits a consuming ASN.1 schema.
pub struct InstanceOfSchema<'a> {
    pub bindings: &'a [InstanceBinding<'a>],
    pub constrained: bool,
    pub extensible: bool,
}

#[derive(Debug, Eq, PartialEq)]
pub enum InstanceOfError {
    Malformed(String),
    Constraint,
    UnresolvedBinding,
    InvalidDescriptor(String),
    Resource(String),
}

fn instance_error(message: String) -> InstanceOfError {
    if message.contains("limit") || message.contains("allocation") || message.contains("overflow") {
        InstanceOfError::Resource(message)
    } else {
        InstanceOfError::Malformed(message)
    }
}

fn instance_binding<'a>(schema: &'a InstanceOfSchema<'a>, oid: &[u8])
    -> Result<Option<OpenValueSchema>, InstanceOfError>
{
    if schema.bindings.len() > MAX_INSTANCE_BINDINGS || schema.extensible && !schema.constrained {
        return Err(InstanceOfError::InvalidDescriptor("Invalid INSTANCE OF object set.".into()));
    }
    let mut selected = None;
    for (index, binding) in schema.bindings.iter().enumerate() {
        decode_oid(binding.oid_der).map_err(InstanceOfError::InvalidDescriptor)?;
        if schema.bindings[..index].iter().any(|prior| prior.oid_der == binding.oid_der) {
            return Err(InstanceOfError::InvalidDescriptor("Duplicate TYPE-IDENTIFIER UNIQUE id.".into()));
        }
        if binding.oid_der == oid {
            selected = Some(binding.value_schema);
        }
    }
    Ok(selected)
}

/// Read the exact universal 8 envelope, then apply the selected object's
/// value type. An unknown id in an extensible set is an unresolved binding,
/// even when its enclosed value is syntactically well framed.
pub fn decode_instance_of<'a>(input: &'a [u8], schema: &InstanceOfSchema<'_>)
    -> Result<(&'a [u8], Tlv<'a>), InstanceOfError>
{
    let outer = decode_exact(input).map_err(instance_error)?;
    if outer.tag != INSTANCE_OF_TAG {
        return Err(InstanceOfError::Malformed("Expected constructed universal DER INSTANCE OF.".into()));
    }
    let identifier = decode_prefix(outer.value).map_err(instance_error)?;
    oid_value(identifier).map_err(instance_error)?;
    let remainder = outer.value.get(identifier.full.len()..)
        .ok_or_else(|| InstanceOfError::Malformed("INSTANCE OF OID boundary is invalid.".into()))?;
    let wrapped = decode_exact(remainder).map_err(instance_error)?;
    if wrapped.tag != INSTANCE_VALUE_TAG {
        return Err(InstanceOfError::Malformed("INSTANCE OF value requires explicit context 0.".into()));
    }
    let child = decode_exact(wrapped.value).map_err(instance_error)?;
    let selected = instance_binding(schema, identifier.full)?;
    let selected = match selected {
        Some(value) => value,
        None if schema.constrained && !schema.extensible => return Err(InstanceOfError::Constraint),
        None => return Err(InstanceOfError::UnresolvedBinding),
    };
    let value = decode_open_value(child.full, selected).map_err(instance_error)?;
    Ok((identifier.full, value))
}

/// Encode only a resolved object/value pair from the frozen descriptor.
pub fn encode_instance_of(oid_der: &[u8], value: &[u8], schema: &InstanceOfSchema<'_>)
    -> Result<Vec<u8>, InstanceOfError>
{
    decode_oid(oid_der).map_err(instance_error)?;
    let selected = match instance_binding(schema, oid_der)? {
        Some(value) => value,
        None if schema.constrained && !schema.extensible => return Err(InstanceOfError::Constraint),
        None => return Err(InstanceOfError::UnresolvedBinding),
    };
    let actual = encode_open_value(selected, value).map_err(instance_error)?;
    let explicit = encode(INSTANCE_VALUE_TAG, &actual).map_err(instance_error)?;
    let size = oid_der.len().checked_add(explicit.len())
        .ok_or_else(|| InstanceOfError::Resource("INSTANCE OF length overflow.".into()))?;
    if size > MAX_VALUE_BYTES {
        return Err(InstanceOfError::Resource("INSTANCE OF exceeds the finite size limit.".into()));
    }
    let mut contents = Vec::new();
    contents.try_reserve_exact(size).map_err(|_| InstanceOfError::Resource("INSTANCE OF allocation failed.".into()))?;
    contents.extend_from_slice(oid_der);
    contents.extend_from_slice(&explicit);
    encode(INSTANCE_OF_TAG, &contents).map_err(instance_error)
}

/// Apply every already-instantiated simple table constraint to the same
/// declared TYPE-IDENTIFIER object. An extensible table may omit that object;
/// the separate actual binding still has to validate its whole typed value.
fn instance_constraints(
    oid_der: &[u8], value: Tlv<'_>, actual: &InstanceBinding<'_>,
    constraints: &[InstanceOfSchema<'_>],
) -> Result<(), InstanceOfError> {
    if constraints.len() > MAX_INSTANCE_CONSTRAINT_SETS {
        return Err(InstanceOfError::InvalidDescriptor("Too many INSTANCE OF table constraints.".into()));
    }
    for constraint in constraints {
        if !constraint.constrained {
            return Err(InstanceOfError::InvalidDescriptor("INSTANCE OF table constraint is not marked constrained.".into()));
        }
        match instance_binding(constraint, oid_der)? {
            Some(selected) => {
                if selected.tag != actual.value_schema.tag {
                    return Err(InstanceOfError::InvalidDescriptor("Conflicting TYPE-IDENTIFIER object type.".into()));
                }
                decode_open_value(value.full, selected).map_err(|_| InstanceOfError::Constraint)?;
            }
            None if !constraint.extensible => return Err(InstanceOfError::Constraint),
            None => {}
        }
    }
    Ok(())
}

/// Decode a candidate INSTANCE OF with a declared actual object and all its
/// applicable table constraints. This does not choose the consuming schema.
pub fn decode_instance_of_with_constraints<'a>(
    input: &'a [u8], actual: &InstanceBinding<'_>,
    constraints: &[InstanceOfSchema<'_>],
) -> Result<(&'a [u8], Tlv<'a>), InstanceOfError> {
    let objects = [*actual];
    let schema = InstanceOfSchema { bindings: &objects, constrained: false, extensible: false };
    let (oid_der, value) = decode_instance_of(input, &schema)?;
    instance_constraints(oid_der, value, actual, constraints)?;
    Ok((oid_der, value))
}

/// Encode only a complete actual value that satisfies every applicable table.
pub fn encode_instance_of_with_constraints(
    oid_der: &[u8], value: &[u8], actual: &InstanceBinding<'_>,
    constraints: &[InstanceOfSchema<'_>],
) -> Result<Vec<u8>, InstanceOfError> {
    let objects = [*actual];
    let schema = InstanceOfSchema { bindings: &objects, constrained: false, extensible: false };
    let encoded = encode_instance_of(oid_der, value, &schema)?;
    decode_instance_of_with_constraints(&encoded, actual, constraints)?;
    Ok(encoded)
}

const EMBEDDED_PDV_TAG: Tag = Tag { class: TagClass::Universal, constructed: true, number: 11 };
const EMBEDDED_IDENTIFICATION_TAG: Tag = Tag { class: TagClass::ContextSpecific, constructed: true, number: 0 };
const EMBEDDED_DATA_TAG: Tag = Tag { class: TagClass::ContextSpecific, constructed: false, number: 2 };
pub const MAX_EMBEDDED_BINDINGS: usize = 256;

fn embedded_tag(number: u32, constructed: bool) -> Tag {
    Tag { class: TagClass::ContextSpecific, constructed, number }
}

/// The six X.680 identification alternatives retain their distinct syntax
/// meaning. INTEGER fields are canonical signed contents; OIDs are numeric
/// arcs, not names to resolve by network or platform lookup.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EmbeddedIdentification {
    Syntaxes { abstract_oid: Vec<Vec<u8>>, transfer_oid: Vec<Vec<u8>> },
    Syntax(Vec<Vec<u8>>),
    PresentationContextId(Vec<u8>),
    ContextNegotiation { context_id: Vec<u8>, transfer_oid: Vec<Vec<u8>> },
    TransferSyntax(Vec<Vec<u8>>),
    Fixed,
}

#[derive(Debug, Eq, PartialEq)]
pub enum EmbeddedPdvError {
    Malformed(String),
    Constraint,
    UnresolvedBinding,
    InvalidDescriptor(String),
    Payload(String),
    Resource(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EmbeddedPayloadStatus {
    Valid,
    ApplicationHandledInvalid,
}

pub struct EmbeddedPdvValue<'a> {
    pub identification: EmbeddedIdentification,
    pub data_value: &'a [u8],
    pub payload_status: EmbeddedPayloadStatus,
}

/// A caller supplies one immutable operation snapshot. Context IDs are the
/// canonical INTEGER contents from the defined or proposed OSI context set.
pub struct EmbeddedOsiContext<'a> {
    pub negotiating: bool,
    pub defined: &'a [&'a [u8]],
    pub proposed: &'a [&'a [u8]],
}

/// The admitted syntax descriptor supplies both the selected abstract type
/// and transfer syntax, plus a validator for precisely that combination.
/// `handles_invalid_encodings` is X.681 Annex B's selected property when
/// applicable; None means its status remains unresolved.
pub struct EmbeddedPdvBinding<'a> {
    pub identification: EmbeddedIdentification,
    pub type_identity: &'a str,
    pub transfer_identity: &'a str,
    pub validate_payload: fn(&[u8]) -> Result<(), String>,
    pub handles_invalid_encodings: Option<bool>,
    pub application_handler: bool,
}

pub struct EmbeddedPdvSchema<'a> {
    pub bindings: &'a [EmbeddedPdvBinding<'a>],
    pub osi: Option<EmbeddedOsiContext<'a>>,
}

/// Candidate constraints from one admitted operation. An empty allowed list
/// excludes every identification; None leaves the alternative unconstrained.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EmbeddedIdentificationKind {
    Syntaxes, Syntax, PresentationContextId, ContextNegotiation, TransferSyntax, Fixed,
}

impl EmbeddedIdentification {
    fn kind(&self) -> EmbeddedIdentificationKind {
        match self {
            Self::Syntaxes { .. } => EmbeddedIdentificationKind::Syntaxes,
            Self::Syntax(_) => EmbeddedIdentificationKind::Syntax,
            Self::PresentationContextId(_) => EmbeddedIdentificationKind::PresentationContextId,
            Self::ContextNegotiation { .. } => EmbeddedIdentificationKind::ContextNegotiation,
            Self::TransferSyntax(_) => EmbeddedIdentificationKind::TransferSyntax,
            Self::Fixed => EmbeddedIdentificationKind::Fixed,
        }
    }
}

/// A proposed context pairs its canonical INTEGER contents with the explicit
/// transfer OID. The caller freezes this snapshot for one operation.
pub struct EmbeddedProposedContext<'a> {
    pub context_id: &'a [u8],
    pub transfer_oid: &'a [Vec<u8>],
}

pub struct EmbeddedPdvConstraints<'a> {
    pub allowed_modes: Option<&'a [EmbeddedIdentificationKind]>,
    pub proposed: Option<&'a [EmbeddedProposedContext<'a>]>,
}

fn embedded_candidate_constraints(identification: &EmbeddedIdentification,
    constraints: &EmbeddedPdvConstraints<'_>) -> Result<(), EmbeddedPdvError>
{
    if let Some(modes) = constraints.allowed_modes {
        if modes.len() > 6 {
            return Err(EmbeddedPdvError::InvalidDescriptor("Too many EMBEDDED PDV alternative constraints.".into()));
        }
        if !modes.contains(&identification.kind()) {
            return Err(EmbeddedPdvError::Constraint);
        }
    }
    if let EmbeddedIdentification::ContextNegotiation { context_id, transfer_oid } = identification {
        let proposed = constraints.proposed.ok_or(EmbeddedPdvError::UnresolvedBinding)?;
        if proposed.len() > MAX_EMBEDDED_BINDINGS {
            return Err(EmbeddedPdvError::Resource("EMBEDDED PDV proposed context limit exceeded.".into()));
        }
        let mut matched = false;
        for (index, entry) in proposed.iter().enumerate() {
            validate_integer_contents(entry.context_id).map_err(EmbeddedPdvError::InvalidDescriptor)?;
            encode_oid(entry.transfer_oid).map_err(EmbeddedPdvError::InvalidDescriptor)?;
            if proposed[..index].iter().any(|prior| prior.context_id == entry.context_id) {
                return Err(EmbeddedPdvError::InvalidDescriptor("Duplicate proposed OSI context identifier.".into()));
            }
            if entry.context_id == context_id.as_slice() && entry.transfer_oid == transfer_oid.as_slice() {
                matched = true;
            }
        }
        if !matched { return Err(EmbeddedPdvError::Constraint); }
    }
    Ok(())
}

fn embedded_error(message: String) -> EmbeddedPdvError {
    if message.contains("limit") || message.contains("allocation") || message.contains("overflow") {
        EmbeddedPdvError::Resource(message)
    } else {
        EmbeddedPdvError::Malformed(message)
    }
}

fn embedded_oid(input: &[u8], tag: Tag) -> Result<Vec<Vec<u8>>, String> {
    let restored = decode_implicit(input, tag, OID_TAG, |tlv| oid_value(tlv).map(|_| ()))?;
    decode_oid(&restored)
}

fn embedded_integer(input: &[u8], tag: Tag) -> Result<Vec<u8>, String> {
    let restored = decode_implicit(input, tag, INTEGER_TAG, |tlv| integer_value(tlv).map(|_| ()))?;
    Ok(decode_integer(&restored)?.to_vec())
}

fn embedded_pair(input: &[u8], number: u32, first_oid: bool)
    -> Result<(Vec<u8>, Vec<u8>), String>
{
    let fields = decode_exact(input)?;
    if fields.tag != embedded_tag(number, true) {
        return Err("Wrong EMBEDDED PDV constructed identification alternative.".into());
    }
    let first = decode_prefix(fields.value)?;
    let second = decode_exact(&fields.value[first.full.len()..])?;
    if first.tag != embedded_tag(0, false) || second.tag != embedded_tag(1, false) {
        return Err("Wrong EMBEDDED PDV identification component tags or order.".into());
    }
    let left = if first_oid {
        decode_implicit(first.full, first.tag, OID_TAG, |tlv| oid_value(tlv).map(|_| ()))?
    } else {
        decode_implicit(first.full, first.tag, INTEGER_TAG, |tlv| integer_value(tlv).map(|_| ()))?
    };
    let right = decode_implicit(second.full, second.tag, OID_TAG, |tlv| oid_value(tlv).map(|_| ()))?;
    Ok((left, right))
}

fn decode_embedded_identification(input: &[u8]) -> Result<EmbeddedIdentification, String> {
    let selected = decode_exact(input)?;
    match selected.tag {
        tag if tag == embedded_tag(0, true) => {
            let (abstract_der, transfer_der) = embedded_pair(input, 0, true)?;
            Ok(EmbeddedIdentification::Syntaxes {
                abstract_oid: decode_oid(&abstract_der)?, transfer_oid: decode_oid(&transfer_der)?,
            })
        }
        tag if tag == embedded_tag(1, false) =>
            Ok(EmbeddedIdentification::Syntax(embedded_oid(input, tag)?)),
        tag if tag == embedded_tag(2, false) =>
            Ok(EmbeddedIdentification::PresentationContextId(embedded_integer(input, tag)?)),
        tag if tag == embedded_tag(3, true) => {
            let (context_der, transfer_der) = embedded_pair(input, 3, false)?;
            Ok(EmbeddedIdentification::ContextNegotiation {
                context_id: decode_integer(&context_der)?.to_vec(),
                transfer_oid: decode_oid(&transfer_der)?,
            })
        }
        tag if tag == embedded_tag(4, false) =>
            Ok(EmbeddedIdentification::TransferSyntax(embedded_oid(input, tag)?)),
        tag if tag == embedded_tag(5, false) => {
            decode_implicit(input, tag, NULL_TAG, |tlv| null_value(tlv))?;
            Ok(EmbeddedIdentification::Fixed)
        }
        _ => Err("Unknown EMBEDDED PDV identification tag or form.".into()),
    }
}

fn encode_embedded_identification(identification: &EmbeddedIdentification) -> Result<Vec<u8>, String> {
    match identification {
        EmbeddedIdentification::Syntaxes { abstract_oid, transfer_oid } => {
            let left = encode_implicit(embedded_tag(0, false), OID_TAG,
                |tlv| oid_value(tlv).map(|_| ()), &encode_oid(abstract_oid)?)?;
            let right = encode_implicit(embedded_tag(1, false), OID_TAG,
                |tlv| oid_value(tlv).map(|_| ()), &encode_oid(transfer_oid)?)?;
            let mut fields = left;
            fields.extend_from_slice(&right);
            encode(embedded_tag(0, true), &fields)
        }
        EmbeddedIdentification::Syntax(oid) => encode_implicit(embedded_tag(1, false), OID_TAG,
            |tlv| oid_value(tlv).map(|_| ()), &encode_oid(oid)?),
        EmbeddedIdentification::PresentationContextId(id) => encode_implicit(
            embedded_tag(2, false), INTEGER_TAG, |tlv| integer_value(tlv).map(|_| ()),
            &encode_integer(id)?),
        EmbeddedIdentification::ContextNegotiation { context_id, transfer_oid } => {
            let left = encode_implicit(embedded_tag(0, false), INTEGER_TAG,
                |tlv| integer_value(tlv).map(|_| ()), &encode_integer(context_id)?)?;
            let right = encode_implicit(embedded_tag(1, false), OID_TAG,
                |tlv| oid_value(tlv).map(|_| ()), &encode_oid(transfer_oid)?)?;
            let mut fields = left;
            fields.extend_from_slice(&right);
            encode(embedded_tag(3, true), &fields)
        }
        EmbeddedIdentification::TransferSyntax(oid) => encode_implicit(embedded_tag(4, false), OID_TAG,
            |tlv| oid_value(tlv).map(|_| ()), &encode_oid(oid)?),
        EmbeddedIdentification::Fixed => encode_implicit(embedded_tag(5, false), NULL_TAG,
            |tlv| null_value(tlv), &encode_null()?),
    }
}

fn embedded_context(identification: &EmbeddedIdentification, schema: &EmbeddedPdvSchema<'_>)
    -> Result<(), EmbeddedPdvError>
{
    match identification {
        EmbeddedIdentification::PresentationContextId(id) |
        EmbeddedIdentification::ContextNegotiation { context_id: id, .. } => {
            let context = schema.osi.as_ref().ok_or(EmbeddedPdvError::UnresolvedBinding)?;
            let negotiating = matches!(identification, EmbeddedIdentification::ContextNegotiation { .. });
            if context.negotiating != negotiating {
                return Err(EmbeddedPdvError::Constraint);
            }
            let ids = if negotiating { context.proposed } else { context.defined };
            for candidate in ids {
                validate_integer_contents(candidate).map_err(EmbeddedPdvError::InvalidDescriptor)?;
            }
            if !ids.contains(&id.as_slice()) {
                return Err(EmbeddedPdvError::Constraint);
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn embedded_binding<'a>(identification: &EmbeddedIdentification,
    schema: &'a EmbeddedPdvSchema<'a>) -> Result<&'a EmbeddedPdvBinding<'a>, EmbeddedPdvError>
{
    if schema.bindings.len() > MAX_EMBEDDED_BINDINGS {
        return Err(EmbeddedPdvError::Resource("EMBEDDED PDV binding limit exceeded.".into()));
    }
    embedded_context(identification, schema)?;
    let mut selected = None;
    for (index, binding) in schema.bindings.iter().enumerate() {
        encode_embedded_identification(&binding.identification).map_err(EmbeddedPdvError::InvalidDescriptor)?;
        if binding.type_identity.is_empty() || binding.transfer_identity.is_empty() {
            return Err(EmbeddedPdvError::InvalidDescriptor("Missing selected type or transfer syntax.".into()));
        }
        if schema.bindings[..index].iter().any(|prior| prior.identification == binding.identification) {
            return Err(EmbeddedPdvError::InvalidDescriptor("Duplicate EMBEDDED PDV syntax binding.".into()));
        }
        if binding.identification == *identification { selected = Some(binding); }
    }
    selected.ok_or(EmbeddedPdvError::UnresolvedBinding)
}

/// Decode the DER envelope without assuming that its data octets are DER.
/// A selected application handler receives the original bounded octets and an
/// invalid-encoding indication, never a falsely validated abstract value.
pub fn decode_embedded_pdv<'a>(input: &'a [u8], schema: &EmbeddedPdvSchema<'_>)
    -> Result<EmbeddedPdvValue<'a>, EmbeddedPdvError>
{
    decode_embedded_pdv_impl(input, schema, None)
}

pub fn decode_embedded_pdv_with_constraints<'a>(input: &'a [u8], schema: &EmbeddedPdvSchema<'_>,
    constraints: &EmbeddedPdvConstraints<'_>) -> Result<EmbeddedPdvValue<'a>, EmbeddedPdvError>
{
    decode_embedded_pdv_impl(input, schema, Some(constraints))
}

fn decode_embedded_pdv_impl<'a>(input: &'a [u8], schema: &EmbeddedPdvSchema<'_>,
    constraints: Option<&EmbeddedPdvConstraints<'_>>) -> Result<EmbeddedPdvValue<'a>, EmbeddedPdvError>
{
    let outer = decode_exact(input).map_err(embedded_error)?;
    if outer.tag != EMBEDDED_PDV_TAG {
        return Err(EmbeddedPdvError::Malformed("Expected constructed universal DER EMBEDDED PDV.".into()));
    }
    let wrapped = decode_prefix(outer.value).map_err(embedded_error)?;
    if wrapped.tag != EMBEDDED_IDENTIFICATION_TAG {
        return Err(EmbeddedPdvError::Malformed("EMBEDDED PDV requires explicit identification.".into()));
    }
    let identification = decode_embedded_identification(wrapped.value).map_err(embedded_error)?;
    let data = decode_exact(&outer.value[wrapped.full.len()..]).map_err(embedded_error)?;
    if data.tag != EMBEDDED_DATA_TAG {
        return Err(EmbeddedPdvError::Malformed("EMBEDDED PDV requires primitive context 2 data.".into()));
    }
    let binding = embedded_binding(&identification, schema)?;
    if let Some(constraints) = constraints {
        embedded_candidate_constraints(&identification, constraints)?;
    }
    let property = binding.handles_invalid_encodings.ok_or(EmbeddedPdvError::UnresolvedBinding)?;
    let payload_status = match (binding.validate_payload)(data.value) {
        Ok(()) => EmbeddedPayloadStatus::Valid,
        Err(_) if property && binding.application_handler => EmbeddedPayloadStatus::ApplicationHandledInvalid,
        Err(_) if property => return Err(EmbeddedPdvError::UnresolvedBinding),
        Err(error) => return Err(EmbeddedPdvError::Payload(error)),
    };
    Ok(EmbeddedPdvValue { identification, data_value: data.value, payload_status })
}

pub fn encode_embedded_pdv(identification: &EmbeddedIdentification, data_value: &[u8],
    schema: &EmbeddedPdvSchema<'_>) -> Result<Vec<u8>, EmbeddedPdvError>
{
    encode_embedded_pdv_impl(identification, data_value, schema, None)
}

pub fn encode_embedded_pdv_with_constraints(identification: &EmbeddedIdentification,
    data_value: &[u8], schema: &EmbeddedPdvSchema<'_>, constraints: &EmbeddedPdvConstraints<'_>)
    -> Result<Vec<u8>, EmbeddedPdvError>
{
    encode_embedded_pdv_impl(identification, data_value, schema, Some(constraints))
}

fn encode_embedded_pdv_impl(identification: &EmbeddedIdentification, data_value: &[u8],
    schema: &EmbeddedPdvSchema<'_>, constraints: Option<&EmbeddedPdvConstraints<'_>>)
    -> Result<Vec<u8>, EmbeddedPdvError>
{
    let binding = embedded_binding(identification, schema)?;
    if let Some(constraints) = constraints {
        embedded_candidate_constraints(identification, constraints)?;
    }
    binding.handles_invalid_encodings.ok_or(EmbeddedPdvError::UnresolvedBinding)?;
    (binding.validate_payload)(data_value).map_err(EmbeddedPdvError::Payload)?;
    let choice = encode_embedded_identification(identification).map_err(embedded_error)?;
    let wrapped = encode(EMBEDDED_IDENTIFICATION_TAG, &choice).map_err(embedded_error)?;
    let data = encode(EMBEDDED_DATA_TAG, data_value).map_err(embedded_error)?;
    let size = wrapped.len().checked_add(data.len())
        .ok_or_else(|| EmbeddedPdvError::Resource("EMBEDDED PDV length overflow.".into()))?;
    if size > MAX_VALUE_BYTES {
        return Err(EmbeddedPdvError::Resource("EMBEDDED PDV exceeds the finite size limit.".into()));
    }
    let mut contents = Vec::new();
    contents.try_reserve_exact(size).map_err(|_| EmbeddedPdvError::Resource("EMBEDDED PDV allocation failed.".into()))?;
    contents.extend_from_slice(&wrapped);
    contents.extend_from_slice(&data);
    encode(EMBEDDED_PDV_TAG, &contents).map_err(embedded_error)
}

const CHARACTER_STRING_TAG: Tag = Tag { class: TagClass::Universal, constructed: true, number: 29 };

/// These are CHARACTER STRING identification modes, not EMBEDDED PDV values.
/// The modes share X.680's tagged field grammar; their character semantics
/// require a separately admitted character syntax and transfer syntax.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CharacterStringIdentificationKind {
    Syntaxes, Syntax, PresentationContextId, ContextNegotiation, TransferSyntax, Fixed,
}

/// A checked DER envelope is not an admitted character value. The exact
/// identification bytes and payload remain borrowed for a future syntax
/// binding; no UTF-8, normalization or character count is inferred here.
#[derive(Debug, Eq, PartialEq)]
pub struct CharacterStringCandidate<'a> {
    pub identification_kind: CharacterStringIdentificationKind,
    pub identification_der: &'a [u8],
    pub string_value: &'a [u8],
}

#[derive(Debug, Eq, PartialEq)]
pub enum CharacterStringError { Malformed(String), Resource(String) }

fn character_string_error(message: String) -> CharacterStringError {
    if message.contains("limit") || message.contains("allocation") || message.contains("overflow") {
        CharacterStringError::Resource(message)
    } else {
        CharacterStringError::Malformed(message)
    }
}

pub fn decode_character_string_candidate(input: &[u8])
    -> Result<CharacterStringCandidate<'_>, CharacterStringError>
{
    let outer = decode_exact(input).map_err(character_string_error)?;
    if outer.tag != CHARACTER_STRING_TAG {
        return Err(CharacterStringError::Malformed("Expected constructed universal CHARACTER STRING.".into()));
    }
    let wrapped = decode_prefix(outer.value).map_err(character_string_error)?;
    if wrapped.tag != EMBEDDED_IDENTIFICATION_TAG {
        return Err(CharacterStringError::Malformed("CHARACTER STRING requires explicit identification.".into()));
    }
    let identified = decode_embedded_identification(wrapped.value).map_err(character_string_error)?;
    let kind = match identified {
        EmbeddedIdentification::Syntaxes { .. } => CharacterStringIdentificationKind::Syntaxes,
        EmbeddedIdentification::Syntax(_) => CharacterStringIdentificationKind::Syntax,
        EmbeddedIdentification::PresentationContextId(_) => CharacterStringIdentificationKind::PresentationContextId,
        EmbeddedIdentification::ContextNegotiation { .. } => CharacterStringIdentificationKind::ContextNegotiation,
        EmbeddedIdentification::TransferSyntax(_) => CharacterStringIdentificationKind::TransferSyntax,
        EmbeddedIdentification::Fixed => CharacterStringIdentificationKind::Fixed,
    };
    // The descriptor slot is constrained ABSENT. Its absence does not
    // renumber string-value: the latter remains primitive context tag 2.
    let value = decode_exact(&outer.value[wrapped.full.len()..]).map_err(character_string_error)?;
    if value.tag != EMBEDDED_DATA_TAG {
        return Err(CharacterStringError::Malformed("CHARACTER STRING requires primitive context 2 string-value.".into()));
    }
    Ok(CharacterStringCandidate {
        identification_kind: kind, identification_der: wrapped.value, string_value: value.value,
    })
}

const EXTERNAL_TAG: Tag = Tag { class: TagClass::Universal, constructed: true, number: 8 };
const EXTERNAL_SINGLE_TAG: Tag = Tag { class: TagClass::ContextSpecific, constructed: true, number: 0 };
const EXTERNAL_OCTETS_TAG: Tag = Tag { class: TagClass::ContextSpecific, constructed: false, number: 1 };
const EXTERNAL_BITS_TAG: Tag = Tag { class: TagClass::ContextSpecific, constructed: false, number: 2 };
pub const MAX_EXTERNAL_BINDINGS: usize = 256;

/// X.690's historical EXTERNAL wire form admits only these three ways of
/// identifying the abstract and transfer syntax. This is separate from the
/// associated value notation and from INSTANCE OF's use of universal tag 8.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExternalIdentification {
    Syntax(Vec<Vec<u8>>),
    PresentationContextId(Vec<u8>),
    ContextNegotiation { context_id: Vec<u8>, transfer_oid: Vec<Vec<u8>> },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExternalForm { SingleAsn1, OctetAligned, ArbitraryBits }

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExternalPayloadStatus { Valid, ApplicationHandledInvalid }

#[derive(Debug, Eq, PartialEq)]
pub enum ExternalError {
    Malformed(String),
    Constraint,
    UnresolvedBinding,
    InvalidDescriptor(String),
    Payload(String),
    Resource(String),
}

pub struct ExternalValue<'a> {
    pub identification: ExternalIdentification,
    pub descriptor: Option<ObjectDescriptor>,
    pub form: ExternalForm,
    /// Complete inner TLV for SingleAsn1; transfer octets otherwise.
    pub payload: &'a [u8],
    pub unused_bits: u8,
    pub payload_status: ExternalPayloadStatus,
}

pub struct ExternalOsiContext<'a> {
    pub negotiating: bool,
    pub defined: &'a [&'a [u8]],
    pub proposed: &'a [&'a [u8]],
}

/// One immutable operation binding selects both the transfer syntax and one
/// admitted wire form. An actual consumer must admit the form selection;
/// the codec does not invent a universal priority among X.690 8.18's options.
pub struct ExternalBinding<'a> {
    pub identification: ExternalIdentification,
    pub type_identity: &'a str,
    pub transfer_identity: &'a str,
    pub form: ExternalForm,
    pub selected_type: Option<OpenValueSchema>,
    pub validate_transfer: fn(&[u8], u8) -> Result<(), String>,
    pub handles_invalid_encodings: Option<bool>,
    pub application_handler: bool,
}

pub struct ExternalSchema<'a> {
    pub bindings: &'a [ExternalBinding<'a>],
    pub osi: Option<ExternalOsiContext<'a>>,
    /// The caller's admitted ExternalType use-site comment permits a value
    /// descriptor. A missing admission never gains permission from the wire.
    pub descriptor_allowed: bool,
}

/// A frozen proposed OSI context pairs its canonical INTEGER contents with
/// the explicit transfer OID carried as EXTERNAL's direct reference.
pub struct ExternalProposedContext<'a> {
    pub context_id: &'a [u8],
    pub transfer_oid: &'a [Vec<u8>],
}

pub struct ExternalCandidateConstraints<'a> {
    pub proposed: Option<&'a [ExternalProposedContext<'a>]>,
}

fn external_candidate_context(identification: &ExternalIdentification,
    constraints: &ExternalCandidateConstraints<'_>) -> Result<(), ExternalError>
{
    if let ExternalIdentification::ContextNegotiation { context_id, transfer_oid } = identification {
        let proposed = constraints.proposed.ok_or(ExternalError::UnresolvedBinding)?;
        if proposed.len() > MAX_EXTERNAL_BINDINGS {
            return Err(ExternalError::Resource("EXTERNAL proposed context limit exceeded.".into()));
        }
        let mut matched = false;
        for (index, entry) in proposed.iter().enumerate() {
            validate_integer_contents(entry.context_id).map_err(ExternalError::InvalidDescriptor)?;
            encode_oid(entry.transfer_oid).map_err(ExternalError::InvalidDescriptor)?;
            if proposed[..index].iter().any(|prior| prior.context_id == entry.context_id) {
                return Err(ExternalError::InvalidDescriptor("Duplicate proposed EXTERNAL context identifier.".into()));
            }
            if entry.context_id == context_id.as_slice() && entry.transfer_oid == transfer_oid.as_slice() {
                matched = true;
            }
        }
        if !matched { return Err(ExternalError::Constraint); }
    }
    Ok(())
}

fn external_error(message: String) -> ExternalError {
    if message.contains("limit") || message.contains("allocation") || message.contains("overflow") {
        ExternalError::Resource(message)
    } else {
        ExternalError::Malformed(message)
    }
}

fn external_context(identification: &ExternalIdentification, schema: &ExternalSchema<'_>)
    -> Result<(), ExternalError>
{
    let (id, negotiating) = match identification {
        ExternalIdentification::Syntax(_) => return Ok(()),
        ExternalIdentification::PresentationContextId(id) => (id, false),
        ExternalIdentification::ContextNegotiation { context_id, .. } => (context_id, true),
    };
    let context = schema.osi.as_ref().ok_or(ExternalError::UnresolvedBinding)?;
    if context.negotiating != negotiating { return Err(ExternalError::Constraint); }
    let ids = if negotiating { context.proposed } else { context.defined };
    for candidate in ids {
        validate_integer_contents(candidate).map_err(ExternalError::InvalidDescriptor)?;
    }
    if !ids.contains(&id.as_slice()) { return Err(ExternalError::Constraint); }
    Ok(())
}

fn external_binding<'a>(identification: &ExternalIdentification, schema: &'a ExternalSchema<'a>)
    -> Result<&'a ExternalBinding<'a>, ExternalError>
{
    if schema.bindings.len() > MAX_EXTERNAL_BINDINGS {
        return Err(ExternalError::Resource("EXTERNAL binding limit exceeded.".into()));
    }
    external_context(identification, schema)?;
    let mut selected = None;
    for (index, binding) in schema.bindings.iter().enumerate() {
        match &binding.identification {
            ExternalIdentification::Syntax(oid) => { encode_oid(oid).map_err(ExternalError::InvalidDescriptor)?; }
            ExternalIdentification::PresentationContextId(id) => { validate_integer_contents(id).map_err(ExternalError::InvalidDescriptor)?; }
            ExternalIdentification::ContextNegotiation { context_id, transfer_oid } => {
                validate_integer_contents(context_id).map_err(ExternalError::InvalidDescriptor)?;
                encode_oid(transfer_oid).map_err(ExternalError::InvalidDescriptor)?;
            }
        }
        if binding.type_identity.is_empty() || binding.transfer_identity.is_empty() {
            return Err(ExternalError::InvalidDescriptor("Missing EXTERNAL type or transfer syntax.".into()));
        }
        if schema.bindings[..index].iter().any(|prior| prior.identification == binding.identification) {
            return Err(ExternalError::InvalidDescriptor("Duplicate EXTERNAL identification binding.".into()));
        }
        if binding.identification == *identification { selected = Some(binding); }
    }
    selected.ok_or(ExternalError::UnresolvedBinding)
}

fn external_payload(payload: &[u8], unused_bits: u8, binding: &ExternalBinding<'_>)
    -> Result<ExternalPayloadStatus, ExternalError>
{
    let property = binding.handles_invalid_encodings.ok_or(ExternalError::UnresolvedBinding)?;
    let outcome = if binding.form == ExternalForm::SingleAsn1 {
        if unused_bits != 0 { return Err(ExternalError::Constraint); }
        let selected = binding.selected_type.ok_or(ExternalError::UnresolvedBinding)?;
        decode_open_value(payload, selected)
            .and_then(|_| (binding.validate_transfer)(payload, 0))
    } else {
        (binding.validate_transfer)(payload, unused_bits)
    };
    match outcome {
        Ok(()) => Ok(ExternalPayloadStatus::Valid),
        Err(_) if property && binding.application_handler => Ok(ExternalPayloadStatus::ApplicationHandledInvalid),
        Err(_) if property => Err(ExternalError::UnresolvedBinding),
        Err(error) => Err(ExternalError::Payload(error)),
    }
}

/// Read the historical EXTERNAL sequence, keeping the selected transfer bytes
/// and explicit invalid-payload outcome separate from a validated abstract value.
pub fn decode_external<'a>(input: &'a [u8], schema: &ExternalSchema<'_>)
    -> Result<ExternalValue<'a>, ExternalError>
{
    decode_external_impl(input, schema, None)
}

pub fn decode_external_with_constraints<'a>(input: &'a [u8], schema: &ExternalSchema<'_>,
    constraints: &ExternalCandidateConstraints<'_>) -> Result<ExternalValue<'a>, ExternalError>
{
    decode_external_impl(input, schema, Some(constraints))
}

fn decode_external_impl<'a>(input: &'a [u8], schema: &ExternalSchema<'_>,
    constraints: Option<&ExternalCandidateConstraints<'_>>) -> Result<ExternalValue<'a>, ExternalError>
{
    let outer = decode_exact(input).map_err(external_error)?;
    if outer.tag != EXTERNAL_TAG {
        return Err(ExternalError::Malformed("Expected constructed universal DER EXTERNAL.".into()));
    }
    let mut fields = Vec::new();
    fields.try_reserve_exact(4).map_err(|_| ExternalError::Resource("EXTERNAL field allocation failed.".into()))?;
    let mut rest = outer.value;
    while !rest.is_empty() {
        if fields.len() == 4 { return Err(ExternalError::Malformed("Extra EXTERNAL field.".into())); }
        let field = decode_prefix(rest).map_err(external_error)?;
        rest = &rest[field.full.len()..];
        fields.push(field);
    }
    let mut index = 0;
    let direct = if fields.get(index).is_some_and(|field| field.tag == OID_TAG) {
        let value = decode_oid(fields[index].full).map_err(external_error)?;
        index += 1;
        Some(value)
    } else { None };
    let indirect = if fields.get(index).is_some_and(|field| field.tag == INTEGER_TAG) {
        let value = decode_integer(fields[index].full).map_err(external_error)?.to_vec();
        index += 1;
        Some(value)
    } else { None };
    let descriptor = if fields.get(index).is_some_and(|field| field.tag == OBJECT_DESCRIPTOR_TAG) {
        if !schema.descriptor_allowed { return Err(ExternalError::Constraint); }
        let value = object_descriptor_value(fields[index])
            .map_err(|error| ExternalError::InvalidDescriptor(format!("{error:?}")))?;
        index += 1;
        Some(value)
    } else { None };
    if index + 1 != fields.len() {
        return Err(ExternalError::Malformed("EXTERNAL requires one final encoding choice.".into()));
    }
    let identification = match (direct, indirect) {
        (Some(oid), None) => ExternalIdentification::Syntax(oid),
        (None, Some(id)) => ExternalIdentification::PresentationContextId(id),
        (Some(transfer_oid), Some(context_id)) =>
            ExternalIdentification::ContextNegotiation { context_id, transfer_oid },
        (None, None) => return Err(ExternalError::Malformed("EXTERNAL has no permitted identification.".into())),
    };
    let choice = fields[index];
    let (form, payload, unused_bits) = match choice.tag {
        EXTERNAL_SINGLE_TAG => (ExternalForm::SingleAsn1, choice.value, 0),
        EXTERNAL_OCTETS_TAG => (ExternalForm::OctetAligned, choice.value, 0),
        EXTERNAL_BITS_TAG => {
            let (bits, unused) = bit_string_contents(choice.value).map_err(external_error)?;
            (ExternalForm::ArbitraryBits, bits, unused)
        }
        _ => return Err(ExternalError::Malformed("Wrong EXTERNAL encoding choice tag or form.".into())),
    };
    let binding = external_binding(&identification, schema)?;
    if let Some(constraints) = constraints {
        external_candidate_context(&identification, constraints)?;
    }
    if form != binding.form { return Err(ExternalError::Constraint); }
    let payload_status = external_payload(payload, unused_bits, binding)?;
    Ok(ExternalValue { identification, descriptor, form, payload, unused_bits, payload_status })
}

pub fn encode_external(value: &ExternalValue<'_>, schema: &ExternalSchema<'_>)
    -> Result<Vec<u8>, ExternalError>
{
    encode_external_impl(value, schema, None)
}

pub fn encode_external_with_constraints(value: &ExternalValue<'_>, schema: &ExternalSchema<'_>,
    constraints: &ExternalCandidateConstraints<'_>) -> Result<Vec<u8>, ExternalError>
{
    encode_external_impl(value, schema, Some(constraints))
}

fn encode_external_impl(value: &ExternalValue<'_>, schema: &ExternalSchema<'_>,
    constraints: Option<&ExternalCandidateConstraints<'_>>) -> Result<Vec<u8>, ExternalError>
{
    if value.payload.len() > MAX_VALUE_BYTES {
        return Err(ExternalError::Resource("EXTERNAL payload size limit exceeded.".into()));
    }
    let binding = external_binding(&value.identification, schema)?;
    if let Some(constraints) = constraints {
        external_candidate_context(&value.identification, constraints)?;
    }
    if value.form != binding.form || value.payload_status != ExternalPayloadStatus::Valid {
        return Err(ExternalError::Constraint);
    }
    if value.descriptor.is_some() && !schema.descriptor_allowed { return Err(ExternalError::Constraint); }
    if external_payload(value.payload, value.unused_bits, binding)? != ExternalPayloadStatus::Valid {
        return Err(ExternalError::Payload("Invalid EXTERNAL payload cannot be encoded as valid.".into()));
    }
    let mut fields = Vec::new();
    let mut append = |field: Vec<u8>| -> Result<(), ExternalError> {
        let size = fields.len().checked_add(field.len())
            .ok_or_else(|| ExternalError::Resource("EXTERNAL length overflow.".into()))?;
        if size > MAX_VALUE_BYTES { return Err(ExternalError::Resource("EXTERNAL size limit exceeded.".into())); }
        fields.try_reserve_exact(field.len()).map_err(|_| ExternalError::Resource("EXTERNAL allocation failed.".into()))?;
        fields.extend_from_slice(&field);
        Ok(())
    };
    match &value.identification {
        ExternalIdentification::Syntax(oid) => append(encode_oid(oid).map_err(external_error)?)?,
        ExternalIdentification::PresentationContextId(id) => append(encode_integer(id).map_err(external_error)?)?,
        ExternalIdentification::ContextNegotiation { context_id, transfer_oid } => {
            append(encode_oid(transfer_oid).map_err(external_error)?)?;
            append(encode_integer(context_id).map_err(external_error)?)?;
        }
    }
    if let Some(descriptor) = &value.descriptor {
        append(encode_object_descriptor(descriptor)
            .map_err(|error| ExternalError::InvalidDescriptor(format!("{error:?}")))?)?;
    }
    let choice = match value.form {
        ExternalForm::SingleAsn1 => encode(EXTERNAL_SINGLE_TAG, value.payload).map_err(external_error)?,
        ExternalForm::OctetAligned if value.unused_bits == 0 =>
            encode(EXTERNAL_OCTETS_TAG, value.payload).map_err(external_error)?,
        ExternalForm::OctetAligned => return Err(ExternalError::Constraint),
        ExternalForm::ArbitraryBits => encode_implicit(EXTERNAL_BITS_TAG, BIT_STRING_TAG,
            |tlv| bit_string_value(tlv).map(|_| ()),
            &encode_bit_string(value.payload, value.unused_bits).map_err(external_error)?)
            .map_err(external_error)?,
    };
    append(choice)?;
    encode(EXTERNAL_TAG, &fields).map_err(external_error)
}

const INTEGER_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 2 };

/// Validate canonical signed two's-complement contents without applying a key schema.
pub fn validate_integer_contents(value: &[u8]) -> Result<(), String> {
    if value.is_empty()
        || value.len() > MAX_VALUE_BYTES
        || value.len() > 1
            && (value[0] == 0 && value[1] & 0x80 == 0
                || value[0] == 0xff && value[1] & 0x80 != 0)
    {
        return Err("Empty or non-minimal DER integer.".into());
    }
    Ok(())
}

/// Decode an admitted INTEGER frame; the returned bytes retain the signed form.
pub fn integer_value(tlv: Tlv<'_>) -> Result<&[u8], String> {
    if tlv.tag != INTEGER_TAG {
        return Err("Expected primitive universal DER INTEGER.".into());
    }
    validate_integer_contents(tlv.value)?;
    Ok(tlv.value)
}

pub fn decode_integer(input: &[u8]) -> Result<&[u8], String> {
    integer_value(decode_exact(input)?)
}

/// The caller supplies canonical signed contents, never an unsigned key magnitude.
pub fn encode_integer(value: &[u8]) -> Result<Vec<u8>, String> {
    validate_integer_contents(value)?;
    encode(INTEGER_TAG, value)
}

pub fn encode_integer_i128(value: i128) -> Result<Vec<u8>, String> {
    let bytes = value.to_be_bytes();
    let mut start = 0;
    while start + 1 < bytes.len()
        && (bytes[start] == 0 && bytes[start + 1] & 0x80 == 0
            || bytes[start] == 0xff && bytes[start + 1] & 0x80 != 0)
    {
        start += 1;
    }
    encode_integer(&bytes[start..])
}

const ENUMERATED_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 10 };
pub const MAX_ENUMERATED_ASSOCIATIONS: usize = 256;
pub const MAX_ENUMERATED_BYTES: usize = 128;

/// Each entry is one admitted associated integer value, in canonical signed
/// contents form. The selected ASN.1 schema supplies the actual assignments.
fn check_enumeration(associated: &[&[u8]]) -> Result<(), String> {
    if associated.is_empty() || associated.len() > MAX_ENUMERATED_ASSOCIATIONS {
        return Err("DER ENUMERATED schema is empty or exceeds the finite association limit.".into());
    }
    for (index, value) in associated.iter().enumerate() {
        if value.len() > MAX_ENUMERATED_BYTES {
            return Err("DER ENUMERATED associated integer exceeds the finite size limit.".into());
        }
        validate_integer_contents(value)?;
        if associated[..index].contains(value) {
            return Err("Duplicate DER ENUMERATED associated integer.".into());
        }
    }
    Ok(())
}

/// Decode only a declared associated value. Its primitive ENUMERATED tag is
/// distinct from INTEGER even though their canonical signed contents agree.
pub fn decode_enumerated<'a>(input: &'a [u8], associated: &[&[u8]])
    -> Result<(usize, &'a [u8]), String>
{
    check_enumeration(associated)?;
    let selected = decode_exact(input)?;
    if selected.tag != ENUMERATED_TAG || selected.value.len() > MAX_ENUMERATED_BYTES {
        return Err("Expected bounded primitive universal DER ENUMERATED.".into());
    }
    validate_integer_contents(selected.value)?;
    let index = associated.iter().position(|value| *value == selected.value)
        .ok_or("Undeclared DER ENUMERATED associated integer.")?;
    Ok((index, selected.value))
}

/// Encode the selected declaration, not an arbitrary numeric value supplied
/// outside the selected enumeration's admitted assignments.
pub fn encode_enumerated(associated: &[&[u8]], index: usize) -> Result<Vec<u8>, String> {
    check_enumeration(associated)?;
    let value = associated.get(index).ok_or("Unknown DER ENUMERATED declaration index.")?;
    encode(ENUMERATED_TAG, value)
}

const BIT_STRING_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 3 };

fn validate_bit_string_bits(bits: &[u8], unused: u8) -> Result<(), String> {
    if bits.len().checked_add(1).is_none_or(|size| size > MAX_VALUE_BYTES)
        || unused > 7
        || bits.is_empty() && unused != 0
        || bits.last().is_some_and(|byte| byte & ((1 << unused) - 1) != 0)
    {
        return Err("Invalid unused bits in DER bit string.".into());
    }
    Ok(())
}

/// Validate primitive BIT STRING contents without changing the caller's bit length.
pub fn bit_string_contents(value: &[u8]) -> Result<(&[u8], u8), String> {
    let (&unused, bits) = value.split_first().ok_or("Empty DER bit-string encoding.")?;
    validate_bit_string_bits(bits, unused)?;
    Ok((bits, unused))
}

pub fn bit_string_value(tlv: Tlv<'_>) -> Result<(&[u8], u8), String> {
    if tlv.tag != BIT_STRING_TAG {
        return Err("Expected primitive universal DER BIT STRING.".into());
    }
    bit_string_contents(tlv.value)
}

pub fn decode_bit_string(input: &[u8]) -> Result<(&[u8], u8), String> {
    bit_string_value(decode_exact(input)?)
}

/// Encode exactly the bits supplied; zero bits at the end remain part of the value.
pub fn encode_bit_string(bits: &[u8], unused: u8) -> Result<Vec<u8>, String> {
    let size = bits.len().checked_add(1).ok_or("DER BIT STRING length overflow.")?;
    if size > MAX_VALUE_BYTES {
        return Err("DER value exceeds the finite size limit.".into());
    }
    validate_bit_string_bits(bits, unused)?;
    let mut value = Vec::new();
    value.try_reserve_exact(size).map_err(|_| "DER allocation failed.")?;
    value.push(unused);
    value.extend_from_slice(bits);
    encode(BIT_STRING_TAG, &value)
}

/// Named-bit ASN.1 schemas remove trailing zero bits before DER encoding.
pub fn encode_named_bit_string(bits: &[u8], unused: u8) -> Result<Vec<u8>, String> {
    validate_bit_string_bits(bits, unused)?;
    let Some(last) = bits.iter().rposition(|byte| *byte != 0) else {
        return encode_bit_string(&[], 0);
    };
    let trailing = bits[last].trailing_zeros() as u8;
    encode_bit_string(&bits[..=last], trailing)
}

pub fn decode_named_bit_string(input: &[u8]) -> Result<(&[u8], u8), String> {
    let (bits, unused) = decode_bit_string(input)?;
    if bits.last().is_some_and(|byte| byte & (1 << unused) == 0) {
        return Err("Non-minimal named DER bit string.".into());
    }
    Ok((bits, unused))
}

const OCTET_STRING_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 4 };

/// Return the exact enclosed data octets without interpreting their contents.
pub fn octet_string_value(tlv: Tlv<'_>) -> Result<&[u8], String> {
    if tlv.tag != OCTET_STRING_TAG {
        return Err("Expected primitive universal DER OCTET STRING.".into());
    }
    Ok(tlv.value)
}

pub fn decode_octet_string(input: &[u8]) -> Result<&[u8], String> {
    octet_string_value(decode_exact(input)?)
}

pub fn encode_octet_string(value: &[u8]) -> Result<Vec<u8>, String> {
    encode(OCTET_STRING_TAG, value)
}

const NULL_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 5 };

/// A present NULL has exactly zero content octets. Schema policy decides whether it is present.
pub fn null_value(tlv: Tlv<'_>) -> Result<(), String> {
    if tlv.tag != NULL_TAG || !tlv.value.is_empty() {
        return Err("Expected empty primitive universal DER NULL.".into());
    }
    Ok(())
}

pub fn decode_null(input: &[u8]) -> Result<(), String> {
    null_value(decode_exact(input)?)
}

pub fn encode_null() -> Result<Vec<u8>, String> {
    encode(NULL_TAG, &[])
}

const OID_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 6 };
pub const MAX_OID_ARCS: usize = 8192;
pub const MAX_OID_ARC_BYTES: usize = 4096;

// Subidentifiers use little-endian octets internally so base-128 arithmetic cannot
// truncate an admitted arc to a machine integer.
fn oid_subidentifier(input: &[u8], at: &mut usize, max_bytes: usize) -> Result<Vec<u8>, String> {
    let mut value = vec![0u8];
    let mut first = true;
    loop {
        let byte = *input.get(*at).ok_or("Unterminated DER OID subidentifier.")?;
        *at += 1;
        if first && byte == 0x80 {
            return Err("Non-minimal DER OID subidentifier.".into());
        }
        first = false;
        let mut carry = u16::from(byte & 0x7f);
        for digit in &mut value {
            let wide = u16::from(*digit) * 128 + carry;
            *digit = wide as u8;
            carry = wide >> 8;
        }
        while carry != 0 {
            if value.len() >= max_bytes {
                return Err("DER OID arc exceeds the finite size limit.".into());
            }
            value.try_reserve(1).map_err(|_| "DER OID allocation failed.")?;
            value.push(carry as u8);
            carry >>= 8;
        }
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
}

fn oid_subtract_small(value: &mut Vec<u8>, amount: u8) {
    let mut borrow = u16::from(amount);
    for digit in value.iter_mut() {
        if borrow == 0 { break; }
        let current = u16::from(*digit);
        *digit = current.wrapping_sub(borrow) as u8;
        borrow = u16::from(current < borrow);
    }
    while value.len() > 1 && value.last() == Some(&0) {
        value.pop();
    }
}

fn oid_append_subidentifier(output: &mut Vec<u8>, arc: &[u8]) -> Result<(), String> {
    let mut value = Vec::new();
    value.try_reserve_exact(arc.len()).map_err(|_| "DER OID allocation failed.")?;
    value.extend(arc.iter().rev().copied());
    let mut groups = Vec::new();
    while value.len() != 1 || value[0] != 0 {
        let mut remainder = 0u16;
        for digit in value.iter_mut().rev() {
            let wide = (remainder << 8) | u16::from(*digit);
            *digit = (wide / 128) as u8;
            remainder = wide % 128;
        }
        groups.try_reserve(1).map_err(|_| "DER OID allocation failed.")?;
        groups.push(remainder as u8);
        while value.len() > 1 && value.last() == Some(&0) {
            value.pop();
        }
    }
    if groups.is_empty() { groups.push(0); }
    if output.len().checked_add(groups.len()).is_none_or(|size| size > MAX_VALUE_BYTES) {
        return Err("DER OID exceeds the finite size limit.".into());
    }
    output.try_reserve(groups.len()).map_err(|_| "DER OID allocation failed.")?;
    for (index, group) in groups.iter().rev().enumerate() {
        output.push(*group | if index + 1 == groups.len() { 0 } else { 0x80 });
    }
    Ok(())
}

/// Each arc is a canonical unsigned big-endian magnitude; zero is `[0]`.
pub fn oid_value(tlv: Tlv<'_>) -> Result<Vec<Vec<u8>>, String> {
    if tlv.tag != OID_TAG || tlv.value.is_empty() {
        return Err("Expected nonempty primitive universal DER OBJECT IDENTIFIER.".into());
    }
    let mut at = 0;
    let mut combined = oid_subidentifier(tlv.value, &mut at, MAX_OID_ARC_BYTES + 1)?;
    let root = if combined.len() == 1 && combined[0] < 40 {
        0
    } else if combined.len() == 1 && combined[0] < 80 {
        oid_subtract_small(&mut combined, 40);
        1
    } else {
        oid_subtract_small(&mut combined, 80);
        2
    };
    if combined.len() > MAX_OID_ARC_BYTES {
        return Err("DER OID arc exceeds the finite size limit.".into());
    }
    combined.reverse();
    let mut arcs = vec![vec![root], combined];
    while at < tlv.value.len() {
        if arcs.len() >= MAX_OID_ARCS {
            return Err("DER OID has too many arcs.".into());
        }
        let mut arc = oid_subidentifier(tlv.value, &mut at, MAX_OID_ARC_BYTES)?;
        arc.reverse();
        arcs.try_reserve(1).map_err(|_| "DER OID allocation failed.")?;
        arcs.push(arc);
    }
    Ok(arcs)
}

pub fn decode_oid(input: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    oid_value(decode_exact(input)?)
}

/// Encode numeric arcs without applying an algorithm allowlist or a key schema.
pub fn encode_oid(arcs: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    if !(2..=MAX_OID_ARCS).contains(&arcs.len()) || arcs[0].len() != 1 || arcs[0][0] > 2 {
        return Err("Invalid DER OID root arcs.".into());
    }
    for arc in arcs {
        if arc.is_empty() || arc.len() > MAX_OID_ARC_BYTES || arc.len() > 1 && arc[0] == 0 {
            return Err("Noncanonical or oversized DER OID arc.".into());
        }
    }
    if arcs[0][0] < 2 && (arcs[1].len() != 1 || arcs[1][0] > 39) {
        return Err("DER OID second arc exceeds its root range.".into());
    }
    let mut first = arcs[1].clone();
    let mut carry = u16::from(arcs[0][0]) * 40;
    for digit in first.iter_mut().rev() {
        let wide = u16::from(*digit) + carry;
        *digit = wide as u8;
        carry = wide >> 8;
    }
    if carry != 0 {
        first.try_reserve(1).map_err(|_| "DER OID allocation failed.")?;
        first.insert(0, carry as u8);
    }
    let mut value = Vec::new();
    oid_append_subidentifier(&mut value, &first)?;
    for arc in &arcs[2..] {
        oid_append_subidentifier(&mut value, arc)?;
    }
    encode(OID_TAG, &value)
}

const RELATIVE_OID_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 13 };

/// A relative identifier retains its application-supplied starting node.
/// The base is not included in the tag 13 contents.
#[derive(Debug, Eq, PartialEq)]
pub struct RelativeOid {
    pub base: Vec<Vec<u8>>,
    pub arcs: Vec<Vec<u8>>,
}

fn relative_oid_base(base: &[Vec<u8>]) -> Result<(), String> {
    // A relative identifier starts below a node other than the root or one
    // immediately beneath it. Validate that node as a complete absolute OID.
    encode_oid(base).map(|_| ())
}

fn relative_oid_arcs(tlv: Tlv<'_>) -> Result<Vec<Vec<u8>>, String> {
    if tlv.tag != RELATIVE_OID_TAG || tlv.value.is_empty() {
        return Err("Expected nonempty primitive universal DER RELATIVE-OID.".into());
    }
    let mut at = 0;
    let mut arcs = Vec::new();
    while at < tlv.value.len() {
        if arcs.len() >= MAX_OID_ARCS {
            return Err("DER RELATIVE-OID has too many arcs.".into());
        }
        let mut arc = oid_subidentifier(tlv.value, &mut at, MAX_OID_ARC_BYTES)?;
        arc.reverse();
        arcs.try_reserve(1).map_err(|_| "DER RELATIVE-OID allocation failed.")?;
        arcs.push(arc);
    }
    Ok(arcs)
}

pub fn decode_relative_oid(input: &[u8], base: &[Vec<u8>]) -> Result<RelativeOid, String> {
    relative_oid_base(base)?;
    let arcs = relative_oid_arcs(decode_exact(input)?)?;
    Ok(RelativeOid { base: base.to_vec(), arcs })
}

pub fn encode_relative_oid(value: &RelativeOid) -> Result<Vec<u8>, String> {
    relative_oid_base(&value.base)?;
    if !(1..=MAX_OID_ARCS).contains(&value.arcs.len()) {
        return Err("DER RELATIVE-OID requires one or more arcs.".into());
    }
    let mut contents = Vec::new();
    for arc in &value.arcs {
        if arc.is_empty() || arc.len() > MAX_OID_ARC_BYTES || arc.len() > 1 && arc[0] == 0 {
            return Err("Noncanonical or oversized DER RELATIVE-OID arc.".into());
        }
        oid_append_subidentifier(&mut contents, arc)?;
    }
    encode(RELATIVE_OID_TAG, &contents)
}

const GENERALIZED_TIME_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 24 };

/// Exact UTC components of a classic GeneralizedTime value. Fraction digits
/// are decimal digits of the second, so no binary floating-point rounding occurs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GeneralizedTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub fraction: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimeAdmissionError {
    ContextUnavailable,
    InapplicableOccurrence,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LeapChange {
    Positive,
    Negative,
}

/// Evidence covers exactly the named UTC day; `None` means covered with no
/// insertion or deletion. Other days remain uncovered.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LeapCoverage {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub change: Option<LeapChange>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GeneralizedTimeAdmission {
    pub early_year_agreement: Option<bool>,
    pub leap_coverage: Option<LeapCoverage>,
    pub validate_last_second_occurrence: bool,
}

fn generalized_time_date(value: &GeneralizedTime) -> bool {
    if value.year > 9999 || !(1..=12).contains(&value.month) {
        return false;
    }
    let leap = value.year % 4 == 0 && (value.year % 100 != 0 || value.year % 400 == 0);
    let days = match value.month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=days).contains(&value.day)
        && value.hour <= 23 && value.minute <= 59 && value.second <= 60
}

fn generalized_time_digits(input: &[u8]) -> bool {
    input.iter().all(u8::is_ascii_digit)
}

fn generalized_time_field(input: &[u8]) -> u16 {
    input.iter().fold(0u16, |value, digit| value * 10 + u16::from(digit - b'0'))
}

/// Decode only canonical DER bytes. Admission of early dates, leap occurrences
/// and a consumer's narrower profile is a separate explicit decision.
pub fn generalized_time_value(tlv: Tlv<'_>) -> Result<GeneralizedTime, String> {
    let bytes = tlv.value;
    if tlv.tag != GENERALIZED_TIME_TAG || bytes.len() < 15 || bytes.last() != Some(&b'Z')
        || !generalized_time_digits(&bytes[..14])
    {
        return Err("Expected canonical primitive DER GeneralizedTime.".into());
    }
    let fraction = if bytes.len() == 15 {
        Vec::new()
    } else {
        if bytes[14] != b'.' || bytes.len() < 17
            || !generalized_time_digits(&bytes[15..bytes.len() - 1])
            || bytes[bytes.len() - 2] == b'0'
        {
            return Err("Noncanonical DER GeneralizedTime fraction.".into());
        }
        bytes[15..bytes.len() - 1].to_vec()
    };
    let value = GeneralizedTime {
        year: generalized_time_field(&bytes[..4]),
        month: generalized_time_field(&bytes[4..6]) as u8,
        day: generalized_time_field(&bytes[6..8]) as u8,
        hour: generalized_time_field(&bytes[8..10]) as u8,
        minute: generalized_time_field(&bytes[10..12]) as u8,
        second: generalized_time_field(&bytes[12..14]) as u8,
        fraction,
    };
    if !generalized_time_date(&value) {
        return Err("Invalid DER GeneralizedTime calendar or clock fields.".into());
    }
    Ok(value)
}

pub fn decode_generalized_time(input: &[u8]) -> Result<GeneralizedTime, String> {
    generalized_time_value(decode_exact(input)?)
}

/// Encode exact UTC components. A zero fraction is omitted and a nonzero
/// fraction is shortened only by removing its trailing decimal zeros.
pub fn encode_generalized_time(value: &GeneralizedTime) -> Result<Vec<u8>, String> {
    if !generalized_time_date(value) || !generalized_time_digits(&value.fraction) {
        return Err("Invalid GeneralizedTime calendar, clock or fraction.".into());
    }
    let mut fraction_end = value.fraction.len();
    while fraction_end > 0 && value.fraction[fraction_end - 1] == b'0' {
        fraction_end -= 1;
    }
    let size = 15usize.checked_add(fraction_end + usize::from(fraction_end != 0))
        .ok_or("GeneralizedTime size overflow.")?;
    if size > MAX_VALUE_BYTES {
        return Err("GeneralizedTime exceeds the finite size limit.".into());
    }
    let mut content = Vec::new();
    content.try_reserve_exact(size).map_err(|_| "GeneralizedTime allocation failed.")?;
    use std::fmt::Write as _;
    let mut fixed = String::with_capacity(14);
    write!(&mut fixed, "{:04}{:02}{:02}{:02}{:02}{:02}", value.year, value.month,
           value.day, value.hour, value.minute, value.second)
        .map_err(|_| "GeneralizedTime formatting failed.")?;
    content.extend_from_slice(fixed.as_bytes());
    if fraction_end != 0 {
        content.push(b'.');
        content.extend_from_slice(&value.fraction[..fraction_end]);
    }
    content.push(b'Z');
    encode(GENERALIZED_TIME_TAG, &content)
}

/// Apply only evidence supplied by the calling schema or application. This
/// does not consult system time zones or an implicit historical leap table.
pub fn admit_generalized_time(value: &GeneralizedTime, context: GeneralizedTimeAdmission)
    -> Result<(), TimeAdmissionError>
{
    if !generalized_time_date(value) {
        return Err(TimeAdmissionError::InapplicableOccurrence);
    }
    if value.year <= 1582 {
        match context.early_year_agreement {
            Some(true) => (),
            Some(false) => return Err(TimeAdmissionError::InapplicableOccurrence),
            None => return Err(TimeAdmissionError::ContextUnavailable),
        }
    }
    let covered = context.leap_coverage.filter(|coverage|
        (coverage.year, coverage.month, coverage.day) ==
        (value.year, value.month, value.day));
    if value.second == 60 {
        if value.hour != 23 || value.minute != 59 {
            return Err(TimeAdmissionError::InapplicableOccurrence);
        }
        return match covered {
            Some(LeapCoverage { change: Some(LeapChange::Positive), .. }) => Ok(()),
            Some(_) => Err(TimeAdmissionError::InapplicableOccurrence),
            None => Err(TimeAdmissionError::ContextUnavailable),
        };
    }
    if context.validate_last_second_occurrence && value.hour == 23
        && value.minute == 59 && value.second == 59
    {
        return match covered {
            Some(LeapCoverage { change: Some(LeapChange::Negative), .. }) =>
                Err(TimeAdmissionError::InapplicableOccurrence),
            Some(_) => Ok(()),
            None => Err(TimeAdmissionError::ContextUnavailable),
        };
    }
    Ok(())
}

const DATE_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 31 };

/// DATE is the useful Basic-year, complete Gregorian date type. Its ordinary
/// DER transfer is primitive universal 31 with exactly YYYYMMDD contents.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DerDate {
    pub year: u16,
    pub month: u8,
    pub day: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DateAdmission {
    /// Whether interchange partners agreed to use the year 1582.
    pub year_1582_agreement: Option<bool>,
}

fn der_date_fields(date: &DerDate) -> bool {
    if !(1582..=9999).contains(&date.year) {
        return false;
    }
    let leap = date.year % 4 == 0 && (date.year % 100 != 0 || date.year % 400 == 0);
    let days = match date.month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&date.day)
}

pub fn date_value(tlv: Tlv<'_>) -> Result<DerDate, String> {
    let bytes = tlv.value;
    if tlv.tag != DATE_TAG || bytes.len() != 8 || !bytes.iter().all(u8::is_ascii_digit) {
        return Err("Expected canonical primitive DER DATE YYYYMMDD.".into());
    }
    let date = DerDate {
        year: generalized_time_field(&bytes[..4]),
        month: generalized_time_field(&bytes[4..6]) as u8,
        day: generalized_time_field(&bytes[6..8]) as u8,
    };
    if !der_date_fields(&date) {
        return Err("Invalid DER DATE Gregorian fields.".into());
    }
    Ok(date)
}

pub fn decode_date(input: &[u8]) -> Result<DerDate, String> {
    date_value(decode_exact(input)?)
}

pub fn encode_date(date: &DerDate) -> Result<Vec<u8>, String> {
    if !der_date_fields(date) {
        return Err("Invalid DATE Gregorian fields.".into());
    }
    let mut bytes = [b'0'; 8];
    bytes[0] += (date.year / 1000) as u8;
    bytes[1] += ((date.year / 100) % 10) as u8;
    bytes[2] += ((date.year / 10) % 10) as u8;
    bytes[3] += (date.year % 10) as u8;
    bytes[4] += date.month / 10;
    bytes[5] += date.month % 10;
    bytes[6] += date.day / 10;
    bytes[7] += date.day % 10;
    encode(DATE_TAG, &bytes)
}

/// DATE does not choose a historical cutover. Year 1582 remains structurally
/// representable, and its interchange requires an explicit partner agreement.
pub fn admit_date(date: &DerDate, context: DateAdmission) -> Result<(), TimeAdmissionError> {
    if !der_date_fields(date) {
        return Err(TimeAdmissionError::InapplicableOccurrence);
    }
    if date.year == 1582 {
        return match context.year_1582_agreement {
            Some(true) => Ok(()),
            Some(false) => Err(TimeAdmissionError::InapplicableOccurrence),
            None => Err(TimeAdmissionError::ContextUnavailable),
        };
    }
    Ok(())
}

const TIME_OF_DAY_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 32 };

/// A local HMS clock mark. End midnight stays distinct from start midnight;
/// neither value implies a date, a UTC offset, or an absolute instant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DerTimeOfDay {
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

/// Evidence supplied by a consumer for one named local scale, date and label.
/// `positive` is an admitted applicability fact, not a host-clock lookup.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LocalLeapCoverage<'a> {
    pub date: DerDate,
    pub local_scale: &'a str,
    pub hour: u8,
    pub minute: u8,
    pub positive: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TimeOfDayAdmission<'a> {
    pub date: Option<DerDate>,
    pub local_scale: Option<&'a str>,
    pub leap_coverage: Option<LocalLeapCoverage<'a>>,
}

fn time_of_day_fields(value: &DerTimeOfDay) -> bool {
    value.hour <= 24 && value.minute <= 59 && value.second <= 60
        && (value.hour != 24 || (value.minute == 0 && value.second == 0))
}

pub fn time_of_day_value(tlv: Tlv<'_>) -> Result<DerTimeOfDay, String> {
    let bytes = tlv.value;
    if tlv.tag != TIME_OF_DAY_TAG || bytes.len() != 6 || !bytes.iter().all(u8::is_ascii_digit) {
        return Err("Expected canonical primitive DER TIME-OF-DAY hhmmss.".into());
    }
    let value = DerTimeOfDay {
        hour: generalized_time_field(&bytes[..2]) as u8,
        minute: generalized_time_field(&bytes[2..4]) as u8,
        second: generalized_time_field(&bytes[4..6]) as u8,
    };
    if !time_of_day_fields(&value) {
        return Err("Invalid DER TIME-OF-DAY clock fields.".into());
    }
    Ok(value)
}

pub fn decode_time_of_day(input: &[u8]) -> Result<DerTimeOfDay, String> {
    time_of_day_value(decode_exact(input)?)
}

pub fn encode_time_of_day(value: &DerTimeOfDay) -> Result<Vec<u8>, String> {
    if !time_of_day_fields(value) {
        return Err("Invalid TIME-OF-DAY clock fields.".into());
    }
    let mut bytes = [b'0'; 6];
    bytes[0] += value.hour / 10;
    bytes[1] += value.hour % 10;
    bytes[2] += value.minute / 10;
    bytes[3] += value.minute % 10;
    bytes[4] += value.second / 10;
    bytes[5] += value.second % 10;
    encode(TIME_OF_DAY_TAG, &bytes)
}

/// A second-60 label needs matching external local-scale and date evidence.
/// Other labels remain abstract local clock marks without occurrence claims.
pub fn admit_time_of_day(value: &DerTimeOfDay, context: TimeOfDayAdmission<'_>)
    -> Result<(), TimeAdmissionError>
{
    if !time_of_day_fields(value) {
        return Err(TimeAdmissionError::InapplicableOccurrence);
    }
    if value.second != 60 {
        return Ok(());
    }
    let date = context.date.ok_or(TimeAdmissionError::ContextUnavailable)?;
    if !der_date_fields(&date) {
        return Err(TimeAdmissionError::InapplicableOccurrence);
    }
    let scale = context.local_scale.filter(|scale| !scale.is_empty())
        .ok_or(TimeAdmissionError::ContextUnavailable)?;
    let coverage = context.leap_coverage.filter(|coverage|
        coverage.date == date && coverage.local_scale == scale
            && coverage.hour == value.hour && coverage.minute == value.minute)
        .ok_or(TimeAdmissionError::ContextUnavailable)?;
    if coverage.positive {
        Ok(())
    } else {
        Err(TimeAdmissionError::InapplicableOccurrence)
    }
}

const DATE_TIME_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 33 };

/// A complete local Gregorian date and HMS clock mark. The date of end
/// midnight is retained rather than advanced to the next day.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DerDateTime {
    pub date: DerDate,
    pub time: DerTimeOfDay,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DateTimeAdmission<'a> {
    pub year_1582_agreement: Option<bool>,
    pub local_scale: Option<&'a str>,
    pub leap_coverage: Option<LocalLeapCoverage<'a>>,
}

pub fn date_time_value(tlv: Tlv<'_>) -> Result<DerDateTime, String> {
    let bytes = tlv.value;
    if tlv.tag != DATE_TIME_TAG || bytes.len() != 14
        || !bytes.iter().all(u8::is_ascii_digit)
    {
        return Err("Expected canonical primitive DER DATE-TIME YYYYMMDDhhmmss.".into());
    }
    let value = DerDateTime {
        date: DerDate {
            year: generalized_time_field(&bytes[..4]),
            month: generalized_time_field(&bytes[4..6]) as u8,
            day: generalized_time_field(&bytes[6..8]) as u8,
        },
        time: DerTimeOfDay {
            hour: generalized_time_field(&bytes[8..10]) as u8,
            minute: generalized_time_field(&bytes[10..12]) as u8,
            second: generalized_time_field(&bytes[12..14]) as u8,
        },
    };
    if !der_date_fields(&value.date) || !time_of_day_fields(&value.time) {
        return Err("Invalid DER DATE-TIME Gregorian or clock fields.".into());
    }
    Ok(value)
}

pub fn decode_date_time(input: &[u8]) -> Result<DerDateTime, String> {
    date_time_value(decode_exact(input)?)
}

pub fn encode_date_time(value: &DerDateTime) -> Result<Vec<u8>, String> {
    if !der_date_fields(&value.date) || !time_of_day_fields(&value.time) {
        return Err("Invalid DATE-TIME Gregorian or clock fields.".into());
    }
    let mut bytes = [b'0'; 14];
    bytes[0] += (value.date.year / 1000) as u8;
    bytes[1] += ((value.date.year / 100) % 10) as u8;
    bytes[2] += ((value.date.year / 10) % 10) as u8;
    bytes[3] += (value.date.year % 10) as u8;
    bytes[4] += value.date.month / 10;
    bytes[5] += value.date.month % 10;
    bytes[6] += value.date.day / 10;
    bytes[7] += value.date.day % 10;
    bytes[8] += value.time.hour / 10;
    bytes[9] += value.time.hour % 10;
    bytes[10] += value.time.minute / 10;
    bytes[11] += value.time.minute % 10;
    bytes[12] += value.time.second / 10;
    bytes[13] += value.time.second % 10;
    encode(DATE_TIME_TAG, &bytes)
}

/// The encoded local date supplies the leap label's date. A consumer must
/// supply the actual scale and evidence; no UTC date or zone is inferred.
pub fn admit_date_time(value: &DerDateTime, context: DateTimeAdmission<'_>)
    -> Result<(), TimeAdmissionError>
{
    admit_date(&value.date, DateAdmission {
        year_1582_agreement: context.year_1582_agreement,
    })?;
    admit_time_of_day(&value.time, TimeOfDayAdmission {
        date: Some(value.date), local_scale: context.local_scale,
        leap_coverage: context.leap_coverage,
    })
}

const DURATION_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 34 };

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DurationUnit {
    Years, Months, Weeks, Days, Hours, Minutes, Seconds,
}

impl DurationUnit {
    fn order(self) -> usize {
        match self {
            Self::Years => 0, Self::Months => 1, Self::Weeks => 2,
            Self::Days => 3, Self::Hours => 4, Self::Minutes => 5, Self::Seconds => 6,
        }
    }

    fn designator(self) -> u8 {
        match self {
            Self::Years => b'Y', Self::Months | Self::Minutes => b'M',
            Self::Weeks => b'W', Self::Days => b'D', Self::Hours => b'H',
            Self::Seconds => b'S',
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DurationPart {
    pub unit: DurationUnit,
    /// Nonnegative integral decimal spelling, without redundant leading zeroes.
    pub whole: String,
    /// Exact fractional decimal digits, retaining leading and trailing zeroes.
    pub fraction: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DerDuration {
    pub parts: Vec<DurationPart>,
}

fn duration_part_valid(part: &DurationPart) -> bool {
    let whole = part.whole.as_bytes();
    !whole.is_empty() && whole.iter().all(u8::is_ascii_digit)
        && (whole.len() == 1 || whole[0] != b'0')
        && part.fraction.as_ref().is_none_or(|fraction|
            !fraction.is_empty() && fraction.as_bytes().iter().all(u8::is_ascii_digit))
}

fn duration_parts_valid(parts: &[DurationPart]) -> bool {
    if parts.is_empty() || parts.len() > 7 {
        return false;
    }
    let mut last = None;
    let mut week = false;
    for (index, part) in parts.iter().enumerate() {
        let order = part.unit.order();
        if !duration_part_valid(part) || last.is_some_and(|previous| order <= previous)
            || (part.fraction.is_some() && index + 1 != parts.len())
        {
            return false;
        }
        week |= part.unit == DurationUnit::Weeks;
        last = Some(order);
    }
    !week || parts.len() == 1
}

fn duration_copy_digits(value: &str) -> Result<String, String> {
    let mut copy = String::new();
    copy.try_reserve(value.len()).map_err(|_| "DURATION allocation failed.")?;
    copy.push_str(value);
    Ok(copy)
}

/// Parse ASN.1 duration notation. The input retains its initial P and may
/// use a decimal comma; DER output below always uses a point and omits P.
pub fn parse_duration_notation(notation: &str) -> Result<DerDuration, String> {
    let bytes = notation.as_bytes();
    if bytes.len() < 3 || bytes.len() > MAX_VALUE_BYTES
        || bytes[0] != b'P' || !bytes.is_ascii()
    {
        return Err("Invalid or oversized DURATION notation.".into());
    }
    let mut parts = Vec::new();
    parts.try_reserve(7).map_err(|_| "DURATION allocation failed.")?;
    let mut index = 1;
    let mut in_time = false;
    let mut time_parts = 0;
    while index < bytes.len() {
        if bytes[index] == b'T' {
            if in_time || index + 1 == bytes.len() {
                return Err("Empty or repeated DURATION time section.".into());
            }
            in_time = true;
            index += 1;
            continue;
        }
        let first = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        if first == index || (index - first > 1 && bytes[first] == b'0') {
            return Err("Invalid DURATION integral digits.".into());
        }
        let whole = &notation[first..index];
        let fraction = if index < bytes.len() && matches!(bytes[index], b'.' | b',') {
            index += 1;
            let start = index;
            while index < bytes.len() && bytes[index].is_ascii_digit() {
                index += 1;
            }
            if start == index {
                return Err("Empty DURATION fraction.".into());
            }
            Some(&notation[start..index])
        } else {
            None
        };
        let unit = match (in_time, bytes.get(index)) {
            (false, Some(b'Y')) => DurationUnit::Years,
            (false, Some(b'M')) => DurationUnit::Months,
            (false, Some(b'W')) => DurationUnit::Weeks,
            (false, Some(b'D')) => DurationUnit::Days,
            (true, Some(b'H')) => DurationUnit::Hours,
            (true, Some(b'M')) => DurationUnit::Minutes,
            (true, Some(b'S')) => DurationUnit::Seconds,
            _ => return Err("Invalid DURATION component designator.".into()),
        };
        if in_time { time_parts += 1; }
        index += 1;
        if parts.len() == 7 {
            return Err("Too many DURATION components.".into());
        }
        parts.push(DurationPart {
            unit, whole: duration_copy_digits(whole)?,
            fraction: fraction.map(duration_copy_digits).transpose()?,
        });
    }
    if (in_time && time_parts == 0) || !duration_parts_valid(&parts) {
        return Err("Invalid DURATION component order or combination.".into());
    }
    Ok(DerDuration { parts })
}

pub fn encode_duration(value: &DerDuration) -> Result<Vec<u8>, String> {
    if !duration_parts_valid(&value.parts) {
        return Err("Invalid DURATION value components.".into());
    }
    let mut content = Vec::new();
    let mut time_section = false;
    for (index, part) in value.parts.iter().enumerate() {
        let zero = part.whole == "0" && part.fraction.is_none();
        if zero && index + 1 != value.parts.len() {
            continue;
        }
        if part.unit.order() >= DurationUnit::Hours.order() && !time_section {
            content.try_reserve(1).map_err(|_| "DURATION allocation failed.")?;
            content.push(b'T');
            time_section = true;
        }
        let needed = content.len().checked_add(part.whole.len())
            .and_then(|size| size.checked_add(part.fraction.as_ref().map_or(0, |f| f.len() + 1)))
            .and_then(|size| size.checked_add(1))
            .ok_or("DURATION size overflow.")?;
        if needed > MAX_VALUE_BYTES {
            return Err("DURATION exceeds the finite size limit.".into());
        }
        content.try_reserve(needed - content.len())
            .map_err(|_| "DURATION allocation failed.")?;
        content.extend_from_slice(part.whole.as_bytes());
        if let Some(fraction) = &part.fraction {
            content.push(b'.');
            content.extend_from_slice(fraction.as_bytes());
        }
        content.push(part.unit.designator());
    }
    encode(DURATION_TAG, &content)
}

pub fn encode_duration_notation(notation: &str) -> Result<Vec<u8>, String> {
    encode_duration(&parse_duration_notation(notation)?)
}

pub fn duration_value(tlv: Tlv<'_>) -> Result<DerDuration, String> {
    if tlv.tag != DURATION_TAG || tlv.value.len() > MAX_VALUE_BYTES
        || !tlv.value.is_ascii()
    {
        return Err("Expected primitive DER DURATION.".into());
    }
    let mut notation = String::new();
    notation.try_reserve(tlv.value.len() + 1)
        .map_err(|_| "DURATION allocation failed.")?;
    notation.push('P');
    notation.push_str(std::str::from_utf8(tlv.value)
        .map_err(|_| "Invalid DURATION octets.")?);
    let value = parse_duration_notation(&notation)?;
    let canonical = encode_duration(&value)?;
    if decode_exact(&canonical)?.value != tlv.value {
        return Err("Noncanonical DER DURATION content.".into());
    }
    Ok(value)
}

pub fn decode_duration(input: &[u8]) -> Result<DerDuration, String> {
    duration_value(decode_exact(input)?)
}

const TIME_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 14 };

/// A bounded canonical TIME transfer candidate for the complete Basic-date,
/// seconds-accuracy Date-Time form. This does not establish a TIME subtype,
/// SETTINGS, calendar agreement, occurrence, interval or recurrence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TimeDateTimeCandidate<'a> {
    pub notation: &'a str,
}

fn time_two(bytes: &[u8]) -> Option<u8> {
    if bytes.len() != 2 || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some((bytes[0] - b'0') * 10 + bytes[1] - b'0')
}

fn time_complete_datetime(bytes: &[u8]) -> bool {
    if bytes.len() < 19 || bytes[4] != b'-' || bytes[7] != b'-'
        || bytes[10] != b'T' || bytes[13] != b':' || bytes[16] != b':'
        || !bytes[..4].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    let year = u16::from(bytes[0] - b'0') * 1000 + u16::from(bytes[1] - b'0') * 100
        + u16::from(bytes[2] - b'0') * 10 + u16::from(bytes[3] - b'0');
    let Some(month) = time_two(&bytes[5..7]) else { return false };
    let Some(day) = time_two(&bytes[8..10]) else { return false };
    let Some(hour) = time_two(&bytes[11..13]) else { return false };
    let Some(minute) = time_two(&bytes[14..16]) else { return false };
    let Some(second) = time_two(&bytes[17..19]) else { return false };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    if day == 0 || day > days || minute > 59 || second > 59
        || hour > 24 || (hour == 24 && (minute != 0 || second != 0))
    {
        return false;
    }
    let mut pos = 19;
    if bytes.get(pos) == Some(&b'.') {
        pos += 1;
        let start = pos;
        while bytes.get(pos).is_some_and(u8::is_ascii_digit) {
            pos += 1;
        }
        if pos == start || (hour == 24 && bytes[start..pos].iter().any(|b| *b != b'0')) {
            return false;
        }
    }
    match &bytes[pos..] {
        [] | [b'Z'] => true,
        [sign @ (b'+' | b'-'), h1, h2] if h1.is_ascii_digit() && h2.is_ascii_digit() => {
            let offset = (h1 - b'0') * 10 + h2 - b'0';
            offset <= 15 && !(*sign == b'-' && offset == 0)
        }
        [sign @ (b'+' | b'-'), h1, h2, b':', m1, m2]
            if h1.is_ascii_digit() && h2.is_ascii_digit()
                && m1.is_ascii_digit() && m2.is_ascii_digit() =>
        {
            let hours = (h1 - b'0') * 10 + h2 - b'0';
            let minutes = (m1 - b'0') * 10 + m2 - b'0';
            hours < 15 && (1..=59).contains(&minutes)
                && !(*sign == b'-' && hours == 0 && minutes == 0)
        }
        _ => false,
    }
}

/// Return only the canonical transfer candidate. No consumer may treat this
/// as an admitted abstract TIME value without its actual schema and context.
pub fn decode_time_datetime_candidate(input: &[u8]) -> Result<TimeDateTimeCandidate<'_>, String> {
    let tlv = decode_exact(input)?;
    if tlv.tag != TIME_TAG || !time_complete_datetime(tlv.value) {
        return Err("Expected canonical primitive DER TIME complete Date-Time candidate.".into());
    }
    let notation = std::str::from_utf8(tlv.value)
        .map_err(|_| "DER TIME candidate is not ASCII notation.")?;
    Ok(TimeDateTimeCandidate { notation })
}

pub fn encode_time_datetime_candidate(notation: &str) -> Result<Vec<u8>, String> {
    if !time_complete_datetime(notation.as_bytes()) {
        return Err("Invalid canonical TIME complete Date-Time candidate.".into());
    }
    encode(TIME_TAG, notation.as_bytes())
}

const UTC_TIME_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 23 };

/// The year field is the two encoded digits, not an inferred century. A caller
/// must provide its actual full-year rule before using this as a calendar time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UtcTime {
    pub year_digits: u8,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UtcTimeAdmission {
    pub full_year: Option<u16>,
    pub leap_coverage: Option<LeapCoverage>,
    pub validate_last_second_occurrence: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UtcTimeCodecError {
    Invalid(String),
    Admission(TimeAdmissionError),
}

fn utc_time_fields(value: &UtcTime) -> bool {
    value.year_digits <= 99 && (1..=12).contains(&value.month)
        && (1..=31).contains(&value.day) && value.hour <= 23
        && value.minute <= 59 && value.second <= 59
}

/// Parse canonical bytes without assuming a century. A February 29 with YY=00
/// remains structurally readable until the caller supplies the full year.
pub fn utc_time_value(tlv: Tlv<'_>) -> Result<UtcTime, String> {
    let bytes = tlv.value;
    if tlv.tag != UTC_TIME_TAG || bytes.len() != 13 || bytes[12] != b'Z'
        || !generalized_time_digits(&bytes[..12])
    {
        return Err("Expected canonical primitive DER UTCTime.".into());
    }
    let value = UtcTime {
        year_digits: generalized_time_field(&bytes[..2]) as u8,
        month: generalized_time_field(&bytes[2..4]) as u8,
        day: generalized_time_field(&bytes[4..6]) as u8,
        hour: generalized_time_field(&bytes[6..8]) as u8,
        minute: generalized_time_field(&bytes[8..10]) as u8,
        second: generalized_time_field(&bytes[10..12]) as u8,
    };
    if !utc_time_fields(&value) {
        return Err("Invalid DER UTCTime calendar or clock field.".into());
    }
    Ok(value)
}

pub fn decode_utc_time(input: &[u8]) -> Result<UtcTime, String> {
    utc_time_value(decode_exact(input)?)
}

/// Resolve the calendar and optional last-second occurrence only from the
/// selected consumer's explicit context. No clock, pivot or leap table is used.
pub fn admit_utc_time(value: &UtcTime, context: UtcTimeAdmission)
    -> Result<(), TimeAdmissionError>
{
    if !utc_time_fields(value) {
        return Err(TimeAdmissionError::InapplicableOccurrence);
    }
    let year = context.full_year.ok_or(TimeAdmissionError::ContextUnavailable)?;
    if year > 9999 || year % 100 != u16::from(value.year_digits) {
        return Err(TimeAdmissionError::InapplicableOccurrence);
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match value.month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if value.day > days {
        return Err(TimeAdmissionError::InapplicableOccurrence);
    }
    if context.validate_last_second_occurrence && value.hour == 23
        && value.minute == 59 && value.second == 59
    {
        let covered = context.leap_coverage.filter(|coverage|
            (coverage.year, coverage.month, coverage.day) ==
            (year, value.month, value.day));
        return match covered {
            Some(LeapCoverage { change: Some(LeapChange::Negative), .. }) =>
                Err(TimeAdmissionError::InapplicableOccurrence),
            Some(_) => Ok(()),
            None => Err(TimeAdmissionError::ContextUnavailable),
        };
    }
    Ok(())
}

/// Emit the exact DER form after validating the bound calendar date. Midnight
/// is the following day's 00:00:00 supplied by the resolved caller; a YY wrap
/// is never treated as evidence of which full year that day belongs to.
pub fn encode_utc_time(value: &UtcTime, context: UtcTimeAdmission)
    -> Result<Vec<u8>, UtcTimeCodecError>
{
    admit_utc_time(value, context).map_err(UtcTimeCodecError::Admission)?;
    let mut content = [b'0'; 13];
    let fields = [value.year_digits, value.month, value.day,
                  value.hour, value.minute, value.second];
    for (field, pair) in fields.into_iter().zip(content[..12].chunks_exact_mut(2)) {
        pair[0] = b'0' + field / 10;
        pair[1] = b'0' + field % 10;
    }
    content[12] = b'Z';
    encode(UTC_TIME_TAG, &content).map_err(UtcTimeCodecError::Invalid)
}

const OBJECT_DESCRIPTOR_TAG: Tag = Tag {
    class: TagClass::Universal, constructed: false, number: 7,
};

/// A supported registered graphic occurrence retains its entry association.
/// This narrow profile does not turn a visual likeness into character identity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DescriptorGraphic {
    Space,
    Ir6(u8),
    /// The source-established exclamation mark in registered ISO-IR 102.
    Ir102ExclamationMark,
    Ir100(u8),
    UnsupportedAssociation(u16, u8),
}

impl DescriptorGraphic {
    /// Names are reported only where the source association establishes one.
    pub fn source_character_name(self) -> Option<&'static str> {
        match self {
            Self::Ir6(b'!') | Self::Ir102ExclamationMark => Some("EXCLAMATION MARK"),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObjectDescriptor {
    pub graphics: Vec<DescriptorGraphic>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ObjectDescriptorError {
    Invalid(String),
    UnsupportedAssociation,
}

/// A character name alone cannot choose a registered transfer association.
pub fn descriptor_exclamation_mark(association: Option<u16>)
    -> Result<DescriptorGraphic, ObjectDescriptorError>
{
    match association {
        Some(6) => Ok(DescriptorGraphic::Ir6(b'!')),
        Some(102) => Ok(DescriptorGraphic::Ir102ExclamationMark),
        _ => Err(ObjectDescriptorError::UnsupportedAssociation),
    }
}

/// Constraints apply to the abstract ObjectDescriptor value, not its transfer
/// octets. The caller supplies the constraints selected by its ASN.1 type.
pub enum ObjectDescriptorConstraint<'a> {
    Size { min: usize, max: usize },
    PermittedAlphabet(&'a [DescriptorGraphic]),
    SingleValue(&'a [DescriptorGraphic]),
}

fn same_descriptor_character(a: DescriptorGraphic, b: DescriptorGraphic) -> bool {
    match (a.source_character_name(), b.source_character_name()) {
        (Some(left), Some(right)) => left == right,
        _ => a == b,
    }
}

fn validate_constraint_characters(graphics: &[DescriptorGraphic])
    -> Result<(), ObjectDescriptorError>
{
    if graphics.len() > MAX_VALUE_BYTES {
        return Err(ObjectDescriptorError::Invalid("ObjectDescriptor constraint character limit exceeded.".into()));
    }
    for graphic in graphics {
        match *graphic {
            DescriptorGraphic::Space | DescriptorGraphic::Ir102ExclamationMark => {},
            DescriptorGraphic::Ir6(position) if (0x21..=0x7e).contains(&position) => {},
            DescriptorGraphic::Ir100(position) if (0xa0..=0xff).contains(&position) => {},
            DescriptorGraphic::UnsupportedAssociation(_, _) =>
                return Err(ObjectDescriptorError::UnsupportedAssociation),
            _ => return Err(ObjectDescriptorError::Invalid("Invalid ObjectDescriptor constraint character.".into())),
        }
    }
    Ok(())
}

pub fn validate_object_descriptor_constraints(
    value: &ObjectDescriptor,
    constraints: &[ObjectDescriptorConstraint<'_>],
) -> Result<(), ObjectDescriptorError> {
    // This also checks the concrete entry associations and bounded transfer.
    descriptor_contents(value)?;
    for constraint in constraints {
        match constraint {
            ObjectDescriptorConstraint::Size { min, max } => {
                if min > max {
                    return Err(ObjectDescriptorError::Invalid("Invalid ObjectDescriptor SIZE bounds.".into()));
                }
                if value.graphics.len() < *min || value.graphics.len() > *max {
                    return Err(ObjectDescriptorError::Invalid("ObjectDescriptor SIZE constraint failed.".into()));
                }
            }
            ObjectDescriptorConstraint::PermittedAlphabet(alphabet) => {
                validate_constraint_characters(alphabet)?;
                if value.graphics.iter().any(|&character| !alphabet.iter().any(|&allowed|
                    same_descriptor_character(character, allowed)))
                {
                    return Err(ObjectDescriptorError::Invalid("ObjectDescriptor alphabet constraint failed.".into()));
                }
            }
            ObjectDescriptorConstraint::SingleValue(expected) => {
                validate_constraint_characters(expected)?;
                if value.graphics.len() != expected.len() ||
                    !value.graphics.iter().zip(expected.iter()).all(|(&actual, &wanted)|
                        same_descriptor_character(actual, wanted))
                {
                    return Err(ObjectDescriptorError::Invalid("ObjectDescriptor single-value constraint failed.".into()));
                }
            }
        }
    }
    Ok(())
}

pub fn encode_object_descriptor_constrained(
    value: &ObjectDescriptor,
    constraints: &[ObjectDescriptorConstraint<'_>],
) -> Result<Vec<u8>, ObjectDescriptorError> {
    validate_object_descriptor_constraints(value, constraints)?;
    encode_object_descriptor(value)
}

pub fn decode_object_descriptor_constrained(
    input: &[u8],
    constraints: &[ObjectDescriptorConstraint<'_>],
) -> Result<ObjectDescriptor, ObjectDescriptorError> {
    let value = decode_object_descriptor(input)?;
    validate_object_descriptor_constraints(&value, constraints)?;
    Ok(value)
}

/// The selected eight-bit profile starts with ISO-IR 6 in G0/GL. ISO-IR 100
/// is a 96-position G1/GR set and requires both designation and invocation.
/// Other registrations need their own source-bound descriptors before use.
fn descriptor_contents(value: &ObjectDescriptor) -> Result<Vec<u8>, ObjectDescriptorError> {
    if value.graphics.len() > MAX_VALUE_BYTES {
        return Err(ObjectDescriptorError::Invalid("ObjectDescriptor character limit exceeded.".into()));
    }
    let mut out = Vec::new();
    let mut ir100_in_gr = false;
    let mut ir102_in_g0 = false;
    for graphic in &value.graphics {
        let needed = match graphic {
            DescriptorGraphic::Ir100(_) if !ir100_in_gr => 6,
            DescriptorGraphic::Ir102ExclamationMark if !ir102_in_g0 => 4,
            DescriptorGraphic::Ir6(_) if ir102_in_g0 => 4,
            _ => 1,
        };
        if out.len().checked_add(needed).filter(|&size| size <= MAX_VALUE_BYTES).is_none() {
            return Err(ObjectDescriptorError::Invalid("ObjectDescriptor size limit exceeded.".into()));
        }
        out.try_reserve(needed).map_err(|_| ObjectDescriptorError::Invalid(
            "ObjectDescriptor allocation failed.".into()))?;
        match *graphic {
            DescriptorGraphic::Space => out.push(b' '),
            DescriptorGraphic::Ir6(position) if (0x21..=0x7e).contains(&position) => {
                if ir102_in_g0 {
                    out.extend_from_slice(&[0x1b, 0x28, 0x42]);
                    ir102_in_g0 = false;
                }
                out.push(position);
            },
            DescriptorGraphic::Ir102ExclamationMark => {
                if !ir102_in_g0 {
                    out.extend_from_slice(&[0x1b, 0x28, 0x75]);
                    ir102_in_g0 = true;
                }
                out.push(b'!');
            },
            DescriptorGraphic::Ir100(position) if (0xa0..=0xff).contains(&position) => {
                if !ir100_in_gr {
                    out.extend_from_slice(&[0x1b, 0x2d, 0x41, 0x1b, 0x7e]);
                    ir100_in_gr = true;
                }
                out.push(position);
            },
            DescriptorGraphic::UnsupportedAssociation(_, _) =>
                return Err(ObjectDescriptorError::UnsupportedAssociation),
            _ => return Err(ObjectDescriptorError::Invalid("Invalid registered graphic position.".into())),
        }
    }
    Ok(out)
}

pub fn encode_object_descriptor(value: &ObjectDescriptor)
    -> Result<Vec<u8>, ObjectDescriptorError>
{
    let contents = descriptor_contents(value)?;
    encode(OBJECT_DESCRIPTOR_TAG, &contents).map_err(ObjectDescriptorError::Invalid)
}

/// Decode the canonical IR6/IR100 transfer profile. No control function is
/// treated as an abstract character; every value starts from the initial state.
pub fn object_descriptor_value(tlv: Tlv<'_>) -> Result<ObjectDescriptor, ObjectDescriptorError> {
    if tlv.tag != OBJECT_DESCRIPTOR_TAG {
        return Err(ObjectDescriptorError::Invalid("Expected primitive DER ObjectDescriptor.".into()));
    }
    let bytes = tlv.value;
    let mut graphics = Vec::new();
    let mut g1_ir100 = false;
    let mut gr_ir100 = false;
    let mut g0_ir102 = false;
    let mut cursor = 0;
    while cursor < bytes.len() {
        if bytes[cursor] == 0x1b {
            if bytes[cursor..].starts_with(&[0x1b, 0x2d, 0x41]) {
                if g1_ir100 {
                    return Err(ObjectDescriptorError::Invalid("Redundant IR100 designation.".into()));
                }
                g1_ir100 = true;
                cursor += 3;
                continue;
            }
            if bytes[cursor..].starts_with(&[0x1b, 0x7e]) {
                if !g1_ir100 || gr_ir100 {
                    return Err(ObjectDescriptorError::Invalid("Inapplicable IR100 invocation.".into()));
                }
                gr_ir100 = true;
                cursor += 2;
                continue;
            }
            if bytes[cursor..].starts_with(&[0x1b, 0x28, 0x75]) {
                if g0_ir102 {
                    return Err(ObjectDescriptorError::Invalid("Redundant IR102 designation.".into()));
                }
                g0_ir102 = true;
                cursor += 3;
                continue;
            }
            if bytes[cursor..].starts_with(&[0x1b, 0x28, 0x42]) {
                if !g0_ir102 {
                    return Err(ObjectDescriptorError::Invalid("Redundant initial IR6 designation.".into()));
                }
                g0_ir102 = false;
                cursor += 3;
                continue;
            }
            if bytes.len() - cursor < 2 || matches!(bytes[cursor + 1], 0x28 | 0x2d) && bytes.len() - cursor < 3 {
                return Err(ObjectDescriptorError::Invalid("Truncated ObjectDescriptor escape.".into()));
            }
            return Err(ObjectDescriptorError::UnsupportedAssociation);
        }
        let graphic = match bytes[cursor] {
            b' ' => DescriptorGraphic::Space,
            b'!' if g0_ir102 => DescriptorGraphic::Ir102ExclamationMark,
            0x21..=0x7e if g0_ir102 => return Err(ObjectDescriptorError::UnsupportedAssociation),
            0x21..=0x7e => DescriptorGraphic::Ir6(bytes[cursor]),
            0xa0..=0xff if gr_ir100 => DescriptorGraphic::Ir100(bytes[cursor]),
            0xa0..=0xff => return Err(ObjectDescriptorError::UnsupportedAssociation),
            _ => return Err(ObjectDescriptorError::Invalid("ObjectDescriptor control or DELETE byte.".into())),
        };
        graphics.try_reserve(1).map_err(|_| ObjectDescriptorError::Invalid(
            "ObjectDescriptor allocation failed.".into()))?;
        graphics.push(graphic);
        cursor += 1;
    }
    let value = ObjectDescriptor { graphics };
    if descriptor_contents(&value).map_err(|_| ObjectDescriptorError::Invalid(
        "Invalid ObjectDescriptor contents.".into()))? != bytes
    {
        return Err(ObjectDescriptorError::Invalid("Noncanonical ObjectDescriptor transfer.".into()));
    }
    Ok(value)
}

pub fn decode_object_descriptor(input: &[u8]) -> Result<ObjectDescriptor, ObjectDescriptorError> {
    object_descriptor_value(decode_exact(input).map_err(ObjectDescriptorError::Invalid)?)
}

const TELETEX_STRING_TAG: Tag = Tag {
    class: TagClass::Universal, constructed: false, number: 20,
};

/// One registered graphic or control in the initial TeletexString transfer
/// state. SPACE and DELETE are separate from G0.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TeletexFormatControl {
    Backspace,
    LineFeed,
    FormFeed,
    CarriageReturn,
}

/// ISO-IR 107 C1 partial-line functions in the initial Teletex state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TeletexPartialLineControl {
    Down,
    Up,
}

/// T.61 section 3.3.3.4 graphic rendition carried by ISO-IR 107 CSI.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TeletexGraphicRendition {
    Default,
    Underline,
}

/// Basic T.61 section 3.3.3.4 vertical spacing, in lines per 25.4 mm.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TeletexVerticalSpacing {
    Six,
    Four,
    Three,
    Twelve,
}

/// Basic T.61 section 3.3.3.4 page format selection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TeletexPageFormat {
    Vertical,
    Horizontal,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TeletexInitialCharacter {
    Space,
    Delete,
    /// ISO-IR 6 graphic, after its explicit G0 designation.
    Ir6(u8),
    /// One assigned Hiragana cell of ISO-IR 87 row 4 in two-byte G0.
    Ir87Hiragana(u8),
    /// One assigned Katakana cell of ISO-IR 87 row 5 in two-byte G0.
    Ir87Katakana(u8),
    /// One assigned Greek cell of ISO-IR 87 row 6 in two-byte G0.
    Ir87Greek(u8),
    /// One assigned Cyrillic cell of ISO-IR 87 row 7 in two-byte G0.
    Ir87Cyrillic(u8),
    /// One assigned box drawing cell of ISO-IR 87 row 8 in two-byte G0.
    Ir87BoxDrawing(u8),
    /// One assigned ideograph cell of ISO-IR 87 row 16 in two-byte G0.
    Ir87FirstKanji(u8),
    /// One assigned ideograph cell of ISO-IR 87 rows 17 through 84 in two-byte G0.
    Ir87Kanji { row: u8, cell: u8 },
    /// One assigned ISO-IR 87 symbol, digit or Latin cell in rows 1 through 3.
    Ir87NonKanji { row: u8, cell: u8 },
    /// One ISO-IR 168 graphic, distinct from the earlier registration 87.
    Ir168 { row: u8, cell: u8 },
    /// One assigned Hiragana cell of the ISO-IR 165 Chinese multibyte set.
    Ir165Hiragana(u8),
    /// One assigned Katakana cell of the ISO-IR 165 Chinese multibyte set.
    Ir165Katakana(u8),
    /// One assigned Greek cell of ISO-IR 165 row 6.
    Ir165Greek(u8),
    /// One assigned Cyrillic cell of ISO-IR 165 row 7.
    Ir165Cyrillic(u8),
    /// One assigned Pinyin or Zhuyin cell of ISO-IR 165 row 8.
    Ir165Row8(u8),
    /// One assigned line drawing cell of ISO-IR 165 row 9.
    Ir165Row9(u8),
    /// One assigned graphic cell of ISO-IR 165 row 10.
    Ir165Row10(u8),
    /// One assigned graphic cell of ISO-IR 165 row 11.
    Ir165Row11(u8),
    /// One source-visible graphic cell of ISO-IR 165 rows 12 through 19.
    Ir165Rows12To19 { row: u8, cell: u8 },
    /// One source-visible graphic cell of ISO-IR 165 rows 20 through 38.
    Ir165Rows20To38 { row: u8, cell: u8 },
    /// One assigned ISO-IR 150 Greek primary G0 graphic.
    Ir150(u8),
    /// One assigned ISO-IR 126 Greek right-hand G1 graphic.
    Ir126(u8),
    /// One assigned ISO-IR 144 Cyrillic right-hand G1 graphic.
    Ir144(u8),
    /// One assigned ISO-IR 153 basic Cyrillic right-hand G1 graphic.
    Ir153(u8),
    /// One assigned ISO-IR 164 Hebrew supplementary right-hand G1 graphic.
    Ir164(u8),
    Ir102(u8),
    /// ISO-IR 102 position 5/15, associated with a following graphic.
    Ir102NonSpacingUnderline,
    /// An assigned ISO-IR 103 G2 position in the initial right half.
    Ir103(u8),
    /// ISO-IR 103 column 4, associated with SPACE or a permitted Latin letter.
    Ir103NonSpacingDiacritic(u8),
    /// Assigned spacing graphic of ISO-IR 156 in G2.
    Ir156(u8),
    /// ISO-IR 156 mark associated with a permitted Latin letter or SPACE.
    Ir156NonSpacingDiacritic(u8),
    Ir106Format(TeletexFormatControl),
    Ir106Substitute,
    Ir107PartialLine(TeletexPartialLineControl),
    Ir107GraphicRendition(TeletexGraphicRendition),
    Ir107VerticalSpacing(TeletexVerticalSpacing),
    Ir107PageFormat(TeletexPageFormat),
    Ir107HorizontalSpacingDefault,
}

impl TeletexInitialCharacter {
    /// T.61 Table 1 Note 4 recommends this supplementary position to send '#'.
    pub const fn number_sign() -> Self { Self::Ir103(0xa6) }

    /// T.61 Table 1 Note 4 recommends this supplementary position to send '¤'.
    pub const fn currency_sign() -> Self { Self::Ir103(0xa8) }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TeletexInitialCandidate {
    pub characters: Vec<TeletexInitialCharacter>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TeletexInitialError {
    Invalid(String),
    /// ISO-IR 102 positions whose T.61 conditions are not yet resolved.
    ConditionalCharacter(u8),
    UnsupportedTransfer,
}

fn teletex_initial_character(byte: u8) -> Result<TeletexInitialCharacter, TeletexInitialError> {
    match byte {
        // ISO-IR 106, pages 2-3: these four C0 format effectors do not
        // designate or invoke another registered character set.
        0x08 => Ok(TeletexInitialCharacter::Ir106Format(TeletexFormatControl::Backspace)),
        0x0a => Ok(TeletexInitialCharacter::Ir106Format(TeletexFormatControl::LineFeed)),
        0x0c => Ok(TeletexInitialCharacter::Ir106Format(TeletexFormatControl::FormFeed)),
        0x0d => Ok(TeletexInitialCharacter::Ir106Format(TeletexFormatControl::CarriageReturn)),
        // ISO-IR 106, pages 2-3: SUB marks a character received in error.
        0x1a => Ok(TeletexInitialCharacter::Ir106Substitute),
        // ISO-IR 107, pages 2-3: PLD and PLU have a same-line pairing rule.
        0x8b => Ok(TeletexInitialCharacter::Ir107PartialLine(TeletexPartialLineControl::Down)),
        0x8c => Ok(TeletexInitialCharacter::Ir107PartialLine(TeletexPartialLineControl::Up)),
        b' ' => Ok(TeletexInitialCharacter::Space),
        0x7f => Ok(TeletexInitialCharacter::Delete),
        // T.61 Table 1 and sections 3.2.3.9 and 4.1.3.1(e): 5/15 is a
        // nonspacing underline associated with a later graphic.
        0x5f => Ok(TeletexInitialCharacter::Ir102NonSpacingUnderline),
        // T.61 Table 1 Note 4: received primary 2/3 and 2/4 represent
        // number sign and currency sign. Their IR102 identity remains
        // distinct from the recommended supplementary 10/6 and 10/8.
        0x23 | 0x24 => Ok(TeletexInitialCharacter::Ir102(byte)),
        // Six positions in the registered 94-position chart have no character.
        0x5c | 0x5e | 0x60 | 0x7b | 0x7d | 0x7e =>
            Err(TeletexInitialError::Invalid("Unassigned ISO-IR 102 position.".into())),
        0x21..=0x7e => Ok(TeletexInitialCharacter::Ir102(byte)),
        // ISO-IR 103, pages 2-3: these G2 positions are assigned in the
        // initial right half. The gaps in those columns have no character.
        0xa1..=0xa8 | 0xab | 0xb0..=0xb8 | 0xbb..=0xbf =>
            Ok(TeletexInitialCharacter::Ir103(byte)),
        0xa9 | 0xaa | 0xac..=0xaf | 0xb9 | 0xba =>
            Err(TeletexInitialError::Invalid("Unassigned ISO-IR 103 position.".into())),
        // ISO-IR 103 column 4: these positions modify a following graphic.
        0xc1..=0xc8 | 0xca | 0xcb | 0xcd..=0xcf =>
            Ok(TeletexInitialCharacter::Ir103NonSpacingDiacritic(byte)),
        0xc0 | 0xc9 | 0xcc | 0xd0..=0xdf =>
            Err(TeletexInitialError::Invalid("Unassigned ISO-IR 103 position.".into())),
        // ISO-IR 103, page 5: the assigned column 6 and 7 graphics are
        // single-byte G2 characters. Position 6/5 shall not be used and
        // position 7/15 has no registered graphic.
        0xe0..=0xe4 | 0xe6..=0xfe => Ok(TeletexInitialCharacter::Ir103(byte)),
        0xe5 => Err(TeletexInitialError::Invalid("Forbidden ISO-IR 103 position.".into())),
        0x1b | 0x80..=0xff => Err(TeletexInitialError::UnsupportedTransfer),
        _ => Err(TeletexInitialError::Invalid("TeletexString control byte.".into())),
    }
}

fn teletex_character_in_g0(
    byte: u8,
    g0: u8,
    g2: u8,
    g1: Option<u8>,
    gr: u8,
) -> Result<TeletexInitialCharacter, TeletexInitialError> {
    if gr == 1 && (0xa0..=0xff).contains(&byte) {
        match g1 {
            Some(126) if ir126_cell(byte) => Ok(TeletexInitialCharacter::Ir126(byte)),
            Some(144) if ir144_cell(byte) => Ok(TeletexInitialCharacter::Ir144(byte)),
            Some(153) if ir153_cell(byte) => Ok(TeletexInitialCharacter::Ir153(byte)),
            Some(164) if ir164_cell(byte) => Ok(TeletexInitialCharacter::Ir164(byte)),
            _ => Err(TeletexInitialError::Invalid("Unassigned G1 TeletexString graphic.".into())),
        }
    } else if g0 == 150 && (0x21..=0x7e).contains(&byte) {
        if byte == 0x52 {
            // The registration forbids sending 5/2 but requires a receiver to
            // interpret it as capital sigma at 5/3.
            Ok(TeletexInitialCharacter::Ir150(0x53))
        } else if ir150_cell(byte) {
            Ok(TeletexInitialCharacter::Ir150(byte))
        } else {
            Err(TeletexInitialError::Invalid("Unassigned ISO-IR 150 graphic.".into()))
        }
    } else if matches!(g0, 87 | 165 | 168) && (0x21..=0x7e).contains(&byte) {
        Err(TeletexInitialError::Invalid("Multibyte TeletexString graphic requires two bytes.".into()))
    } else if g0 == 6 && (0x21..=0x7e).contains(&byte) {
        Ok(TeletexInitialCharacter::Ir6(byte))
    } else if g2 == 156 && (0xa0..=0xff).contains(&byte) {
        if ir156_spacing_graphic(byte) {
            Ok(TeletexInitialCharacter::Ir156(byte))
        } else if ir156_diacritic(byte) {
            Ok(TeletexInitialCharacter::Ir156NonSpacingDiacritic(byte))
        } else {
            Err(TeletexInitialError::Invalid("Unassigned or unresolved ISO-IR 156 position.".into()))
        }
    } else {
        teletex_initial_character(byte)
    }
}

/// ISO-IR 156, pages 2-5: assigned spacing positions. Column 4 contains
/// nonspacing diacritics, whose associations need separate source work.
fn ir156_spacing_graphic(byte: u8) -> bool {
    matches!(byte,
        0xa0..=0xa3 | 0xa5 | 0xa7..=0xaf |
        0xb0..=0xbf |
        0xd0..=0xd7 | 0xdc..=0xdf |
        0xe0..=0xe4 | 0xe6..=0xef |
        0xf0..=0xff)
}

/// ISO-IR 156 column 4 contains the thirteen registered nonspacing marks.
fn ir156_diacritic(byte: u8) -> bool {
    matches!(byte, 0xc1..=0xc8 | 0xca..=0xcb | 0xcd..=0xcf)
}

/// ISO/IEC 6937:1994 section 8.3(b): these ten column-12 marks have a
/// separate-graphic form made by the mark followed by SPACE. Grave,
/// circumflex and tilde instead have primary-set single-byte forms.
fn ir156_space_diacritic(byte: u8) -> bool {
    matches!(byte, 0xc2 | 0xc5..=0xc8 | 0xca..=0xcb | 0xcd..=0xcf)
}

/// JIS X 0208-1983 / ISO-IR 87: row 4 has 83 Hiragana cells, 4/1..4/83.
fn ir87_hiragana_cell(byte: u8) -> bool {
    (0x21..=0x73).contains(&byte)
}

/// JIS X 0208-1983 / ISO-IR 87: row 5 has 86 Katakana cells, 5/1..5/86.
fn ir87_katakana_cell(byte: u8) -> bool {
    (0x21..=0x76).contains(&byte)
}

/// ISO-IR 165 code-table sections 1-5: row 4 assigns cells 1-83.
fn ir165_hiragana_cell(byte: u8) -> bool {
    (0x21..=0x73).contains(&byte)
}

/// ISO-IR 165 code-table sections 1-5: row 5 assigns cells 1-86.
fn ir165_katakana_cell(byte: u8) -> bool {
    (0x21..=0x76).contains(&byte)
}

/// ISO-IR 165 code-table pages 4-6: row 6 assigns 24 uppercase and 24 lowercase Greek cells.
fn ir165_greek_cell(byte: u8) -> bool {
    (0x21..=0x38).contains(&byte) || (0x41..=0x58).contains(&byte)
}

/// ISO-IR 165 code-table pages 4-7: row 7 assigns 33 uppercase and 33 lowercase Cyrillic cells.
fn ir165_cyrillic_cell(byte: u8) -> bool {
    (0x21..=0x41).contains(&byte) || (0x51..=0x71).contains(&byte)
}

/// ISO-IR 165 code-table pages 3-7: row 8 assigns 32 Pinyin and 37 Zhuyin cells.
fn ir165_row8_cell(byte: u8) -> bool {
    (0x21..=0x40).contains(&byte) || (0x45..=0x69).contains(&byte)
}

/// ISO-IR 165 code-table pages 3-7: row 9 assigns columns 1-18, 20-37,
/// 39-75 and 77-79 as line graphics.
fn ir165_row9_cell(byte: u8) -> bool {
    (0x21..=0x32).contains(&byte) || (0x34..=0x45).contains(&byte) ||
        (0x47..=0x6b).contains(&byte) || (0x6d..=0x6f).contains(&byte)
}

/// ISO-IR 165 code-table pages 3-7: row 10 assigns 91 source-visible cells.
fn ir165_row10_cell(byte: u8) -> bool {
    (0x21..=0x32).contains(&byte) || (0x34..=0x45).contains(&byte) ||
        (0x47..=0x6b).contains(&byte) || (0x6d..=0x7e).contains(&byte)
}

/// ISO-IR 165 code-table pages 3-7: row 11 assigns columns 1-18 and 20-32.
fn ir165_row11_cell(byte: u8) -> bool {
    (0x21..=0x32).contains(&byte) || (0x34..=0x40).contains(&byte)
}

/// ISO-IR 165 code-table pages 3-7: rows 12-19 assign 91 visible cells each.
fn ir165_rows12_to19_cell(row: u8, cell: u8) -> bool {
    (0x2c..=0x33).contains(&row) &&
        ((0x21..=0x32).contains(&cell) || (0x34..=0x45).contains(&cell) ||
         (0x47..=0x6b).contains(&cell) || (0x6d..=0x7e).contains(&cell))
}

/// ISO-IR 165 code-table pages 8-11: rows 20-38 show columns 1-18, 20-37, and 39-75.
fn ir165_rows20_to38_cell(row: u8, cell: u8) -> bool {
    (0x34..=0x46).contains(&row) &&
        ((0x21..=0x32).contains(&cell) || (0x34..=0x45).contains(&cell) ||
         (0x47..=0x6b).contains(&cell))
}

/// JIS X 0208-1983 / ISO-IR 87: row 6 has 24 uppercase and 24 lowercase Greek cells.
fn ir87_greek_cell(byte: u8) -> bool {
    (0x21..=0x38).contains(&byte) || (0x41..=0x58).contains(&byte)
}

/// JIS X 0208-1983 / ISO-IR 87: row 7 has 33 uppercase and 33 lowercase Cyrillic cells.
fn ir87_cyrillic_cell(byte: u8) -> bool {
    (0x21..=0x41).contains(&byte) || (0x51..=0x71).contains(&byte)
}

/// JIS X 0208-1983 / ISO-IR 87: row 8 has 32 assigned box drawing cells.
fn ir87_box_drawing_cell(byte: u8) -> bool {
    (0x21..=0x40).contains(&byte)
}

/// JIS X 0208-1983 / ISO-IR 87: row 16 assigns every cell, 16/1..16/94.
fn ir87_first_kanji_cell(byte: u8) -> bool {
    (0x21..=0x7e).contains(&byte)
}

/// ISO-IR 87 Kanji after row 16. Registration 168 adds 84/05 and 84/06;
/// neither belongs to the earlier ISO-IR 87 repertoire.
fn ir87_remaining_kanji_cell(row: u8, cell: u8) -> bool {
    match row {
        0x31..=0x4e | 0x50..=0x73 => (0x21..=0x7e).contains(&cell),
        0x4f => (0x21..=0x53).contains(&cell),
        0x74 => (0x21..=0x24).contains(&cell),
        _ => false,
    }
}

/// ISO-IR 87 rows 1 through 3. Every other position in these rows is vacant.
fn ir87_non_kanji_cell(row: u8, cell: u8) -> bool {
    match row {
        0x21 => (0x21..=0x7e).contains(&cell),
        0x22 => matches!(cell, 0x21..=0x2e | 0x3a..=0x41 | 0x4a..=0x50 |
                              0x5c..=0x6a | 0x72..=0x79 | 0x7e),
        0x23 => matches!(cell, 0x30..=0x39 | 0x41..=0x5a | 0x61..=0x7a),
        _ => false,
    }
}

/// ISO-IR 168 revises 87 by adding positions 84/05 and 84/06.
fn ir168_cell(row: u8, cell: u8) -> bool {
    ir87_non_kanji_cell(row, cell)
        || matches!(row, 0x24 if ir87_hiragana_cell(cell))
        || matches!(row, 0x25 if ir87_katakana_cell(cell))
        || matches!(row, 0x26 if ir87_greek_cell(cell))
        || matches!(row, 0x27 if ir87_cyrillic_cell(cell))
        || matches!(row, 0x28 if ir87_box_drawing_cell(cell))
        || matches!(row, 0x30 if ir87_first_kanji_cell(cell))
        || ir87_remaining_kanji_cell(row, cell)
        || matches!((row, cell), (0x74, 0x25 | 0x26))
}

/// ISO-IR 150 pages 2-5: 90 assigned primary graphics in the 94-position G0 set.
/// Position 5/2 shall not be sent; 5/10, 6/0 and 7/10 are vacant.
fn ir150_cell(byte: u8) -> bool {
    (0x21..=0x7e).contains(&byte) && !matches!(byte, 0x52 | 0x5a | 0x60 | 0x7a)
}

/// ISO-IR 126 pages 2-5: 90 assigned graphics in the 96-position right half.
fn ir126_cell(byte: u8) -> bool {
    (0xa0..=0xff).contains(&byte) && !matches!(byte, 0xa4 | 0xa5 | 0xaa | 0xae | 0xd2 | 0xff)
}

/// ISO-IR 144 pages 1-4: 95 Cyrillic right-hand graphics occupy 10/1 through 15/15.
fn ir144_cell(byte: u8) -> bool {
    (0xa1..=0xff).contains(&byte)
}

/// ISO-IR 153 pages 2-5: 68 assigned right-hand positions; all others shall not be used.
fn ir153_cell(byte: u8) -> bool {
    matches!(byte, 0xa0 | 0xa1 | 0xad | 0xf1) || (0xb0..=0xef).contains(&byte)
}

/// ISO-IR 164 pages 2-5: 27 assigned Hebrew graphics occupy 14/0 through 15/10.
fn ir164_cell(byte: u8) -> bool {
    (0xe0..=0xfa).contains(&byte)
}

/// An IR107 partial-line start must meet the opposite function later on the
/// same line, without repeating the starting function in between.
fn validate_teletex_partial_lines(
    characters: &[TeletexInitialCharacter],
) -> Result<(), TeletexInitialError> {
    let mut pending = None;
    for character in characters {
        match character {
            TeletexInitialCharacter::Ir107PartialLine(control) => match pending {
                None => pending = Some(*control),
                Some(start) if start != *control => pending = None,
                Some(_) => return Err(TeletexInitialError::Invalid(
                    "Repeated TeletexString partial-line start.".into())),
            },
            TeletexInitialCharacter::Ir106Format(
                TeletexFormatControl::LineFeed |
                TeletexFormatControl::FormFeed |
                TeletexFormatControl::CarriageReturn,
            ) if pending.is_some() => return Err(TeletexInitialError::Invalid(
                "TeletexString partial-line pair crosses a line or page.".into())),
            _ => {}
        }
    }
    if pending.is_some() {
        return Err(TeletexInitialError::Invalid(
            "Unmatched TeletexString partial-line start.".into()));
    }
    Ok(())
}

/// T.61 section 3.3.2 permits a form feed only in an immediate CR/FF or
/// FF/CR pair. A CR can also occur alone, and LF retains its own vertical
/// movement; neither is consumed to justify two form feeds.
fn validate_teletex_form_feeds(
    characters: &[TeletexInitialCharacter],
) -> Result<(), TeletexInitialError> {
    let cr = TeletexInitialCharacter::Ir106Format(TeletexFormatControl::CarriageReturn);
    let ff = TeletexInitialCharacter::Ir106Format(TeletexFormatControl::FormFeed);
    let mut index = 0;
    while index < characters.len() {
        if index + 1 < characters.len()
            && ((characters[index] == cr && characters[index + 1] == ff)
                || (characters[index] == ff && characters[index + 1] == cr))
        {
            index += 2;
        } else if characters[index] == ff {
            return Err(TeletexInitialError::Invalid(
                "TeletexString form feed requires adjacent carriage return.".into()));
        } else {
            index += 1;
        }
    }
    Ok(())
}

/// T.61 permits controls between a nonspacing underline and the graphic to
/// which it applies. SPACE is a graphic here; DELETE is not.
fn validate_teletex_underlines(
    characters: &[TeletexInitialCharacter],
) -> Result<(), TeletexInitialError> {
    let mut pending = false;
    for character in characters {
        match character {
            TeletexInitialCharacter::Ir102NonSpacingUnderline if pending =>
                return Err(TeletexInitialError::Invalid(
                    "Repeated TeletexString nonspacing underline.".into())),
            TeletexInitialCharacter::Ir102NonSpacingUnderline => pending = true,
            TeletexInitialCharacter::Space |
            TeletexInitialCharacter::Ir6(_) |
            TeletexInitialCharacter::Ir87Hiragana(_) |
            TeletexInitialCharacter::Ir87Katakana(_) |
            TeletexInitialCharacter::Ir87Greek(_) |
            TeletexInitialCharacter::Ir87Cyrillic(_) |
            TeletexInitialCharacter::Ir87BoxDrawing(_) |
            TeletexInitialCharacter::Ir87FirstKanji(_) |
            TeletexInitialCharacter::Ir87Kanji { .. } |
            TeletexInitialCharacter::Ir87NonKanji { .. } |
            TeletexInitialCharacter::Ir168 { .. } |
            TeletexInitialCharacter::Ir165Hiragana(_) |
            TeletexInitialCharacter::Ir165Katakana(_) |
            TeletexInitialCharacter::Ir165Greek(_) |
            TeletexInitialCharacter::Ir165Cyrillic(_) |
            TeletexInitialCharacter::Ir165Row8(_) |
            TeletexInitialCharacter::Ir165Row9(_) |
            TeletexInitialCharacter::Ir165Row10(_) |
            TeletexInitialCharacter::Ir165Row11(_) |
            TeletexInitialCharacter::Ir165Rows12To19 { .. } |
            TeletexInitialCharacter::Ir165Rows20To38 { .. } |
            TeletexInitialCharacter::Ir150(_) |
            TeletexInitialCharacter::Ir126(_) |
            TeletexInitialCharacter::Ir144(_) |
            TeletexInitialCharacter::Ir153(_) |
            TeletexInitialCharacter::Ir164(_) |
            TeletexInitialCharacter::Ir102(_) |
            TeletexInitialCharacter::Ir103(_) |
            TeletexInitialCharacter::Ir156(_) => pending = false,
            TeletexInitialCharacter::Delete if pending =>
                return Err(TeletexInitialError::Invalid(
                    "TeletexString underline cannot apply to DELETE.".into())),
            _ => {}
        }
    }
    if pending {
        return Err(TeletexInitialError::Invalid(
            "Unassociated TeletexString nonspacing underline.".into()));
    }
    Ok(())
}

/// T.61 Annex B Figure B-1 and ISO/IEC 6937:1994 Table 4 define these
/// combinations in their basic Latin repertoires.
/// The three asymmetric cells are acute g, dot-above I and cedilla G.
fn teletex_diacritic_letter(mark: u8, letter: u8) -> bool {
    match mark {
        0xc1 => b"AaEeIiOoUu".contains(&letter),
        0xc2 => b"AaCcEegIiLlNnOoRrSsUuYyZz".contains(&letter),
        0xc3 => b"AaCcEeGgHhIiJjOoSsUuWwYy".contains(&letter),
        0xc4 => b"AaIiNnOoUu".contains(&letter),
        0xc5 => b"AaEeIiOoUu".contains(&letter),
        0xc6 => b"AaGgUu".contains(&letter),
        0xc7 => b"CcEeGgIZz".contains(&letter),
        0xc8 => b"AaEeIiOoUuYy".contains(&letter),
        0xca => b"AaUu".contains(&letter),
        0xcb => b"CcGKkLlNnRrSsTt".contains(&letter),
        0xcd => b"OoUu".contains(&letter),
        0xce => b"AaEeIiUu".contains(&letter),
        0xcf => b"CcDdEeLlNnRrSsTtZz".contains(&letter),
        _ => false,
    }
}

/// T.61 section 4.1.3.1(b,d) and ISO/IEC 6937:1994 sections 8.2.2 and 8.3
/// require an immediately following permitted basic Latin letter, or SPACE
/// for marks with a registered separate-graphic form.
fn validate_teletex_diacritic_associations(
    characters: &[TeletexInitialCharacter],
) -> Result<(), TeletexInitialError> {
    for pair in characters.windows(2) {
        if let TeletexInitialCharacter::Ir156NonSpacingDiacritic(mark) = pair[0] {
            if !(ir156_space_diacritic(mark) && pair[1] == TeletexInitialCharacter::Space)
                && !matches!(pair[1], TeletexInitialCharacter::Ir102(letter)
                    if teletex_diacritic_letter(mark, letter)) {
                return Err(TeletexInitialError::Invalid(
                    "Undefined ISO-IR 156 diacritic association.".into()));
            }
        }
        if let TeletexInitialCharacter::Ir103NonSpacingDiacritic(mark) = pair[0] {
            if pair[1] != TeletexInitialCharacter::Space
                && !matches!(pair[1], TeletexInitialCharacter::Ir102(letter)
                    if teletex_diacritic_letter(mark, letter)) {
                return Err(TeletexInitialError::Invalid(
                    "Undefined TeletexString diacritic association.".into()));
            }
        }
    }
    if matches!(characters.last(), Some(TeletexInitialCharacter::Ir103NonSpacingDiacritic(_) |
                                       TeletexInitialCharacter::Ir156NonSpacingDiacritic(_))) {
        return Err(TeletexInitialError::Invalid(
            "Unassociated TeletexString diacritic.".into()));
    }
    Ok(())
}

/// Encode source-established G0/G1/G2 graphics and nonshifting controls from
/// the Teletex initial state, with registered designations and right shifts.
/// The T61String alias names the same ASN.1 type; this candidate
/// does not admit schema values.
pub fn encode_teletex_initial_candidate(
    value: &TeletexInitialCandidate,
) -> Result<Vec<u8>, TeletexInitialError> {
    if value.characters.len() > MAX_VALUE_BYTES {
        return Err(TeletexInitialError::Invalid("TeletexString value limit exceeded.".into()));
    }
    validate_teletex_partial_lines(&value.characters)?;
    validate_teletex_form_feeds(&value.characters)?;
    validate_teletex_underlines(&value.characters)?;
    validate_teletex_diacritic_associations(&value.characters)?;
    let mut contents = Vec::new();
    contents.try_reserve_exact(value.characters.len())
        .map_err(|_| TeletexInitialError::Invalid("TeletexString allocation failed.".into()))?;
    let mut g0 = 102;
    let mut g1 = None;
    let mut g2 = 103;
    let mut gr = 2;
    for character in &value.characters {
        let page_or_horizontal_spacing = match character {
            TeletexInitialCharacter::Ir107PageFormat(TeletexPageFormat::Vertical) =>
                Some((b'0', b'J')),
            TeletexInitialCharacter::Ir107PageFormat(TeletexPageFormat::Horizontal) =>
                Some((b'1', b'J')),
            TeletexInitialCharacter::Ir107HorizontalSpacingDefault => Some((b'0', b'K')),
            _ => None,
        };
        if let Some((parameter, final_byte)) = page_or_horizontal_spacing {
            if contents.len().checked_add(4).filter(|&n| n <= MAX_VALUE_BYTES).is_none() {
                return Err(TeletexInitialError::Invalid("TeletexString value limit exceeded.".into()));
            }
            contents.try_reserve(4).map_err(|_| TeletexInitialError::Invalid(
                "TeletexString allocation failed.".into()))?;
            contents.extend_from_slice(&[0x9b, parameter, 0x20, final_byte]);
            continue;
        }
        if let TeletexInitialCharacter::Ir107VerticalSpacing(spacing) = character {
            let parameter = match spacing {
                TeletexVerticalSpacing::Six => b'0',
                TeletexVerticalSpacing::Four => b'1',
                TeletexVerticalSpacing::Three => b'2',
                TeletexVerticalSpacing::Twelve => b'3',
            };
            if contents.len().checked_add(4).filter(|&n| n <= MAX_VALUE_BYTES).is_none() {
                return Err(TeletexInitialError::Invalid("TeletexString value limit exceeded.".into()));
            }
            contents.try_reserve(4).map_err(|_| TeletexInitialError::Invalid(
                "TeletexString allocation failed.".into()))?;
            contents.extend_from_slice(&[0x9b, parameter, 0x20, b'L']);
            continue;
        }
        if let TeletexInitialCharacter::Ir107GraphicRendition(rendition) = character {
            let parameter = match rendition {
                TeletexGraphicRendition::Default => b'0',
                TeletexGraphicRendition::Underline => b'4',
            };
            if contents.len().checked_add(3).filter(|&n| n <= MAX_VALUE_BYTES).is_none() {
                return Err(TeletexInitialError::Invalid("TeletexString value limit exceeded.".into()));
            }
            contents.try_reserve(3).map_err(|_| TeletexInitialError::Invalid(
                "TeletexString allocation failed.".into()))?;
            contents.extend_from_slice(&[0x9b, parameter, b'm']);
            continue;
        }
        let needed_g0 = match character {
            TeletexInitialCharacter::Ir6(_) => Some(6),
            TeletexInitialCharacter::Ir87Hiragana(_) |
            TeletexInitialCharacter::Ir87Katakana(_) |
            TeletexInitialCharacter::Ir87Greek(_) |
            TeletexInitialCharacter::Ir87Cyrillic(_) |
            TeletexInitialCharacter::Ir87BoxDrawing(_) |
            TeletexInitialCharacter::Ir87FirstKanji(_) |
            TeletexInitialCharacter::Ir87Kanji { .. } |
            TeletexInitialCharacter::Ir87NonKanji { .. } => Some(87),
            TeletexInitialCharacter::Ir168 { .. } => Some(168),
            TeletexInitialCharacter::Ir165Hiragana(_) |
            TeletexInitialCharacter::Ir165Katakana(_) |
            TeletexInitialCharacter::Ir165Greek(_) |
            TeletexInitialCharacter::Ir165Cyrillic(_) |
            TeletexInitialCharacter::Ir165Row8(_) |
            TeletexInitialCharacter::Ir165Row9(_) |
            TeletexInitialCharacter::Ir165Row10(_) |
            TeletexInitialCharacter::Ir165Row11(_) |
            TeletexInitialCharacter::Ir165Rows12To19 { .. } |
            TeletexInitialCharacter::Ir165Rows20To38 { .. } => Some(165),
            TeletexInitialCharacter::Ir150(_) => Some(150),
            TeletexInitialCharacter::Ir102(_) |
            TeletexInitialCharacter::Ir102NonSpacingUnderline => Some(102),
            _ => None,
        };
        if let Some(needed) = needed_g0 {
            if needed != g0 {
                let designation: &[u8] = match needed {
                    6 => &[0x1b, 0x28, 0x42],
                    87 => &[0x1b, 0x24, 0x42],
                    168 => &[0x1b, 0x26, 0x40, 0x1b, 0x24, 0x42],
                    165 => &[0x1b, 0x24, 0x28, 0x45],
                    150 => &[0x1b, 0x28, 0x21, 0x40],
                    _ => &[0x1b, 0x28, 0x40],
                };
                if contents.len().checked_add(designation.len()).filter(|&n| n <= MAX_VALUE_BYTES).is_none() {
                    return Err(TeletexInitialError::Invalid("TeletexString value limit exceeded.".into()));
                }
                contents.try_reserve(designation.len()).map_err(|_| TeletexInitialError::Invalid(
                    "TeletexString allocation failed.".into()))?;
                contents.extend_from_slice(designation);
                g0 = needed;
            }
        }
        let needed_g1 = match character {
            TeletexInitialCharacter::Ir126(_) => Some(126),
            TeletexInitialCharacter::Ir144(_) => Some(144),
            TeletexInitialCharacter::Ir153(_) => Some(153),
            TeletexInitialCharacter::Ir164(_) => Some(164),
            _ => None,
        };
        if let Some(needed) = needed_g1 {
            if g1 != Some(needed) {
                if contents.len().checked_add(3).filter(|&n| n <= MAX_VALUE_BYTES).is_none() {
                    return Err(TeletexInitialError::Invalid("TeletexString value limit exceeded.".into()));
                }
                contents.try_reserve(3).map_err(|_| TeletexInitialError::Invalid(
                    "TeletexString allocation failed.".into()))?;
                let designation = match needed {
                    126 => &[0x1b, 0x2d, 0x46],
                    144 => &[0x1b, 0x2d, 0x4c],
                    153 => &[0x1b, 0x2d, 0x4f],
                    _ => &[0x1b, 0x2d, 0x53],
                };
                contents.extend_from_slice(designation);
                g1 = Some(needed);
            }
            if gr != 1 {
                if contents.len().checked_add(2).filter(|&n| n <= MAX_VALUE_BYTES).is_none() {
                    return Err(TeletexInitialError::Invalid("TeletexString value limit exceeded.".into()));
                }
                contents.try_reserve(2).map_err(|_| TeletexInitialError::Invalid(
                    "TeletexString allocation failed.".into()))?;
                contents.extend_from_slice(&[0x1b, 0x7e]);
                gr = 1;
            }
        }
        let needed_g2 = match character {
            TeletexInitialCharacter::Ir156(_) |
            TeletexInitialCharacter::Ir156NonSpacingDiacritic(_) => Some(156),
            TeletexInitialCharacter::Ir103(_) |
            TeletexInitialCharacter::Ir103NonSpacingDiacritic(_) => Some(103),
            _ => None,
        };
        if let Some(needed) = needed_g2 {
            if needed != g2 {
                if contents.len().checked_add(3).filter(|&n| n <= MAX_VALUE_BYTES).is_none() {
                    return Err(TeletexInitialError::Invalid("TeletexString value limit exceeded.".into()));
                }
                contents.try_reserve(3).map_err(|_| TeletexInitialError::Invalid(
                    "TeletexString allocation failed.".into()))?;
                contents.extend_from_slice(if needed == 156 { &[0x1b, 0x2e, 0x52] } else { &[0x1b, 0x2a, 0x7e] });
                g2 = needed;
            }
            if gr != 2 {
                if contents.len().checked_add(2).filter(|&n| n <= MAX_VALUE_BYTES).is_none() {
                    return Err(TeletexInitialError::Invalid("TeletexString value limit exceeded.".into()));
                }
                contents.try_reserve(2).map_err(|_| TeletexInitialError::Invalid(
                    "TeletexString allocation failed.".into()))?;
                contents.extend_from_slice(&[0x1b, 0x7d]);
                gr = 2;
            }
        }
        if let TeletexInitialCharacter::Ir87Hiragana(cell) |
               TeletexInitialCharacter::Ir87Katakana(cell) |
               TeletexInitialCharacter::Ir87Greek(cell) |
               TeletexInitialCharacter::Ir87Cyrillic(cell) |
                TeletexInitialCharacter::Ir87BoxDrawing(cell) |
                TeletexInitialCharacter::Ir87FirstKanji(cell) = character {
            let row = if matches!(character, TeletexInitialCharacter::Ir87Hiragana(_)) {
                if !ir87_hiragana_cell(*cell) {
                    return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 87 Hiragana cell.".into()));
                }
                0x24
            } else if matches!(character, TeletexInitialCharacter::Ir87Katakana(_)) {
                if !ir87_katakana_cell(*cell) {
                    return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 87 Katakana cell.".into()));
                }
                0x25
            } else if matches!(character, TeletexInitialCharacter::Ir87Greek(_)) {
                if !ir87_greek_cell(*cell) {
                    return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 87 Greek cell.".into()));
                }
                0x26
            } else if matches!(character, TeletexInitialCharacter::Ir87Cyrillic(_)) {
                if !ir87_cyrillic_cell(*cell) {
                    return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 87 Cyrillic cell.".into()));
                }
                0x27
            } else if matches!(character, TeletexInitialCharacter::Ir87BoxDrawing(_)) {
                if !ir87_box_drawing_cell(*cell) {
                    return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 87 box drawing cell.".into()));
                }
                0x28
            } else {
                if !ir87_first_kanji_cell(*cell) {
                    return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 87 first Kanji cell.".into()));
                }
                0x30
            };
            if contents.len().checked_add(2).filter(|&n| n <= MAX_VALUE_BYTES).is_none() {
                return Err(TeletexInitialError::Invalid("TeletexString value limit exceeded.".into()));
            }
            contents.try_reserve(2).map_err(|_| TeletexInitialError::Invalid(
                "TeletexString allocation failed.".into()))?;
            contents.extend_from_slice(&[row, *cell]);
            continue;
        }
        if let TeletexInitialCharacter::Ir87Kanji { row, cell } = character {
            if !ir87_remaining_kanji_cell(*row, *cell) {
                return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 87 Kanji cell.".into()));
            }
            if contents.len().checked_add(2).filter(|&n| n <= MAX_VALUE_BYTES).is_none() {
                return Err(TeletexInitialError::Invalid("TeletexString value limit exceeded.".into()));
            }
            contents.try_reserve(2).map_err(|_| TeletexInitialError::Invalid(
                "TeletexString allocation failed.".into()))?;
            contents.extend_from_slice(&[*row, *cell]);
            continue;
        }
        if let TeletexInitialCharacter::Ir87NonKanji { row, cell } = character {
            if !ir87_non_kanji_cell(*row, *cell) {
                return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 87 non-Kanji cell.".into()));
            }
            if contents.len().checked_add(2).filter(|&n| n <= MAX_VALUE_BYTES).is_none() {
                return Err(TeletexInitialError::Invalid("TeletexString value limit exceeded.".into()));
            }
            contents.try_reserve(2).map_err(|_| TeletexInitialError::Invalid(
                "TeletexString allocation failed.".into()))?;
            contents.extend_from_slice(&[*row, *cell]);
            continue;
        }
        if let TeletexInitialCharacter::Ir168 { row, cell } = character {
            if !ir168_cell(*row, *cell) {
                return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 168 graphic.".into()));
            }
            if contents.len().checked_add(2).filter(|&n| n <= MAX_VALUE_BYTES).is_none() {
                return Err(TeletexInitialError::Invalid("TeletexString value limit exceeded.".into()));
            }
            contents.try_reserve(2).map_err(|_| TeletexInitialError::Invalid(
                "TeletexString allocation failed.".into()))?;
            contents.extend_from_slice(&[*row, *cell]);
            continue;
        }
        if let TeletexInitialCharacter::Ir165Hiragana(cell) |
               TeletexInitialCharacter::Ir165Katakana(cell) |
               TeletexInitialCharacter::Ir165Greek(cell) |
               TeletexInitialCharacter::Ir165Cyrillic(cell) |
               TeletexInitialCharacter::Ir165Row8(cell) |
               TeletexInitialCharacter::Ir165Row9(cell) |
               TeletexInitialCharacter::Ir165Row10(cell) |
               TeletexInitialCharacter::Ir165Row11(cell) = character {
            let row = if matches!(character, TeletexInitialCharacter::Ir165Hiragana(_)) {
                if !ir165_hiragana_cell(*cell) {
                    return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 165 Hiragana cell.".into()));
                }
                0x24
            } else if matches!(character, TeletexInitialCharacter::Ir165Katakana(_)) {
                if !ir165_katakana_cell(*cell) {
                    return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 165 Katakana cell.".into()));
                }
                0x25
            } else if matches!(character, TeletexInitialCharacter::Ir165Greek(_)) {
                if !ir165_greek_cell(*cell) {
                    return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 165 Greek cell.".into()));
                }
                0x26
            } else if matches!(character, TeletexInitialCharacter::Ir165Cyrillic(_)) {
                if !ir165_cyrillic_cell(*cell) {
                    return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 165 Cyrillic cell.".into()));
                }
                0x27
            } else if matches!(character, TeletexInitialCharacter::Ir165Row8(_)) {
                if !ir165_row8_cell(*cell) {
                    return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 165 row-8 cell.".into()));
                }
                0x28
            } else if matches!(character, TeletexInitialCharacter::Ir165Row9(_)) {
                if !ir165_row9_cell(*cell) {
                    return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 165 row-9 cell.".into()));
                }
                0x29
            } else if matches!(character, TeletexInitialCharacter::Ir165Row10(_)) {
                if !ir165_row10_cell(*cell) {
                    return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 165 row-10 cell.".into()));
                }
                0x2a
            } else {
                if !ir165_row11_cell(*cell) {
                    return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 165 row-11 cell.".into()));
                }
                0x2b
            };
            if contents.len().checked_add(2).filter(|&n| n <= MAX_VALUE_BYTES).is_none() {
                return Err(TeletexInitialError::Invalid("TeletexString value limit exceeded.".into()));
            }
            contents.try_reserve(2).map_err(|_| TeletexInitialError::Invalid(
                "TeletexString allocation failed.".into()))?;
            contents.extend_from_slice(&[row, *cell]);
            continue;
        }
        if let TeletexInitialCharacter::Ir165Rows12To19 { row, cell } = character {
            if !ir165_rows12_to19_cell(*row, *cell) {
                return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 165 rows 12-19 cell.".into()));
            }
            if contents.len().checked_add(2).filter(|&n| n <= MAX_VALUE_BYTES).is_none() {
                return Err(TeletexInitialError::Invalid("TeletexString value limit exceeded.".into()));
            }
            contents.try_reserve(2).map_err(|_| TeletexInitialError::Invalid(
                "TeletexString allocation failed.".into()))?;
            contents.extend_from_slice(&[*row, *cell]);
            continue;
        }
        if let TeletexInitialCharacter::Ir165Rows20To38 { row, cell } = character {
            if !ir165_rows20_to38_cell(*row, *cell) {
                return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 165 rows 20-38 cell.".into()));
            }
            if contents.len().checked_add(2).filter(|&n| n <= MAX_VALUE_BYTES).is_none() {
                return Err(TeletexInitialError::Invalid("TeletexString value limit exceeded.".into()));
            }
            contents.try_reserve(2).map_err(|_| TeletexInitialError::Invalid(
                "TeletexString allocation failed.".into()))?;
            contents.extend_from_slice(&[*row, *cell]);
            continue;
        }
        let byte = match character {
            TeletexInitialCharacter::Space => b' ',
            TeletexInitialCharacter::Delete => 0x7f,
            TeletexInitialCharacter::Ir6(byte) => *byte,
            TeletexInitialCharacter::Ir87Hiragana(_) |
            TeletexInitialCharacter::Ir87Katakana(_) |
            TeletexInitialCharacter::Ir87Greek(_) |
            TeletexInitialCharacter::Ir87Cyrillic(_) |
            TeletexInitialCharacter::Ir87BoxDrawing(_) |
            TeletexInitialCharacter::Ir87FirstKanji(_) |
            TeletexInitialCharacter::Ir87Kanji { .. } |
            TeletexInitialCharacter::Ir87NonKanji { .. } => unreachable!(),
            TeletexInitialCharacter::Ir168 { .. } => unreachable!(),
            TeletexInitialCharacter::Ir165Hiragana(_) |
            TeletexInitialCharacter::Ir165Katakana(_) |
            TeletexInitialCharacter::Ir165Greek(_) |
            TeletexInitialCharacter::Ir165Cyrillic(_) |
            TeletexInitialCharacter::Ir165Row8(_) |
            TeletexInitialCharacter::Ir165Row9(_) |
            TeletexInitialCharacter::Ir165Row10(_) |
            TeletexInitialCharacter::Ir165Row11(_) |
            TeletexInitialCharacter::Ir165Rows12To19 { .. } |
            TeletexInitialCharacter::Ir165Rows20To38 { .. } => unreachable!(),
            TeletexInitialCharacter::Ir150(byte) => *byte,
            TeletexInitialCharacter::Ir126(byte) => *byte,
            TeletexInitialCharacter::Ir144(byte) => *byte,
            TeletexInitialCharacter::Ir153(byte) => *byte,
            TeletexInitialCharacter::Ir164(byte) => *byte,
            TeletexInitialCharacter::Ir102(byte) => *byte,
            TeletexInitialCharacter::Ir102NonSpacingUnderline => 0x5f,
            TeletexInitialCharacter::Ir103(byte) => *byte,
            TeletexInitialCharacter::Ir103NonSpacingDiacritic(byte) => *byte,
            TeletexInitialCharacter::Ir156(byte) => *byte,
            TeletexInitialCharacter::Ir156NonSpacingDiacritic(byte) => *byte,
            TeletexInitialCharacter::Ir106Format(control) => match control {
                TeletexFormatControl::Backspace => 0x08,
                TeletexFormatControl::LineFeed => 0x0a,
                TeletexFormatControl::FormFeed => 0x0c,
                TeletexFormatControl::CarriageReturn => 0x0d,
            },
            TeletexInitialCharacter::Ir106Substitute => 0x1a,
            TeletexInitialCharacter::Ir107PartialLine(control) => match control {
                TeletexPartialLineControl::Down => 0x8b,
                TeletexPartialLineControl::Up => 0x8c,
            },
            TeletexInitialCharacter::Ir107GraphicRendition(_) => unreachable!(),
            TeletexInitialCharacter::Ir107VerticalSpacing(_) => unreachable!(),
            TeletexInitialCharacter::Ir107PageFormat(_) => unreachable!(),
            TeletexInitialCharacter::Ir107HorizontalSpacingDefault => unreachable!(),
        };
        if teletex_character_in_g0(byte, g0, g2, g1, gr)? != *character {
            return Err(TeletexInitialError::Invalid("Invalid registered TeletexString identity.".into()));
        }
        if contents.len() == MAX_VALUE_BYTES {
            return Err(TeletexInitialError::Invalid("TeletexString value limit exceeded.".into()));
        }
        contents.push(byte);
    }
    encode(TELETEX_STRING_TAG, &contents).map_err(TeletexInitialError::Invalid)
}

pub fn teletex_initial_candidate_value(
    tlv: Tlv<'_>,
) -> Result<TeletexInitialCandidate, TeletexInitialError> {
    if tlv.tag != TELETEX_STRING_TAG {
        return Err(TeletexInitialError::Invalid("Expected primitive DER TeletexString.".into()));
    }
    let mut characters = Vec::new();
    characters.try_reserve_exact(tlv.value.len())
        .map_err(|_| TeletexInitialError::Invalid("TeletexString allocation failed.".into()))?;
    let mut g0 = 102;
    let mut g1 = None;
    let mut g2 = 103;
    let mut gr = 2;
    let mut designation_waiting_for_graphic = None;
    let mut index = 0;
    while index < tlv.value.len() {
        let byte = tlv.value[index];
        if byte == 0x9b {
            if designation_waiting_for_graphic.is_some() {
                return Err(TeletexInitialError::Invalid("Unused TeletexString designation.".into()));
            }
            let page_or_horizontal_spacing = match tlv.value.get(index..index + 4) {
                Some([0x9b, b'0', 0x20, b'J']) =>
                    Some((TeletexInitialCharacter::Ir107PageFormat(TeletexPageFormat::Vertical), 4)),
                Some([0x9b, b'1', 0x20, b'J']) =>
                    Some((TeletexInitialCharacter::Ir107PageFormat(TeletexPageFormat::Horizontal), 4)),
                Some([0x9b, b'0', 0x20, b'K']) =>
                    Some((TeletexInitialCharacter::Ir107HorizontalSpacingDefault, 4)),
                _ if tlv.value.get(index..index + 3) == Some(&[0x9b, 0x20, b'J']) =>
                    Some((TeletexInitialCharacter::Ir107PageFormat(TeletexPageFormat::Vertical), 3)),
                _ if tlv.value.get(index..index + 3) == Some(&[0x9b, 0x20, b'K']) =>
                    Some((TeletexInitialCharacter::Ir107HorizontalSpacingDefault, 3)),
                _ => None,
            };
            if let Some((control, length)) = page_or_horizontal_spacing {
                characters.push(control);
                index += length;
                continue;
            }
            let vertical_spacing = match tlv.value.get(index..index + 4) {
                Some([0x9b, b'0', 0x20, b'L']) => Some((TeletexVerticalSpacing::Six, 4)),
                Some([0x9b, b'1', 0x20, b'L']) => Some((TeletexVerticalSpacing::Four, 4)),
                Some([0x9b, b'2', 0x20, b'L']) => Some((TeletexVerticalSpacing::Three, 4)),
                Some([0x9b, b'3', 0x20, b'L']) => Some((TeletexVerticalSpacing::Twelve, 4)),
                _ if tlv.value.get(index..index + 3) == Some(&[0x9b, 0x20, b'L']) =>
                    Some((TeletexVerticalSpacing::Six, 3)),
                _ => None,
            };
            if let Some((spacing, length)) = vertical_spacing {
                characters.push(TeletexInitialCharacter::Ir107VerticalSpacing(spacing));
                index += length;
                continue;
            }
            let (rendition, length) = match tlv.value.get(index..index + 3) {
                Some([0x9b, b'0', b'm']) => (TeletexGraphicRendition::Default, 3),
                Some([0x9b, b'4', b'm']) => (TeletexGraphicRendition::Underline, 3),
                _ if tlv.value.get(index..index + 2) == Some(&[0x9b, b'm']) =>
                    (TeletexGraphicRendition::Default, 2),
                _ => return Err(TeletexInitialError::Invalid(
                    "Unsupported ISO-IR 107 graphic rendition sequence.".into())),
            };
            characters.push(TeletexInitialCharacter::Ir107GraphicRendition(rendition));
            index += length;
            continue;
        }
        if byte == 0x1b {
            if let Some(&shift) = tlv.value.get(index + 1) {
                if matches!(shift, 0x7d | 0x7e) {
                    let target = if shift == 0x7e { 1 } else { 2 };
                    if (target == 1 && g1.is_none()) || gr == target ||
                       matches!(designation_waiting_for_graphic, Some(register) if register != target) {
                        return Err(TeletexInitialError::Invalid("Inapplicable TeletexString right shift.".into()));
                    }
                    gr = target;
                    designation_waiting_for_graphic = Some(target);
                    index += 2;
                    continue;
                }
            }
            if designation_waiting_for_graphic.is_some() {
                return Err(TeletexInitialError::Invalid("Unused TeletexString designation.".into()));
            }
            let designation_len = if tlv.value.get(index..index + 3) == Some(&[0x1b, 0x26, 0x40]) {
                6
            } else if matches!(tlv.value.get(index..index + 3),
                               Some([0x1b, 0x28, 0x21] | [0x1b, 0x24, 0x28])) {
                4
            } else {
                3
            };
            let sequence = tlv.value.get(index..index + designation_len)
                .ok_or(TeletexInitialError::UnsupportedTransfer)?;
            let (register, new_set) = match sequence {
                [0x1b, 0x28, 0x42] => (0, 6),
                [0x1b, 0x28, 0x40] => (0, 102),
                [0x1b, 0x24, 0x42] => (0, 87),
                [0x1b, 0x26, 0x40, 0x1b, 0x24, 0x42] => (0, 168),
                [0x1b, 0x24, 0x28, 0x45] => (0, 165),
                [0x1b, 0x28, 0x21, 0x40] => (0, 150),
                [0x1b, 0x2d, 0x46] => (1, 126),
                [0x1b, 0x2d, 0x4c] => (1, 144),
                [0x1b, 0x2d, 0x4f] => (1, 153),
                [0x1b, 0x2d, 0x53] => (1, 164),
                [0x1b, 0x2e, 0x52] => (2, 156),
                [0x1b, 0x2a, 0x7e] => (2, 103),
                _ => return Err(TeletexInitialError::UnsupportedTransfer),
            };
            if (register == 0 && new_set == g0) ||
               (register == 1 && g1 == Some(new_set)) ||
               (register == 2 && new_set == g2) {
                return Err(TeletexInitialError::Invalid("Redundant TeletexString designation.".into()));
            }
            if register == 0 { g0 = new_set; }
            else if register == 1 { g1 = Some(new_set); }
            else { g2 = new_set; }
            designation_waiting_for_graphic = Some(register);
            index += designation_len;
            continue;
        }
        let character = if g0 == 165 && (0x21..=0x7e).contains(&byte) {
            let cell = *tlv.value.get(index + 1).ok_or_else(||
                TeletexInitialError::Invalid("Truncated ISO-IR 165 graphic.".into()))?;
            let graphic = match byte {
                0x24 if ir165_hiragana_cell(cell) => TeletexInitialCharacter::Ir165Hiragana(cell),
                0x25 if ir165_katakana_cell(cell) => TeletexInitialCharacter::Ir165Katakana(cell),
                0x26 if ir165_greek_cell(cell) => TeletexInitialCharacter::Ir165Greek(cell),
                0x27 if ir165_cyrillic_cell(cell) => TeletexInitialCharacter::Ir165Cyrillic(cell),
                0x28 if ir165_row8_cell(cell) => TeletexInitialCharacter::Ir165Row8(cell),
                0x29 if ir165_row9_cell(cell) => TeletexInitialCharacter::Ir165Row9(cell),
                0x2a if ir165_row10_cell(cell) => TeletexInitialCharacter::Ir165Row10(cell),
                0x2b if ir165_row11_cell(cell) => TeletexInitialCharacter::Ir165Row11(cell),
                row @ 0x2c..=0x33 if ir165_rows12_to19_cell(row, cell) =>
                    TeletexInitialCharacter::Ir165Rows12To19 { row, cell },
                row @ 0x34..=0x46 if ir165_rows20_to38_cell(row, cell) =>
                    TeletexInitialCharacter::Ir165Rows20To38 { row, cell },
                _ => return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 165 graphic.".into())),
            };
            index += 1;
            graphic
        } else if g0 == 168 && (0x21..=0x7e).contains(&byte) {
            let cell = *tlv.value.get(index + 1).ok_or_else(||
                TeletexInitialError::Invalid("Truncated ISO-IR 168 graphic.".into()))?;
            if !ir168_cell(byte, cell) {
                return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 168 graphic.".into()));
            }
            index += 1;
            TeletexInitialCharacter::Ir168 { row: byte, cell }
        } else if g0 == 87 && (0x21..=0x7e).contains(&byte) {
            let cell = *tlv.value.get(index + 1).ok_or_else(||
                TeletexInitialError::Invalid("Truncated ISO-IR 87 graphic.".into()))?;
            let graphic = match byte {
                0x24 if ir87_hiragana_cell(cell) => TeletexInitialCharacter::Ir87Hiragana(cell),
                0x25 if ir87_katakana_cell(cell) => TeletexInitialCharacter::Ir87Katakana(cell),
                0x26 if ir87_greek_cell(cell) => TeletexInitialCharacter::Ir87Greek(cell),
                0x27 if ir87_cyrillic_cell(cell) => TeletexInitialCharacter::Ir87Cyrillic(cell),
                0x28 if ir87_box_drawing_cell(cell) => TeletexInitialCharacter::Ir87BoxDrawing(cell),
                0x30 if ir87_first_kanji_cell(cell) => TeletexInitialCharacter::Ir87FirstKanji(cell),
                row if ir87_remaining_kanji_cell(row, cell) => TeletexInitialCharacter::Ir87Kanji { row, cell },
                row if ir87_non_kanji_cell(row, cell) => TeletexInitialCharacter::Ir87NonKanji { row, cell },
                _ => return Err(TeletexInitialError::Invalid("Unassigned ISO-IR 87 graphic.".into())),
            };
            index += 1;
            graphic
        } else {
            teletex_character_in_g0(byte, g0, g2, g1, gr)?
        };
        let g0_graphic = matches!(character, TeletexInitialCharacter::Ir6(_) |
                                            TeletexInitialCharacter::Ir150(_) |
                                           TeletexInitialCharacter::Ir87Hiragana(_) |
                                            TeletexInitialCharacter::Ir87Katakana(_) |
                                            TeletexInitialCharacter::Ir87Greek(_) |
                                             TeletexInitialCharacter::Ir87Cyrillic(_) |
                                             TeletexInitialCharacter::Ir87BoxDrawing(_) |
                                              TeletexInitialCharacter::Ir87FirstKanji(_) |
                                              TeletexInitialCharacter::Ir87Kanji { .. } |
                                              TeletexInitialCharacter::Ir87NonKanji { .. } |
                                               TeletexInitialCharacter::Ir168 { .. } |
                                                TeletexInitialCharacter::Ir165Hiragana(_) |
                                                TeletexInitialCharacter::Ir165Katakana(_) |
                                                TeletexInitialCharacter::Ir165Greek(_) |
                                                TeletexInitialCharacter::Ir165Cyrillic(_) |
                                                TeletexInitialCharacter::Ir165Row8(_) |
                                                  TeletexInitialCharacter::Ir165Row9(_) |
                                                  TeletexInitialCharacter::Ir165Row10(_) |
                                                  TeletexInitialCharacter::Ir165Row11(_) |
                                                  TeletexInitialCharacter::Ir165Rows12To19 { .. } |
            TeletexInitialCharacter::Ir165Rows20To38 { .. } |
                                           TeletexInitialCharacter::Ir102(_) |
                                           TeletexInitialCharacter::Ir102NonSpacingUnderline);
        let g2_graphic = matches!(character, TeletexInitialCharacter::Ir103(_) |
                                           TeletexInitialCharacter::Ir103NonSpacingDiacritic(_) |
                                           TeletexInitialCharacter::Ir156(_) |
                                           TeletexInitialCharacter::Ir156NonSpacingDiacritic(_));
        let g1_graphic = matches!(character, TeletexInitialCharacter::Ir126(_) |
                                          TeletexInitialCharacter::Ir144(_) |
                                          TeletexInitialCharacter::Ir153(_) |
                                          TeletexInitialCharacter::Ir164(_));
        if matches!(designation_waiting_for_graphic, Some(0) if !g0_graphic) ||
           matches!(designation_waiting_for_graphic, Some(1) if !g1_graphic) ||
           matches!(designation_waiting_for_graphic, Some(2) if !g2_graphic) {
            return Err(TeletexInitialError::Invalid("Unused TeletexString designation.".into()));
        }
        designation_waiting_for_graphic = None;
        characters.push(character);
        index += 1;
    }
    if designation_waiting_for_graphic.is_some() {
        return Err(TeletexInitialError::Invalid("Unused TeletexString designation.".into()));
    }
    validate_teletex_partial_lines(&characters)?;
    validate_teletex_form_feeds(&characters)?;
    validate_teletex_underlines(&characters)?;
    validate_teletex_diacritic_associations(&characters)?;
    Ok(TeletexInitialCandidate { characters })
}

pub fn decode_teletex_initial_candidate(
    input: &[u8],
) -> Result<TeletexInitialCandidate, TeletexInitialError> {
    teletex_initial_candidate_value(decode_exact(input).map_err(TeletexInitialError::Invalid)?)
}

const VIDEOTEX_STRING_TAG: Tag = Tag {
    class: TagClass::Universal, constructed: false, number: 21,
};

/// A character in the initial VideotexString state. An ISO-IR 102 nonspacing
/// underline includes its immediately associated G0 graphic or SPACE.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum VideotexInitialCharacter {
    Space,
    Delete,
    Ir102(u8),
    Ir73(u8),
    Ir102NonSpacingUnderline(u8),
    Ir102NonSpacingUnderlineWithIr73 { controls: Vec<u8>, target: u8 },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VideotexInitialCandidate {
    pub characters: Vec<VideotexInitialCharacter>,
}

/// ISO-IR 102 code table: six positions have no graphic. Position 5/15 is
/// an associating nonspacing mark and is handled separately.
fn videotex_initial_ir102_graphic(byte: u8) -> bool {
    (0x21..=0x7e).contains(&byte) &&
        !matches!(byte, 0x5c | 0x5e | 0x5f | 0x60 | 0x7b | 0x7d | 0x7e)
}

/// ISO-IR 73 assigns the initial C1 set at 8/0 through 9/15. Position 9/11
/// introduces a control sequence, so a lone CSI is not a complete character.
fn videotex_initial_ir73_direct_control(byte: u8) -> bool {
    (0x80..=0x9f).contains(&byte) && byte != 0x9b
}

/// Encode source-established initial G0 graphics, underlining and direct C1
/// controls. CSI, C0 and further registrations need their own semantics.
pub fn encode_videotex_initial_candidate(value: &VideotexInitialCandidate) -> Result<Vec<u8>, String> {
    let needed = value.characters.iter().try_fold(0usize, |length, character| {
        let width = match character {
            VideotexInitialCharacter::Ir102NonSpacingUnderline(_) => 2,
            VideotexInitialCharacter::Ir102NonSpacingUnderlineWithIr73 { controls, .. } =>
                controls.len().checked_add(2)?,
            _ => 1,
        };
        length.checked_add(width)
    }).filter(|length| *length <= MAX_VALUE_BYTES)
        .ok_or_else(|| "VideotexString value limit exceeded.".to_owned())?;
    let mut contents = Vec::new();
    contents.try_reserve_exact(needed)
        .map_err(|_| "VideotexString allocation failed.".to_owned())?;
    for character in &value.characters {
        match character {
            VideotexInitialCharacter::Space => contents.push(b' '),
            VideotexInitialCharacter::Delete => contents.push(0x7f),
            VideotexInitialCharacter::Ir102(byte) if videotex_initial_ir102_graphic(*byte) => contents.push(*byte),
            VideotexInitialCharacter::Ir102(_) => return Err("Unassigned or conditional ISO-IR 102 graphic.".into()),
            VideotexInitialCharacter::Ir73(byte) if videotex_initial_ir73_direct_control(*byte) => contents.push(*byte),
            VideotexInitialCharacter::Ir73(_) => return Err("Invalid or incomplete ISO-IR 73 control.".into()),
            VideotexInitialCharacter::Ir102NonSpacingUnderline(target)
                if *target == b' ' || videotex_initial_ir102_graphic(*target) =>
                    contents.extend_from_slice(&[0x5f, *target]),
            VideotexInitialCharacter::Ir102NonSpacingUnderline(_) =>
                return Err("ISO-IR 102 underline needs an admitted immediate graphic or SPACE.".into()),
            VideotexInitialCharacter::Ir102NonSpacingUnderlineWithIr73 { controls, target } => {
                if controls.is_empty() || !controls.iter().copied().all(videotex_initial_ir73_direct_control) ||
                    (*target != b' ' && !videotex_initial_ir102_graphic(*target)) {
                    return Err("ISO-IR 102 underline needs direct C1 controls and an admitted graphic or SPACE.".into());
                }
                contents.push(0x5f);
                contents.extend_from_slice(controls);
                contents.push(*target);
            }
        }
    }
    encode(VIDEOTEX_STRING_TAG, &contents)
}

pub fn videotex_initial_candidate_value(tlv: Tlv<'_>) -> Result<VideotexInitialCandidate, String> {
    if tlv.tag != VIDEOTEX_STRING_TAG {
        return Err("Expected primitive DER VideotexString.".into());
    }
    let mut characters = Vec::new();
    characters.try_reserve_exact(tlv.value.len())
        .map_err(|_| "VideotexString allocation failed.".to_owned())?;
    let mut offset = 0;
    while offset < tlv.value.len() {
        let byte = tlv.value[offset];
        if byte == 0x5f {
            let mut target_offset = offset + 1;
            while tlv.value.get(target_offset).copied()
                .is_some_and(videotex_initial_ir73_direct_control) {
                target_offset += 1;
            }
            let target = *tlv.value.get(target_offset)
                .ok_or_else(|| "Orphan ISO-IR 102 nonspacing underline.".to_owned())?;
            if target != b' ' && !videotex_initial_ir102_graphic(target) {
                return Err("Unsupported ISO-IR 102 underline association.".into());
            }
            if target_offset == offset + 1 {
                characters.push(VideotexInitialCharacter::Ir102NonSpacingUnderline(target));
            } else {
                let controls_bytes = &tlv.value[offset + 1..target_offset];
                let mut controls = Vec::new();
                controls.try_reserve_exact(controls_bytes.len())
                    .map_err(|_| "VideotexString allocation failed.".to_owned())?;
                controls.extend_from_slice(controls_bytes);
                characters.push(VideotexInitialCharacter::Ir102NonSpacingUnderlineWithIr73 {
                    controls, target,
                });
            }
            offset = target_offset + 1;
            continue;
        }
        characters.push(match byte {
            b' ' => VideotexInitialCharacter::Space,
            0x7f => VideotexInitialCharacter::Delete,
            byte if videotex_initial_ir102_graphic(byte) => VideotexInitialCharacter::Ir102(byte),
            byte if videotex_initial_ir73_direct_control(byte) => VideotexInitialCharacter::Ir73(byte),
            _ => return Err("Unsupported VideotexString initial-state transfer.".into()),
        });
        offset += 1;
    }
    Ok(VideotexInitialCandidate { characters })
}

pub fn decode_videotex_initial_candidate(input: &[u8]) -> Result<VideotexInitialCandidate, String> {
    videotex_initial_candidate_value(decode_exact(input)?)
}

const UTF8_STRING_TAG: Tag = Tag {
    class: TagClass::Universal, constructed: false, number: 12,
};

/// Exact structural UTF-8 only. A consuming schema still has to admit the
/// source repertoire, selected subset, controls, constraints and use context.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Utf8StringCandidate<'a> {
    pub text: &'a str,
    pub scalar_count: usize,
}

pub fn utf8_string_candidate_value(tlv: Tlv<'_>) -> Result<Utf8StringCandidate<'_>, String> {
    if tlv.tag != UTF8_STRING_TAG {
        return Err("Expected primitive DER UTF8String.".into());
    }
    let text = std::str::from_utf8(tlv.value)
        .map_err(|_| "Malformed or non-shortest UTF8String contents.".to_owned())?;
    Ok(Utf8StringCandidate { text, scalar_count: text.chars().count() })
}

pub fn decode_utf8_string_candidate(input: &[u8]) -> Result<Utf8StringCandidate<'_>, String> {
    utf8_string_candidate_value(decode_exact(input)?)
}

pub fn encode_utf8_string_candidate(text: &str) -> Result<Vec<u8>, String> {
    encode(UTF8_STRING_TAG, text.as_bytes())
}

/// These checks operate on an exact structural candidate. The consuming type
/// must still select its ISO 10646 repertoire, subset and control profile.
pub enum Utf8StringCandidateConstraint<'a> {
    Size { min: usize, max: usize },
    PermittedAlphabet(&'a str),
    SingleValue(&'a str),
}

pub fn validate_utf8_string_candidate_constraints(
    candidate: Utf8StringCandidate<'_>,
    constraints: &[Utf8StringCandidateConstraint<'_>],
) -> Result<(), String> {
    if candidate.text.len() > MAX_VALUE_BYTES ||
        candidate.scalar_count != candidate.text.chars().count()
    {
        return Err("Invalid UTF8String candidate size or scalar count.".into());
    }
    for constraint in constraints {
        match constraint {
            Utf8StringCandidateConstraint::Size { min, max } => {
                if min > max {
                    return Err("Invalid UTF8String SIZE bounds.".into());
                }
                if candidate.scalar_count < *min || candidate.scalar_count > *max {
                    return Err("UTF8String SIZE constraint failed.".into());
                }
            }
            Utf8StringCandidateConstraint::PermittedAlphabet(alphabet) => {
                if alphabet.len() > MAX_VALUE_BYTES {
                    return Err("UTF8String alphabet limit exceeded.".into());
                }
                let mut allowed = Vec::new();
                allowed.try_reserve(alphabet.chars().count())
                    .map_err(|_| "UTF8String alphabet allocation failed.".to_owned())?;
                allowed.extend(alphabet.chars());
                allowed.sort_unstable();
                allowed.dedup();
                if candidate.text.chars().any(|scalar| allowed.binary_search(&scalar).is_err()) {
                    return Err("UTF8String alphabet constraint failed.".into());
                }
            }
            Utf8StringCandidateConstraint::SingleValue(expected) => {
                if expected.len() > MAX_VALUE_BYTES {
                    return Err("UTF8String single-value limit exceeded.".into());
                }
                if candidate.text != *expected {
                    return Err("UTF8String single-value constraint failed.".into());
                }
            }
        }
    }
    Ok(())
}

pub fn encode_utf8_string_candidate_constrained(
    text: &str,
    constraints: &[Utf8StringCandidateConstraint<'_>],
) -> Result<Vec<u8>, String> {
    let candidate = Utf8StringCandidate { text, scalar_count: text.chars().count() };
    validate_utf8_string_candidate_constraints(candidate, constraints)?;
    encode_utf8_string_candidate(text)
}

pub fn decode_utf8_string_candidate_constrained<'a>(
    input: &'a [u8],
    constraints: &[Utf8StringCandidateConstraint<'_>],
) -> Result<Utf8StringCandidate<'a>, String> {
    let candidate = decode_utf8_string_candidate(input)?;
    validate_utf8_string_candidate_constraints(candidate, constraints)?;
    Ok(candidate)
}

const OID_IRI_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 35 };
const RELATIVE_OID_IRI_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 36 };
pub const MAX_OID_IRI_LABELS: usize = 128;
pub const MAX_OID_IRI_LABEL_BYTES: usize = 4096;

/// A lexical candidate is not a resolved OID-tree node. In particular it
/// cannot be used as an admitted algorithm or key identifier without the
/// actual authority assignments and consuming schema.
#[derive(Debug, Eq, PartialEq)]
pub struct OidIriCandidate<'a> {
    pub text: &'a str,
    pub labels: Vec<&'a str>,
}

#[derive(Debug, Eq, PartialEq)]
pub enum OidIriError {
    Invalid(String),
    Resource(String),
    /// The scalar is inside X.660's printed range but lacks exact selected
    /// ISO 10646:2003 position evidence in this bounded candidate.
    UnicodeEditionUnresolved(char),
}

fn oid_iri_label(label: &str) -> Result<(), OidIriError> {
    if label.is_empty() {
        return Err(OidIriError::Invalid("Empty OID-IRI label.".into()));
    }
    if label.len() > MAX_OID_IRI_LABEL_BYTES {
        return Err(OidIriError::Resource("OID-IRI label limit exceeded.".into()));
    }
    if label.bytes().all(|byte| byte.is_ascii_digit()) {
        if label.len() > 1 && label.as_bytes()[0] == b'0' {
            return Err(OidIriError::Invalid("Noncanonical integer OID-IRI label.".into()));
        }
        return Ok(());
    }
    for scalar in label.chars() {
        let code = scalar as u32;
        if scalar.is_ascii_alphanumeric() || matches!(scalar, '-' | '.' | '_' | '~') {
            continue;
        }
        // These selected 2003-era scalar positions are source-checked; other
        // in-range positions wait for the complete exact edition table.
        if matches!(code, 0x00e9 | 0xfeff | 0x1d11e) {
            continue;
        }
        if code == 0x00a0 || matches!(code, 0xe000..=0xf8ff | 0xfdd0..=0xfdef)
            || code > 0xefffd || code & 0xffff >= 0xfffe
            || !(matches!(code, 0x00a0..=0xdffe | 0xf900..=0xfdcf | 0xfdf0..=0xffef)
                || (0x10000..=0xefffd).contains(&code))
        {
            return Err(OidIriError::Invalid("Forbidden OID-IRI label scalar.".into()));
        }
        return Err(OidIriError::UnicodeEditionUnresolved(scalar));
    }
    Ok(())
}

fn oid_iri_candidate_value(tlv: Tlv<'_>, relative: bool) -> Result<OidIriCandidate<'_>, OidIriError> {
    if tlv.tag != (if relative { RELATIVE_OID_IRI_TAG } else { OID_IRI_TAG }) {
        return Err(OidIriError::Invalid("Expected primitive DER OID-IRI family tag.".into()));
    }
    let text = std::str::from_utf8(tlv.value)
        .map_err(|_| OidIriError::Invalid("Malformed or non-shortest OID-IRI UTF-8.".into()))?;
    if text.is_empty() || text.starts_with('/') == relative || (!relative && text.len() == 1) {
        return Err(OidIriError::Invalid("OID-IRI path form is invalid for its tag.".into()));
    }
    let mut labels = Vec::new();
    for label in (if relative { text } else { &text[1..] }).split('/') {
        if labels.len() == MAX_OID_IRI_LABELS {
            return Err(OidIriError::Resource("OID-IRI label count limit exceeded.".into()));
        }
        oid_iri_label(label)?;
        labels.try_reserve_exact(1)
            .map_err(|_| OidIriError::Resource("OID-IRI label allocation failed.".into()))?;
        labels.push(label);
    }
    if !relative && labels[0].bytes().all(|byte| byte.is_ascii_digit())
        && !matches!(labels[0], "0" | "1" | "2")
    {
        return Err(OidIriError::Invalid("OID-IRI root integer is outside 0..2.".into()));
    }
    let root = match labels[0] { "0" | "ITU-T" => Some(0), "1" | "ISO" => Some(1),
        "2" | "Joint-ISO-ITU-T" => Some(2), _ => None };
    if !relative && matches!(root, Some(0 | 1)) && labels.len() > 1
        && labels[1].bytes().all(|byte| byte.is_ascii_digit())
    {
        let second = labels[1].parse::<u8>()
            .map_err(|_| OidIriError::Invalid("OID-IRI second root arc exceeds 39.".into()))?;
        if second > 39 {
            return Err(OidIriError::Invalid("OID-IRI second root arc exceeds 39.".into()));
        }
    }
    Ok(OidIriCandidate { text, labels })
}

/// Decode only the source-confirmed lexical subset. Unresolved edition
/// positions and unknown assignments never become accepted resources.
pub fn decode_oid_iri_candidate(input: &[u8]) -> Result<OidIriCandidate<'_>, OidIriError> {
    let tlv = decode_exact(input).map_err(OidIriError::Invalid)?;
    oid_iri_candidate_value(tlv, false)
}

pub fn encode_oid_iri_candidate(text: &str) -> Result<Vec<u8>, OidIriError> {
    if text.len() > MAX_VALUE_BYTES {
        return Err(OidIriError::Resource("OID-IRI value limit exceeded.".into()));
    }
    let candidate = OidIriCandidate { text, labels: Vec::new() };
    let frame = encode(OID_IRI_TAG, candidate.text.as_bytes()).map_err(OidIriError::Invalid)?;
    decode_oid_iri_candidate(&frame)?;
    Ok(frame)
}

/// A relative lexical path has no implied starting node. Consumers require
/// an admitted base, authority assignments and schema before using it as an
/// object identifier; this candidate never claims a resolved resource.
pub fn decode_relative_oid_iri_candidate(input: &[u8]) -> Result<OidIriCandidate<'_>, OidIriError> {
    let tlv = decode_exact(input).map_err(OidIriError::Invalid)?;
    oid_iri_candidate_value(tlv, true)
}

pub fn encode_relative_oid_iri_candidate(text: &str) -> Result<Vec<u8>, OidIriError> {
    if text.len() > MAX_VALUE_BYTES {
        return Err(OidIriError::Resource("Relative OID-IRI value limit exceeded.".into()));
    }
    let frame = encode(RELATIVE_OID_IRI_TAG, text.as_bytes()).map_err(OidIriError::Invalid)?;
    decode_relative_oid_iri_candidate(&frame)?;
    Ok(frame)
}

const NUMERIC_STRING_TAG: Tag = Tag {
    class: TagClass::Universal, constructed: false, number: 18,
};

/// NumericString contains only ISO-IR 6 SPACE and digits. A consuming ASN.1
/// schema may impose additional size or alphabet constraints.
pub fn numeric_string_contents(bytes: &[u8]) -> Result<&str, String> {
    if bytes.len() > MAX_VALUE_BYTES {
        return Err("NumericString size limit exceeded.".into());
    }
    if !bytes.iter().all(|&byte| byte == b' ' || byte.is_ascii_digit()) {
        return Err("NumericString contains a character outside SPACE and digits.".into());
    }
    // Every admitted octet is ASCII, so this conversion cannot fail.
    Ok(std::str::from_utf8(bytes).expect("validated NumericString ASCII"))
}

pub fn numeric_string_value(tlv: Tlv<'_>) -> Result<&str, String> {
    if tlv.tag != NUMERIC_STRING_TAG {
        return Err("Expected primitive DER NumericString.".into());
    }
    numeric_string_contents(tlv.value)
}

pub fn decode_numeric_string(input: &[u8]) -> Result<&str, String> {
    numeric_string_value(decode_exact(input)?)
}

pub fn encode_numeric_string(text: &str) -> Result<Vec<u8>, String> {
    numeric_string_contents(text.as_bytes())?;
    encode(NUMERIC_STRING_TAG, text.as_bytes())
}

const PRINTABLE_STRING_TAG: Tag = Tag {
    class: TagClass::Universal, constructed: false, number: 19,
};

/// X.680 Table 10 PrintableString uses this exact ISO-IR 6 graphic subset.
/// A selected consuming schema can impose narrower size or alphabet rules.
pub fn printable_string_contents(bytes: &[u8]) -> Result<&str, String> {
    if bytes.len() > MAX_VALUE_BYTES {
        return Err("PrintableString size limit exceeded.".into());
    }
    if !bytes.iter().all(|&byte| byte.is_ascii_alphanumeric()
        || b" '()+,-./:=?".contains(&byte))
    {
        return Err("PrintableString contains a character outside Table 10.".into());
    }
    // Every admitted octet is ASCII, so this conversion cannot fail.
    Ok(std::str::from_utf8(bytes).expect("validated PrintableString ASCII"))
}

pub fn printable_string_value(tlv: Tlv<'_>) -> Result<&str, String> {
    if tlv.tag != PRINTABLE_STRING_TAG {
        return Err("Expected primitive DER PrintableString.".into());
    }
    printable_string_contents(tlv.value)
}

pub fn decode_printable_string(input: &[u8]) -> Result<&str, String> {
    printable_string_value(decode_exact(input)?)
}

pub fn encode_printable_string(text: &str) -> Result<Vec<u8>, String> {
    printable_string_contents(text.as_bytes())?;
    encode(PRINTABLE_STRING_TAG, text.as_bytes())
}

const IA5_STRING_TAG: Tag = Tag {
    class: TagClass::Universal, constructed: false, number: 22,
};

/// X.680 41.14 and X.690 Table 3 fix the IA5String transfer table. Each
/// position 00..7F is one octet, including controls, NUL, ESC and DELETE.
/// A consuming schema applies its own size, alphabet and use constraints.
pub fn ia5_string_contents(bytes: &[u8]) -> Result<&[u8], String> {
    if bytes.len() > MAX_VALUE_BYTES {
        return Err("IA5String size limit exceeded.".into());
    }
    if !bytes.is_ascii() {
        return Err("IA5String contains a position outside the fixed table.".into());
    }
    Ok(bytes)
}

pub fn ia5_string_value(tlv: Tlv<'_>) -> Result<&[u8], String> {
    if tlv.tag != IA5_STRING_TAG {
        return Err("Expected primitive DER IA5String.".into());
    }
    ia5_string_contents(tlv.value)
}

pub fn decode_ia5_string(input: &[u8]) -> Result<&[u8], String> {
    ia5_string_value(decode_exact(input)?)
}

pub fn encode_ia5_string(positions: &[u8]) -> Result<Vec<u8>, String> {
    ia5_string_contents(positions)?;
    encode(IA5_STRING_TAG, positions)
}

/// Constraints supplied by an admitted IA5String consuming type. Each byte
/// remains one fixed-table character; control positions are not interpreted
/// as transfer instructions while these restrictions are checked.
pub enum Ia5StringConstraint<'a> {
    Size { min: usize, max: usize },
    PermittedAlphabet(&'a [u8]),
    SingleValue(&'a [u8]),
    WholeValueSet(&'a [&'a [u8]]),
}

pub fn validate_ia5_string_constraints(
    positions: &[u8],
    constraints: &[Ia5StringConstraint<'_>],
) -> Result<(), String> {
    ia5_string_contents(positions)?;
    if constraints.len() > 128 {
        return Err("IA5String constraint count limit exceeded.".into());
    }
    for constraint in constraints {
        match constraint {
            Ia5StringConstraint::Size { min, max } => {
                if min > max {
                    return Err("Invalid IA5String SIZE bounds.".into());
                }
                if positions.len() < *min || positions.len() > *max {
                    return Err("IA5String SIZE constraint failed.".into());
                }
            }
            Ia5StringConstraint::PermittedAlphabet(alphabet) => {
                ia5_string_contents(alphabet)?;
                let mut allowed = [false; 128];
                for &position in *alphabet {
                    allowed[position as usize] = true;
                }
                if positions.iter().any(|&position| !allowed[position as usize]) {
                    return Err("IA5String alphabet constraint failed.".into());
                }
            }
            Ia5StringConstraint::SingleValue(expected) => {
                ia5_string_contents(expected)?;
                if positions != *expected {
                    return Err("IA5String single-value constraint failed.".into());
                }
            }
            Ia5StringConstraint::WholeValueSet(values) => {
                if values.len() > 128 {
                    return Err("IA5String whole-value set limit exceeded.".into());
                }
                let mut total = 0usize;
                let mut admitted = false;
                for &value in *values {
                    total = total.checked_add(value.len())
                        .ok_or("IA5String whole-value set limit exceeded.")?;
                    if total > MAX_VALUE_BYTES {
                        return Err("IA5String whole-value set limit exceeded.".into());
                    }
                    ia5_string_contents(value)?;
                    admitted |= positions == value;
                }
                if !admitted {
                    return Err("IA5String whole-value set constraint failed.".into());
                }
            }
        }
    }
    Ok(())
}

pub fn encode_ia5_string_constrained(
    positions: &[u8],
    constraints: &[Ia5StringConstraint<'_>],
) -> Result<Vec<u8>, String> {
    validate_ia5_string_constraints(positions, constraints)?;
    encode_ia5_string(positions)
}

pub fn decode_ia5_string_constrained<'a>(
    input: &'a [u8],
    constraints: &[Ia5StringConstraint<'_>],
) -> Result<&'a [u8], String> {
    let positions = decode_ia5_string(input)?;
    validate_ia5_string_constraints(positions, constraints)?;
    Ok(positions)
}

const VISIBLE_STRING_TAG: Tag = Tag {
    class: TagClass::Universal, constructed: false, number: 26,
};

/// VisibleString (ISO646String) uses the IR6 SPACE and graphic positions
/// 20..7E. A consuming schema applies any narrower size or alphabet rule.
pub fn visible_string_contents(bytes: &[u8]) -> Result<&str, String> {
    if bytes.len() > MAX_VALUE_BYTES {
        return Err("VisibleString size limit exceeded.".into());
    }
    if !bytes.iter().all(|&byte| (0x20..=0x7e).contains(&byte)) {
        return Err("VisibleString contains a position outside IR6 graphics.".into());
    }
    Ok(std::str::from_utf8(bytes).expect("validated VisibleString ASCII"))
}

pub fn visible_string_value(tlv: Tlv<'_>) -> Result<&str, String> {
    if tlv.tag != VISIBLE_STRING_TAG {
        return Err("Expected primitive DER VisibleString.".into());
    }
    visible_string_contents(tlv.value)
}

pub fn decode_visible_string(input: &[u8]) -> Result<&str, String> {
    visible_string_value(decode_exact(input)?)
}

pub fn encode_visible_string(text: &str) -> Result<Vec<u8>, String> {
    visible_string_contents(text.as_bytes())?;
    encode(VISIBLE_STRING_TAG, text.as_bytes())
}

const UNIVERSAL_STRING_TAG: Tag = Tag {
    class: TagClass::Universal, constructed: false, number: 28,
};

/// The fixed four-octet transfer of a UniversalString value. This is a
/// candidate, not an admitted ASN.1 string: the selected ISO 10646 edition,
/// subset, implementation level, controls and schema constraints still have
/// to validate the positions before a consumer uses them as characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UniversalStringCandidate {
    pub positions: Vec<u32>,
}

fn universal_string_candidate_position(position: u32) -> Result<(), String> {
    if position > 0x10ffff
        || (0xd800..=0xdfff).contains(&position)
        || (0xfdd0..=0xfdef).contains(&position)
        || position & 0xfffe == 0xfffe
    {
        return Err("UniversalString position is outside the candidate character domain.".into());
    }
    Ok(())
}

pub fn universal_string_candidate_contents(bytes: &[u8])
    -> Result<UniversalStringCandidate, String>
{
    if bytes.len() > MAX_VALUE_BYTES || bytes.len() % 4 != 0 {
        return Err("UniversalString candidate must have bounded four-octet units.".into());
    }
    let mut positions = Vec::new();
    positions.try_reserve_exact(bytes.len() / 4)
        .map_err(|_| "UniversalString candidate allocation refused.".to_string())?;
    for unit in bytes.chunks_exact(4) {
        let position = u32::from_be_bytes([unit[0], unit[1], unit[2], unit[3]]);
        universal_string_candidate_position(position)?;
        positions.push(position);
    }
    Ok(UniversalStringCandidate { positions })
}

pub fn universal_string_candidate_value(tlv: Tlv<'_>)
    -> Result<UniversalStringCandidate, String>
{
    if tlv.tag != UNIVERSAL_STRING_TAG {
        return Err("Expected primitive DER UniversalString candidate.".into());
    }
    universal_string_candidate_contents(tlv.value)
}

pub fn decode_universal_string_candidate(input: &[u8])
    -> Result<UniversalStringCandidate, String>
{
    universal_string_candidate_value(decode_exact(input)?)
}

pub fn encode_universal_string_candidate(positions: &[u32]) -> Result<Vec<u8>, String> {
    let size = positions.len().checked_mul(4)
        .filter(|&size| size <= MAX_VALUE_BYTES)
        .ok_or_else(|| "UniversalString candidate size limit exceeded.".to_string())?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(size)
        .map_err(|_| "UniversalString candidate allocation refused.".to_string())?;
    for &position in positions {
        universal_string_candidate_position(position)?;
        bytes.extend_from_slice(&position.to_be_bytes());
    }
    encode(UNIVERSAL_STRING_TAG, &bytes)
}

/// Candidate-level restrictions supplied by a selected type. These checks do
/// not establish the adopted ISO 10646 subset, level, controls or schema.
pub enum UniversalStringCandidateConstraint<'a> {
    Size { min: usize, max: usize },
    /// A sorted, duplicate-free list of at most 4,096 candidate positions.
    PermittedPositions(&'a [u32]),
    SingleValue(&'a [u32]),
}

pub fn validate_universal_string_candidate_constraints(
    positions: &[u32],
    constraints: &[UniversalStringCandidateConstraint<'_>],
) -> Result<(), String> {
    if positions.len() > MAX_VALUE_BYTES / 4 || constraints.len() > 128 {
        return Err("UniversalString candidate constraint limit exceeded.".into());
    }
    for &position in positions {
        universal_string_candidate_position(position)?;
    }
    for constraint in constraints {
        match constraint {
            UniversalStringCandidateConstraint::Size { min, max } => {
                if min > max {
                    return Err("Invalid UniversalString candidate SIZE bounds.".into());
                }
                if positions.len() < *min || positions.len() > *max {
                    return Err("UniversalString candidate SIZE constraint failed.".into());
                }
            }
            UniversalStringCandidateConstraint::PermittedPositions(allowed) => {
                if allowed.len() > 4096 {
                    return Err("UniversalString candidate position-set limit exceeded.".into());
                }
                let mut previous = None;
                for &position in *allowed {
                    universal_string_candidate_position(position)?;
                    if previous.is_some_and(|last| last >= position) {
                        return Err("UniversalString candidate positions must be sorted and unique.".into());
                    }
                    previous = Some(position);
                }
                if positions.iter().any(|position| allowed.binary_search(position).is_err()) {
                    return Err("UniversalString candidate position constraint failed.".into());
                }
            }
            UniversalStringCandidateConstraint::SingleValue(expected) => {
                if expected.len() > MAX_VALUE_BYTES / 4 {
                    return Err("UniversalString candidate single-value limit exceeded.".into());
                }
                for &position in *expected {
                    universal_string_candidate_position(position)?;
                }
                if positions != *expected {
                    return Err("UniversalString candidate single-value constraint failed.".into());
                }
            }
        }
    }
    Ok(())
}

pub fn encode_universal_string_candidate_constrained(
    positions: &[u32],
    constraints: &[UniversalStringCandidateConstraint<'_>],
) -> Result<Vec<u8>, String> {
    validate_universal_string_candidate_constraints(positions, constraints)?;
    encode_universal_string_candidate(positions)
}

pub fn decode_universal_string_candidate_constrained(
    input: &[u8],
    constraints: &[UniversalStringCandidateConstraint<'_>],
) -> Result<UniversalStringCandidate, String> {
    let candidate = decode_universal_string_candidate(input)?;
    validate_universal_string_candidate_constraints(&candidate.positions, constraints)?;
    Ok(candidate)
}

const BMP_STRING_TAG: Tag = Tag {
    class: TagClass::Universal, constructed: false, number: 30,
};

/// The fixed two-octet UCS-2 transfer of a BMPString value. This is only a
/// structural candidate. The selected ISO 10646 edition, subset, level,
/// controls and schema must admit each position before it is a character.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BmpStringCandidate {
    pub positions: Vec<u16>,
}

fn bmp_string_candidate_position(position: u16) -> Result<(), String> {
    if (0xd800..=0xdfff).contains(&position)
        || (0xfdd0..=0xfdef).contains(&position)
        || position >= 0xfffe
    {
        return Err("BMPString position is outside the candidate character domain.".into());
    }
    Ok(())
}

pub fn bmp_string_candidate_contents(bytes: &[u8]) -> Result<BmpStringCandidate, String> {
    if bytes.len() > MAX_VALUE_BYTES || bytes.len() % 2 != 0 {
        return Err("BMPString candidate must have bounded two-octet units.".into());
    }
    let mut positions = Vec::new();
    positions.try_reserve_exact(bytes.len() / 2)
        .map_err(|_| "BMPString candidate allocation refused.".to_string())?;
    for unit in bytes.chunks_exact(2) {
        let position = u16::from_be_bytes([unit[0], unit[1]]);
        bmp_string_candidate_position(position)?;
        positions.push(position);
    }
    Ok(BmpStringCandidate { positions })
}

pub fn bmp_string_candidate_value(tlv: Tlv<'_>) -> Result<BmpStringCandidate, String> {
    if tlv.tag != BMP_STRING_TAG {
        return Err("Expected primitive DER BMPString candidate.".into());
    }
    bmp_string_candidate_contents(tlv.value)
}

pub fn decode_bmp_string_candidate(input: &[u8]) -> Result<BmpStringCandidate, String> {
    bmp_string_candidate_value(decode_exact(input)?)
}

pub fn encode_bmp_string_candidate(positions: &[u16]) -> Result<Vec<u8>, String> {
    let size = positions.len().checked_mul(2)
        .filter(|&size| size <= MAX_VALUE_BYTES)
        .ok_or_else(|| "BMPString candidate size limit exceeded.".to_string())?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(size)
        .map_err(|_| "BMPString candidate allocation refused.".to_string())?;
    for &position in positions {
        bmp_string_candidate_position(position)?;
        bytes.extend_from_slice(&position.to_be_bytes());
    }
    encode(BMP_STRING_TAG, &bytes)
}

/// Candidate-level restrictions supplied by a selected type. These checks do
/// not establish the adopted ISO 10646 BMP subset, level, controls or schema.
pub enum BmpStringCandidateConstraint<'a> {
    Size { min: usize, max: usize },
    /// A sorted, duplicate-free list of at most 4,096 candidate positions.
    PermittedPositions(&'a [u16]),
    SingleValue(&'a [u16]),
}

pub fn validate_bmp_string_candidate_constraints(
    positions: &[u16],
    constraints: &[BmpStringCandidateConstraint<'_>],
) -> Result<(), String> {
    if positions.len() > MAX_VALUE_BYTES / 2 || constraints.len() > 128 {
        return Err("BMPString candidate constraint limit exceeded.".into());
    }
    for &position in positions {
        bmp_string_candidate_position(position)?;
    }
    for constraint in constraints {
        match constraint {
            BmpStringCandidateConstraint::Size { min, max } => {
                if min > max {
                    return Err("Invalid BMPString candidate SIZE bounds.".into());
                }
                if positions.len() < *min || positions.len() > *max {
                    return Err("BMPString candidate SIZE constraint failed.".into());
                }
            }
            BmpStringCandidateConstraint::PermittedPositions(allowed) => {
                if allowed.len() > 4096 {
                    return Err("BMPString candidate position-set limit exceeded.".into());
                }
                let mut previous = None;
                for &position in *allowed {
                    bmp_string_candidate_position(position)?;
                    if previous.is_some_and(|last| last >= position) {
                        return Err("BMPString candidate positions must be sorted and unique.".into());
                    }
                    previous = Some(position);
                }
                if positions.iter().any(|position| allowed.binary_search(position).is_err()) {
                    return Err("BMPString candidate position constraint failed.".into());
                }
            }
            BmpStringCandidateConstraint::SingleValue(expected) => {
                if expected.len() > MAX_VALUE_BYTES / 2 {
                    return Err("BMPString candidate single-value limit exceeded.".into());
                }
                for &position in *expected {
                    bmp_string_candidate_position(position)?;
                }
                if positions != *expected {
                    return Err("BMPString candidate single-value constraint failed.".into());
                }
            }
        }
    }
    Ok(())
}

pub fn encode_bmp_string_candidate_constrained(
    positions: &[u16],
    constraints: &[BmpStringCandidateConstraint<'_>],
) -> Result<Vec<u8>, String> {
    validate_bmp_string_candidate_constraints(positions, constraints)?;
    encode_bmp_string_candidate(positions)
}

pub fn decode_bmp_string_candidate_constrained(
    input: &[u8],
    constraints: &[BmpStringCandidateConstraint<'_>],
) -> Result<BmpStringCandidate, String> {
    let candidate = decode_bmp_string_candidate(input)?;
    validate_bmp_string_candidate_constraints(&candidate.positions, constraints)?;
    Ok(candidate)
}

const REAL_TAG: Tag = Tag { class: TagClass::Universal, constructed: false, number: 9 };

/// Exact finite values admitted by this bounded REAL transfer. The binary and
/// decimal variants retain their ASN.1 base identity. Schema constraints and
/// decimal value notation precision require a separately selected policy.
#[derive(Clone, Debug)]
pub enum RealCandidate {
    PlusZero,
    MinusZero,
    PlusInfinity,
    MinusInfinity,
    NotANumber,
    Binary { negative: bool, mantissa: u128, exponent: i64 },
    Decimal { negative: bool, mantissa: u128, exponent: i64 },
}

fn real_identity(mut mantissa: u128, exponent: i64, base: u128) -> Option<(u128, i128)> {
    if mantissa == 0 {
        return None;
    }
    let mut exponent = i128::from(exponent);
    while mantissa % base == 0 {
        mantissa /= base;
        exponent += 1;
    }
    Some((mantissa, exponent))
}

impl PartialEq for RealCandidate {
    fn eq(&self, other: &Self) -> bool {
        use RealCandidate::*;
        match (self, other) {
            (PlusZero, PlusZero) | (MinusZero, MinusZero)
            | (PlusInfinity, PlusInfinity) | (MinusInfinity, MinusInfinity)
            | (NotANumber, NotANumber) => true,
            (Binary { negative: left_sign, mantissa: left, exponent: left_exp },
             Binary { negative: right_sign, mantissa: right, exponent: right_exp }) =>
                left_sign == right_sign
                && real_identity(*left, *left_exp, 2) == real_identity(*right, *right_exp, 2),
            (Decimal { negative: left_sign, mantissa: left, exponent: left_exp },
             Decimal { negative: right_sign, mantissa: right, exponent: right_exp }) =>
                left_sign == right_sign
                && real_identity(*left, *left_exp, 10) == real_identity(*right, *right_exp, 10),
            _ => false,
        }
    }
}

impl Eq for RealCandidate {}

fn real_limit() -> String {
    "REAL representation limit: finite component exceeds the bounded native type.".into()
}

fn real_normalize(mut mantissa: u128, mut exponent: i64, base: u128)
    -> Result<(u128, i64), String>
{
    if mantissa == 0 {
        return Err("Numeric REAL zero must use a selected zero variant.".into());
    }
    while mantissa % base == 0 {
        mantissa /= base;
        exponent = exponent.checked_add(1).ok_or_else(real_limit)?;
    }
    Ok((mantissa, exponent))
}

fn real_signed_exponent(exponent: i64) -> Vec<u8> {
    let full = exponent.to_be_bytes();
    let mut first = 0;
    while first < 7 && ((full[first] == 0 && full[first + 1] & 0x80 == 0)
        || (full[first] == 0xff && full[first + 1] & 0x80 != 0))
    {
        first += 1;
    }
    full[first..].to_vec()
}

fn real_parse_exponent(bytes: &[u8]) -> Result<i64, String> {
    if bytes.is_empty() || bytes.len() > 1 &&
        ((bytes[0] == 0 && bytes[1] & 0x80 == 0)
          || (bytes[0] == 0xff && bytes[1] & 0x80 != 0))
    {
        return Err("Non-minimal DER REAL exponent.".into());
    }
    if bytes.len() > 8 {
        return Err(real_limit());
    }
    let mut full = [if bytes[0] & 0x80 == 0 { 0 } else { 0xff }; 8];
    full[8 - bytes.len()..].copy_from_slice(bytes);
    Ok(i64::from_be_bytes(full))
}

fn real_binary_contents(negative: bool, mantissa: u128, exponent: i64)
    -> Result<Vec<u8>, String>
{
    let (mantissa, exponent) = real_normalize(mantissa, exponent, 2)?;
    let exp = real_signed_exponent(exponent);
    let full = mantissa.to_be_bytes();
    let first = full.iter().position(|&byte| byte != 0).unwrap();
    let magnitude = &full[first..];
    let mut out = Vec::with_capacity(2 + exp.len() + magnitude.len());
    out.push(0x80 | if negative { 0x40 } else { 0 } |
             if exp.len() <= 3 { (exp.len() - 1) as u8 } else { 3 });
    if exp.len() > 3 {
        out.push(exp.len() as u8);
    }
    out.extend_from_slice(&exp);
    out.extend_from_slice(magnitude);
    Ok(out)
}

fn real_parse_binary(bytes: &[u8]) -> Result<RealCandidate, String> {
    let header = bytes[0];
    if header & 0x3c != 0 {
        return Err("DER REAL requires base two and zero binary scaling.".into());
    }
    let mut cursor = 1;
    let width = if header & 3 == 3 {
        let width = usize::from(*bytes.get(cursor).ok_or("Truncated DER REAL exponent width.")?);
        cursor += 1;
        if width < 4 {
            return Err("Non-minimal DER REAL exponent format.".into());
        }
        width
    } else {
        usize::from(header & 3) + 1
    };
    let end = cursor.checked_add(width).ok_or_else(real_limit)?;
    let exp = bytes.get(cursor..end).ok_or("Truncated DER REAL exponent.")?;
    let magnitude = bytes.get(end..).ok_or("Truncated DER REAL magnitude.")?;
    if magnitude.is_empty() || magnitude[0] == 0 || magnitude.last().unwrap() & 1 == 0 {
        return Err("DER REAL magnitude must be positive, unsigned and odd.".into());
    }
    let exponent = real_parse_exponent(exp)?;
    if magnitude.len() > 16 {
        return Err(real_limit());
    }
    let mut mantissa = 0u128;
    for &byte in magnitude {
        mantissa = (mantissa << 8) | u128::from(byte);
    }
    Ok(RealCandidate::Binary { negative: header & 0x40 != 0, mantissa, exponent })
}

fn real_decimal_contents(negative: bool, mantissa: u128, exponent: i64)
    -> Result<Vec<u8>, String>
{
    let (mantissa, exponent) = real_normalize(mantissa, exponent, 10)?;
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    out.push_str(&mantissa.to_string());
    out.push_str(".E");
    if exponent == 0 {
        out.push_str("+0");
    } else {
        out.push_str(&exponent.to_string());
    }
    let mut bytes = Vec::with_capacity(1 + out.len());
    bytes.push(0x03);
    bytes.extend_from_slice(out.as_bytes());
    Ok(bytes)
}

fn real_parse_decimal(bytes: &[u8]) -> Result<RealCandidate, String> {
    let text = bytes.get(1..).ok_or("Missing DER REAL decimal text.")?;
    let negative = text.first() == Some(&b'-');
    let digits = if negative { &text[1..] } else { text };
    let point = digits.iter().position(|&byte| byte == b'.')
        .ok_or("DER REAL decimal mantissa has no point.")?;
    let mantissa_digits = &digits[..point];
    if mantissa_digits.is_empty() || mantissa_digits[0] == b'0'
        || mantissa_digits.last() == Some(&b'0')
        || !mantissa_digits.iter().all(u8::is_ascii_digit)
        || digits.get(point..point + 2) != Some(&b".E"[..])
    {
        return Err("Non-canonical DER REAL decimal mantissa.".into());
    }
    let exp_text = &digits[point + 2..];
    let exponent = if exp_text == b"+0" {
        0
    } else {
        let negative_exp = exp_text.first() == Some(&b'-');
        let exp_digits = if negative_exp { &exp_text[1..] } else { exp_text };
        if exp_digits.is_empty() || exp_digits[0] == b'0'
            || !exp_digits.iter().all(u8::is_ascii_digit)
        {
            return Err("Non-canonical DER REAL decimal exponent.".into());
        }
        let mut value = 0u64;
        for &digit in exp_digits {
            value = value.checked_mul(10)
                .and_then(|number| number.checked_add(u64::from(digit - b'0')))
                .ok_or_else(real_limit)?;
        }
        if negative_exp && value == i64::MAX as u64 + 1 {
            i64::MIN
        } else {
            let positive = i64::try_from(value).map_err(|_| real_limit())?;
            if negative_exp { -positive } else { positive }
        }
    };
    let mut mantissa = 0u128;
    for &digit in mantissa_digits {
        mantissa = mantissa.checked_mul(10)
            .and_then(|value| value.checked_add(u128::from(digit - b'0')))
            .ok_or_else(real_limit)?;
    }
    Ok(RealCandidate::Decimal { negative, mantissa, exponent })
}

pub fn real_candidate_value(tlv: Tlv<'_>) -> Result<RealCandidate, String> {
    if tlv.tag != REAL_TAG {
        return Err("Expected primitive DER REAL candidate.".into());
    }
    match tlv.value {
        [] => Ok(RealCandidate::PlusZero),
        [0x40] => Ok(RealCandidate::PlusInfinity),
        [0x41] => Ok(RealCandidate::MinusInfinity),
        [0x42] => Ok(RealCandidate::NotANumber),
        [0x43] => Ok(RealCandidate::MinusZero),
        [0x03, ..] => real_parse_decimal(tlv.value),
        [header, ..] if header & 0x80 != 0 => real_parse_binary(tlv.value),
        _ => Err("Reserved or non-canonical DER REAL selector.".into()),
    }
}

pub fn decode_real_candidate(input: &[u8]) -> Result<RealCandidate, String> {
    real_candidate_value(decode_exact(input)?)
}

pub fn encode_real_candidate(value: &RealCandidate) -> Result<Vec<u8>, String> {
    let bytes = match value {
        RealCandidate::PlusZero => return encode(REAL_TAG, &[]),
        RealCandidate::MinusZero => vec![0x43],
        RealCandidate::PlusInfinity => vec![0x40],
        RealCandidate::MinusInfinity => vec![0x41],
        RealCandidate::NotANumber => vec![0x42],
        RealCandidate::Binary { negative, mantissa, exponent } =>
            real_binary_contents(*negative, *mantissa, *exponent)?,
        RealCandidate::Decimal { negative, mantissa, exponent } =>
            real_decimal_contents(*negative, *mantissa, *exponent)?,
    };
    encode(REAL_TAG, &bytes)
}

/// Exact candidate values selected by a containing type. This does not select
/// that type's range, associated-type interpretation or notation precision.
pub enum RealCandidateConstraint<'a> {
    SingleValue(&'a RealCandidate),
    PermittedValues(&'a [RealCandidate]),
}

pub fn validate_real_candidate_constraints(
    value: &RealCandidate,
    constraints: &[RealCandidateConstraint<'_>],
) -> Result<(), String> {
    if constraints.len() > 128 {
        return Err("REAL candidate constraint limit exceeded.".into());
    }
    // An unrepresentable or numeric-zero finite candidate is not admitted by
    // an otherwise matching value constraint.
    encode_real_candidate(value)?;
    for constraint in constraints {
        match constraint {
            RealCandidateConstraint::SingleValue(expected) => {
                encode_real_candidate(expected)?;
                if value != *expected {
                    return Err("REAL candidate single-value constraint failed.".into());
                }
            }
            RealCandidateConstraint::PermittedValues(allowed) => {
                if allowed.len() > 4096 {
                    return Err("REAL candidate value-set limit exceeded.".into());
                }
                for expected in *allowed {
                    encode_real_candidate(expected)?;
                }
                if !allowed.contains(value) {
                    return Err("REAL candidate value-set constraint failed.".into());
                }
            }
        }
    }
    Ok(())
}

pub fn encode_real_candidate_constrained(
    value: &RealCandidate,
    constraints: &[RealCandidateConstraint<'_>],
) -> Result<Vec<u8>, String> {
    validate_real_candidate_constraints(value, constraints)?;
    encode_real_candidate(value)
}

pub fn decode_real_candidate_constrained(
    input: &[u8],
    constraints: &[RealCandidateConstraint<'_>],
) -> Result<RealCandidate, String> {
    let candidate = decode_real_candidate(input)?;
    validate_real_candidate_constraints(&candidate, constraints)?;
    Ok(candidate)
}

const SEQUENCE_TAG: Tag = Tag { class: TagClass::Universal, constructed: true, number: 16 };
const SET_TAG: Tag = Tag { class: TagClass::Universal, constructed: true, number: 17 };
pub const MAX_SEQUENCE_FIELDS: usize = 256;

/// The caller supplies the exact ASN.1 component tags and a value validator for
/// the selected schema. A default is its complete canonical DER encoding.
#[derive(Clone, Copy)]
pub enum SequencePresence<'a> {
    Required,
    Optional,
    Default(&'a [u8]),
}

#[derive(Clone, Copy)]
pub struct SequenceField<'a> {
    pub tag: Tag,
    pub presence: SequencePresence<'a>,
    pub validate: for<'b> fn(Tlv<'b>) -> Result<(), String>,
}

fn check_sequence_schema(fields: &[SequenceField<'_>]) -> Result<(), String> {
    if fields.len() > MAX_SEQUENCE_FIELDS {
        return Err("DER SEQUENCE schema has too many fields.".into());
    }
    for (index, field) in fields.iter().enumerate() {
        valid_tag(field.tag)?;
        if !matches!(field.presence, SequencePresence::Required)
            && fields.iter().enumerate().any(|(other, item)| index != other && item.tag == field.tag)
        {
            return Err("Ambiguous DER SEQUENCE optional field tag.".into());
        }
        if let SequencePresence::Default(default) = field.presence {
            let parsed = decode_exact(default)?;
            if parsed.tag != field.tag {
                return Err("DER SEQUENCE default has the wrong tag.".into());
            }
            (field.validate)(parsed)?;
        }
    }
    Ok(())
}

/// Decode complete children in the order of the selected ASN.1 SEQUENCE schema.
/// `None` means an absent OPTIONAL or DEFAULT component, not an empty value.
pub fn decode_sequence_fields<'a>(input: &'a [u8], fields: &[SequenceField<'_>])
    -> Result<Vec<Option<Tlv<'a>>>, String>
{
    check_sequence_schema(fields)?;
    let outer = decode_exact(input)?;
    if outer.tag != SEQUENCE_TAG {
        return Err("Expected constructed universal DER SEQUENCE.".into());
    }
    let mut cursor = outer.value;
    let mut values = Vec::new();
    values.try_reserve_exact(fields.len()).map_err(|_| "DER SEQUENCE allocation failed.")?;
    for field in fields {
        let next = if cursor.is_empty() { None } else { Some(decode_prefix(cursor)?) };
        if next.is_some_and(|child| child.tag == field.tag) {
            let child = next.unwrap();
            (field.validate)(child)?;
            if let SequencePresence::Default(default) = field.presence {
                if child.full == default {
                    return Err("DER SEQUENCE explicitly encodes a default value.".into());
                }
            }
            values.push(Some(child));
            cursor = &cursor[child.full.len()..];
        } else if matches!(field.presence, SequencePresence::Required) {
            return Err("Missing or misordered required DER SEQUENCE field.".into());
        } else {
            values.push(None);
        }
    }
    if !cursor.is_empty() {
        return Err("Duplicate or unexpected DER SEQUENCE field.".into());
    }
    Ok(values)
}

/// Encode one value per declared component. Complete children are checked
/// before inclusion; present DEFAULT values are omitted as DER requires.
pub fn encode_sequence_fields(fields: &[SequenceField<'_>], values: &[Option<&[u8]>])
    -> Result<Vec<u8>, String>
{
    check_sequence_schema(fields)?;
    if fields.len() != values.len() {
        return Err("DER SEQUENCE field count differs from schema.".into());
    }
    let mut content = Vec::new();
    for (field, value) in fields.iter().zip(values) {
        let Some(value) = value else {
            if matches!(field.presence, SequencePresence::Required) {
                return Err("Missing required DER SEQUENCE field.".into());
            }
            continue;
        };
        let child = decode_exact(value)?;
        if child.tag != field.tag {
            return Err("Wrong DER SEQUENCE field tag or order.".into());
        }
        (field.validate)(child)?;
        if matches!(field.presence, SequencePresence::Default(default) if default == *value) {
            continue;
        }
        let size = content.len().checked_add(value.len()).ok_or("DER SEQUENCE size overflow.")?;
        if size > MAX_VALUE_BYTES {
            return Err("DER SEQUENCE exceeds the finite size limit.".into());
        }
        content.try_reserve(value.len()).map_err(|_| "DER SEQUENCE allocation failed.")?;
        content.extend_from_slice(value);
    }
    encode(SEQUENCE_TAG, &content)
}

pub const MAX_SEQUENCE_OF_ELEMENTS: usize = 8192;

/// Decode complete SEQUENCE OF members in their original order. The selected
/// element validator applies its own schema and any nonempty key constraint.
pub fn decode_sequence_of<'a>(input: &'a [u8], element_tag: Tag,
    validate: for<'b> fn(Tlv<'b>) -> Result<(), String>) -> Result<Vec<Tlv<'a>>, String>
{
    valid_tag(element_tag)?;
    let outer = decode_exact(input)?;
    if outer.tag != SEQUENCE_TAG {
        return Err("Expected constructed universal DER SEQUENCE OF.".into());
    }
    let mut cursor = outer.value;
    let mut values = Vec::new();
    while !cursor.is_empty() {
        if values.len() >= MAX_SEQUENCE_OF_ELEMENTS {
            return Err("DER SEQUENCE OF has too many elements.".into());
        }
        let child = decode_prefix(cursor)?;
        if child.tag != element_tag {
            return Err("Wrong DER SEQUENCE OF element type.".into());
        }
        validate(child)?;
        values.try_reserve(1).map_err(|_| "DER SEQUENCE OF allocation failed.")?;
        values.push(child);
        cursor = &cursor[child.full.len()..];
    }
    Ok(values)
}

/// Encode already typed, complete children without sorting them. The generic
/// grammar permits zero members; a key schema can require one or more.
pub fn encode_sequence_of(element_tag: Tag,
    validate: for<'b> fn(Tlv<'b>) -> Result<(), String>, values: &[&[u8]])
    -> Result<Vec<u8>, String>
{
    valid_tag(element_tag)?;
    if values.len() > MAX_SEQUENCE_OF_ELEMENTS {
        return Err("DER SEQUENCE OF has too many elements.".into());
    }
    let mut content = Vec::new();
    for value in values {
        let child = decode_exact(value)?;
        if child.tag != element_tag {
            return Err("Wrong DER SEQUENCE OF element type.".into());
        }
        validate(child)?;
        let size = content.len().checked_add(value.len()).ok_or("DER SEQUENCE OF size overflow.")?;
        if size > MAX_VALUE_BYTES {
            return Err("DER SEQUENCE OF exceeds the finite size limit.".into());
        }
        content.try_reserve(value.len()).map_err(|_| "DER SEQUENCE OF allocation failed.")?;
        content.extend_from_slice(value);
    }
    encode(SEQUENCE_TAG, &content)
}

pub const MAX_SET_OF_ELEMENTS: usize = 8192;

// X.690 11.6 pads only for comparison. No padding enters an encoded member.
fn set_of_order(left: &[u8], right: &[u8]) -> Ordering {
    for index in 0..left.len().max(right.len()) {
        match left.get(index).copied().unwrap_or(0).cmp(&right.get(index).copied().unwrap_or(0)) {
            Ordering::Equal => {}
            order => return order,
        }
    }
    Ordering::Equal
}

/// Decode a selected SET OF schema, refusing any noncanonical member order.
/// The caller applies the selected type and cardinality constraints.
pub fn decode_set_of<'a>(input: &'a [u8], element_tag: Tag,
    validate: for<'b> fn(Tlv<'b>) -> Result<(), String>) -> Result<Vec<Tlv<'a>>, String>
{
    valid_tag(element_tag)?;
    let outer = decode_exact(input)?;
    if outer.tag != SET_TAG {
        return Err("Expected constructed universal DER SET OF.".into());
    }
    let mut cursor = outer.value;
    let mut values: Vec<Tlv<'a>> = Vec::new();
    while !cursor.is_empty() {
        if values.len() >= MAX_SET_OF_ELEMENTS {
            return Err("DER SET OF has too many elements.".into());
        }
        let child = decode_prefix(cursor)?;
        if child.tag != element_tag {
            return Err("Wrong DER SET OF element type.".into());
        }
        validate(child)?;
        if values.last().is_some_and(|previous| set_of_order(previous.full, child.full) == Ordering::Greater) {
            return Err("DER SET OF elements are not in canonical order.".into());
        }
        values.try_reserve(1).map_err(|_| "DER SET OF allocation failed.")?;
        values.push(child);
        cursor = &cursor[child.full.len()..];
    }
    Ok(values)
}

/// Encode complete selected-type members in canonical SET OF order. Equal
/// encodings remain duplicated; comparison padding is never emitted.
pub fn encode_set_of(element_tag: Tag,
    validate: for<'b> fn(Tlv<'b>) -> Result<(), String>, values: &[&[u8]])
    -> Result<Vec<u8>, String>
{
    valid_tag(element_tag)?;
    if values.len() > MAX_SET_OF_ELEMENTS {
        return Err("DER SET OF has too many elements.".into());
    }
    let mut members = Vec::new();
    members.try_reserve_exact(values.len()).map_err(|_| "DER SET OF allocation failed.")?;
    let mut size = 0usize;
    for value in values {
        let child = decode_exact(value)?;
        if child.tag != element_tag {
            return Err("Wrong DER SET OF element type.".into());
        }
        validate(child)?;
        size = size.checked_add(value.len()).ok_or("DER SET OF size overflow.")?;
        if size > MAX_VALUE_BYTES {
            return Err("DER SET OF exceeds the finite size limit.".into());
        }
        members.push(*value);
    }
    members.sort_by(|left, right| set_of_order(left, right));
    let mut content = Vec::new();
    content.try_reserve_exact(size).map_err(|_| "DER SET OF allocation failed.")?;
    for member in members {
        content.extend_from_slice(member);
    }
    encode(SET_TAG, &content)
}

pub const MAX_SET_COMPONENTS: usize = 256;
pub const MAX_SET_ALTERNATIVE_TAGS: usize = 512;

/// A SET component has one actual outermost tag, or one of the declared tags
/// when the component is an untagged CHOICE. The selected alternative's
/// validator checks its complete canonical value. Presence and DEFAULT use
/// the shared component rules also used for SEQUENCE.
#[derive(Clone, Copy)]
pub struct SetComponent<'a> {
    pub alternatives: &'a [ChoiceAlternative],
    pub presence: SequencePresence<'a>,
}

// X.690 11.5 uses the X.680 outermost tag order, not SET OF's byte order.
// Form, identifier width, length and contents never decide SET priority.
fn set_tag_order(tag: Tag) -> (u8, u32) {
    let class = match tag.class {
        TagClass::Universal => 0,
        TagClass::Application => 1,
        TagClass::ContextSpecific => 2,
        TagClass::Private => 3,
    };
    (class, tag.number)
}

fn check_set_schema(components: &[SetComponent<'_>]) -> Result<(), String> {
    if components.len() > MAX_SET_COMPONENTS {
        return Err("DER SET schema has too many components.".into());
    }
    let mut tags = Vec::new();
    for component in components {
        check_choice_schema(component.alternatives)?;
        for alternative in component.alternatives {
            let order = set_tag_order(alternative.tag);
            if tags.contains(&order) {
                return Err("Ambiguous DER SET component outermost tag.".into());
            }
            if tags.len() >= MAX_SET_ALTERNATIVE_TAGS {
                return Err("DER SET schema has too many alternative tags.".into());
            }
            tags.try_reserve(1).map_err(|_| "DER SET schema allocation failed.")?;
            tags.push(order);
        }
        if let SequencePresence::Default(default) = component.presence {
            let parsed = decode_exact(default)?;
            let selected = component.alternatives.iter().find(|item| item.tag == parsed.tag)
                .ok_or("DER SET default has an undeclared tag or form.")?;
            (selected.validate)(parsed)?;
        }
    }
    Ok(())
}

/// Decode a schema SET in actual outermost tag order. `None` means an absent
/// OPTIONAL or DEFAULT component; a DEFAULT absence has its declared value.
pub fn decode_set_components<'a>(input: &'a [u8], components: &[SetComponent<'_>])
    -> Result<Vec<Option<Tlv<'a>>>, String>
{
    check_set_schema(components)?;
    let outer = decode_exact(input)?;
    if outer.tag != SET_TAG {
        return Err("Expected constructed universal DER SET.".into());
    }
    let mut values = Vec::new();
    values.try_reserve_exact(components.len()).map_err(|_| "DER SET allocation failed.")?;
    values.resize(components.len(), None);
    let mut cursor = outer.value;
    let mut previous = None;
    while !cursor.is_empty() {
        let child = decode_prefix(cursor)?;
        let order = set_tag_order(child.tag);
        if previous.is_some_and(|prior| order <= prior) {
            return Err("DER SET components are not in outermost tag order.".into());
        }
        let (index, selected) = components.iter().enumerate()
            .find_map(|(index, component)| component.alternatives.iter()
                .find(|item| item.tag == child.tag).map(|item| (index, item)))
            .ok_or("Unknown DER SET component tag or form.")?;
        if values[index].is_some() {
            return Err("Duplicate DER SET component.".into());
        }
        (selected.validate)(child)?;
        if matches!(components[index].presence, SequencePresence::Default(default) if default == child.full) {
            return Err("DER SET explicitly encodes a default value.".into());
        }
        values[index] = Some(child);
        previous = Some(order);
        cursor = &cursor[child.full.len()..];
    }
    if components.iter().zip(&values).any(|(component, value)|
        matches!(component.presence, SequencePresence::Required) && value.is_none())
    {
        return Err("Missing required DER SET component.".into());
    }
    Ok(values)
}

/// Encode one schema value per component; actual CHOICE selections determine
/// their own tag priority. Explicit DEFAULT values are omitted canonically.
pub fn encode_set_components(components: &[SetComponent<'_>], values: &[Option<&[u8]>])
    -> Result<Vec<u8>, String>
{
    check_set_schema(components)?;
    if components.len() != values.len() {
        return Err("DER SET component count differs from schema.".into());
    }
    let mut selected = Vec::new();
    selected.try_reserve_exact(values.len()).map_err(|_| "DER SET allocation failed.")?;
    let mut size = 0usize;
    for (component, value) in components.iter().zip(values) {
        let Some(value) = value else {
            if matches!(component.presence, SequencePresence::Required) {
                return Err("Missing required DER SET component.".into());
            }
            continue;
        };
        let parsed = decode_exact(value)?;
        let alternative = component.alternatives.iter().find(|item| item.tag == parsed.tag)
            .ok_or("Wrong DER SET component tag or form.")?;
        (alternative.validate)(parsed)?;
        if matches!(component.presence, SequencePresence::Default(default) if default == *value) {
            continue;
        }
        size = size.checked_add(value.len()).ok_or("DER SET size overflow.")?;
        if size > MAX_VALUE_BYTES {
            return Err("DER SET exceeds the finite size limit.".into());
        }
        selected.push((set_tag_order(parsed.tag), *value));
    }
    selected.sort_by_key(|item| item.0);
    let mut content = Vec::new();
    content.try_reserve_exact(size).map_err(|_| "DER SET allocation failed.")?;
    for (_, value) in selected {
        content.extend_from_slice(value);
    }
    encode(SET_TAG, &content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boolean_codec_preserves_typed_value_and_canonical_bytes() {
        for (value, bytes) in [(false, &[1, 1, 0][..]), (true, &[1, 1, 0xff][..])] {
            assert_eq!(encode_boolean(value).unwrap(), bytes);
            assert_eq!(decode_boolean(bytes).unwrap(), value);
            assert_eq!(boolean_value(decode_prefix(&[bytes, &[2, 1, 1]].concat()).unwrap()).unwrap(), value);
        }
    }

    #[test]
    fn boolean_rejects_ber_true_wrong_type_form_length_and_trailing_data() {
        for bytes in [
            &[1, 1, 1][..], &[1, 1, 0x7f], &[1, 1, 0x80], &[1, 0],
            &[1, 2, 0, 0], &[0x21, 1, 0xff], &[0x81, 1, 0xff],
            &[2, 1, 0xff], &[0x0c, 1, b'1'], &[1, 0x81, 1, 0xff],
            &[1, 1], &[1, 2, 0xff], &[1, 1, 0, 1, 1, 0xff],
        ] {
            assert!(decode_boolean(bytes).is_err(), "accepted {bytes:?}");
        }
        let integer = decode_exact(&[2, 1, 1]).unwrap();
        assert!(boolean_value(integer).is_err());
    }

    #[test]
    fn round_trip_classes_tags_forms_and_lengths() {
        for class in [TagClass::Universal, TagClass::Application, TagClass::ContextSpecific, TagClass::Private] {
            for constructed in [false, true] {
                for number in [1, 30, 31, 127, 128, 16383, 16384, u32::MAX] {
                    for length in [0, 127, 128, 255, 256, 65535, 65536] {
                        let tag = Tag { class, constructed, number };
                        let value = vec![0xa5; length];
                        let bytes = encode(tag, &value).unwrap();
                        let decoded = decode_exact(&bytes).unwrap();
                        assert_eq!(decoded.tag, tag);
                        assert_eq!(decoded.value, value);
                        assert_eq!(decoded.full, bytes);
                    }
                }
            }
        }
    }

    #[test]
    fn rejects_noncanonical_or_unbounded_frames() {
        for bytes in [
            vec![], vec![0x02], vec![0x1f], vec![0x1f, 0x81],
            vec![0x1f, 0x80, 0x1f, 0], vec![0x1f, 0x1e, 0],
            vec![0x1f, 0x90, 0x80, 0x80, 0x80, 0x00, 0],
            vec![0, 0], vec![0x20, 0], vec![0x02, 0x80],
            vec![0x02, 0x81], vec![0x02, 0x81, 0x7f],
            vec![0x02, 0x82, 0, 0x80], vec![0x02, 0x84, 1, 0, 0, 0],
            vec![0x02, 0x82, 1, 0], vec![0x02, 1],
        ] {
            assert!(decode_prefix(&bytes).is_err(), "accepted {bytes:?}");
        }
        assert!(decode_exact(&[2, 0, 2, 0]).is_err());
        assert!(encode(Tag { class: TagClass::Universal, constructed: false, number: 0 }, &[]).is_err());
        assert!(encode(Tag { class: TagClass::Universal, constructed: false, number: 2 }, &vec![0; MAX_VALUE_BYTES + 1]).is_err());
    }

    #[test]
    fn nested_input_is_bounded_by_outer_value() {
        let outer = [0x30, 3, 0x02, 1, 9, 0x02, 1, 10];
        let parsed = decode_prefix(&outer).unwrap();
        assert_eq!(parsed.full.len(), 5);
        assert_eq!(decode_exact(parsed.value).unwrap().value, &[9]);
        assert!(decode_exact(&outer).is_err());
        let malformed = decode_prefix(&[0x30, 2, 0x02, 1, 9]).unwrap();
        assert!(decode_prefix(malformed.value).is_err());
    }

    #[test]
    fn integer_signed_zero_and_sign_bit_boundaries() {
        for (number, bytes) in [
            (0, &[2, 1, 0][..]), (1, &[2, 1, 1]), (127, &[2, 1, 0x7f]),
            (128, &[2, 2, 0, 0x80]), (255, &[2, 2, 0, 0xff]),
            (256, &[2, 2, 1, 0]), (-1, &[2, 1, 0xff]),
            (-128, &[2, 1, 0x80]), (-129, &[2, 2, 0xff, 0x7f]),
            (-256, &[2, 2, 0xff, 0]),
        ] {
            assert_eq!(encode_integer_i128(number).unwrap(), bytes);
            assert_eq!(decode_integer(bytes).unwrap(), &bytes[2..]);
        }
        for number in [i128::MIN, i128::MIN + 1, -65537, 65536, i128::MAX] {
            let encoded = encode_integer_i128(number).unwrap();
            let value = decode_integer(&encoded).unwrap();
            assert_eq!(encode_integer(value).unwrap(), encoded);
            assert_eq!(value[0] & 0x80 != 0, number < 0);
        }
    }

    #[test]
    fn integer_rejects_nonminimal_constructed_and_wrong_tags() {
        for value in [&[][..], &[0, 0], &[0, 0x7f], &[0xff, 0xff], &[0xff, 0x80]] {
            assert!(validate_integer_contents(value).is_err());
            assert!(encode_integer(value).is_err());
        }
        for bytes in [
            &[2, 0][..], &[2, 2, 0, 1], &[2, 2, 0xff, 0xff],
            &[0x22, 1, 0], &[0x82, 1, 0], &[3, 1, 0],
            &[2, 0x81, 1, 0], &[2, 2, 0], &[2, 1],
        ] {
            assert!(decode_integer(bytes).is_err(), "accepted {bytes:?}");
        }
        assert!(decode_integer(&[2, 1, 0, 2, 1, 1]).is_err());
        assert_eq!(integer_value(decode_prefix(&[2, 1, 0, 2, 1, 1]).unwrap()).unwrap(), &[0]);
        let wide = vec![1; 128];
        let frame = encode_integer(&wide).unwrap();
        assert_eq!(&frame[..3], &[2, 0x81, 0x80]);
        assert_eq!(decode_integer(&frame).unwrap(), wide);
        assert!(validate_integer_contents(&vec![1; MAX_VALUE_BYTES + 1]).is_err());
    }

    #[test]
    fn bit_string_preserves_exact_bits_and_named_form_trims_only_when_requested() {
        let x690_example = [3, 7, 4, 0x0a, 0x3b, 0x5f, 0x29, 0x1c, 0xd0];
        assert_eq!(decode_bit_string(&x690_example).unwrap(), (&x690_example[3..], 4));
        assert_eq!(encode_bit_string(&x690_example[3..], 4).unwrap(), x690_example);
        for (bits, unused) in [(&[][..], 0), (&[0x80][..], 7), (&[0x80, 0][..], 0),
                               (&[0xff, 0xf0][..], 4), (&[0][..], 0)] {
            let frame = encode_bit_string(bits, unused).unwrap();
            assert_eq!(decode_bit_string(&frame).unwrap(), (bits, unused));
        }
        assert_eq!(encode_named_bit_string(&[0x80, 0], 0).unwrap(), [3, 2, 7, 0x80]);
        assert_eq!(encode_named_bit_string(&[0, 0], 0).unwrap(), [3, 1, 0]);
        assert_eq!(decode_named_bit_string(&[3, 2, 7, 0x80]).unwrap(), (&[0x80][..], 7));
        assert!(decode_named_bit_string(&[3, 2, 0, 0x80]).is_err());
        assert!(decode_named_bit_string(&[3, 2, 0, 0]).is_err());
    }

    #[test]
    fn bit_string_rejects_malformed_constructed_and_oversized_values() {
        for frame in [
            &[3, 0][..], &[3, 1, 1], &[3, 2, 8, 0], &[3, 2, 1, 1],
            &[3, 2, 7, 0x81], &[0x23, 1, 0], &[0x83, 1, 0],
            &[3, 0x81, 1, 0], &[3, 2, 0], &[3, 1], &[3, 1, 0, 0],
        ] {
            assert!(decode_bit_string(frame).is_err(), "accepted {frame:?}");
        }
        for (bits, unused) in [(&[][..], 1), (&[0][..], 8), (&[0x81][..], 7)] {
            assert!(encode_bit_string(bits, unused).is_err());
            assert!(encode_named_bit_string(bits, unused).is_err());
        }
        assert!(encode_bit_string(&vec![0; MAX_VALUE_BYTES], 0).is_err());
        let bits = vec![0xff; MAX_VALUE_BYTES - 1];
        let frame = encode_bit_string(&bits, 0).unwrap();
        assert_eq!(decode_bit_string(&frame).unwrap(), (bits.as_slice(), 0));
    }

    #[test]
    fn octet_string_preserves_empty_zero_and_uninterpreted_octets() {
        for (value, frame) in [
            (&[][..], &[4, 0][..]),
            (&[0][..], &[4, 1, 0]),
            (&[0, 0xff, 2, 1][..], &[4, 4, 0, 0xff, 2, 1]),
        ] {
            assert_eq!(encode_octet_string(value).unwrap(), frame);
            assert_eq!(decode_octet_string(frame).unwrap(), value);
        }
        for size in [127, 128, 255, 256, MAX_VALUE_BYTES] {
            let mut value = vec![0xa5; size];
            value[size - 1] = 0;
            let frame = encode_octet_string(&value).unwrap();
            assert_eq!(decode_octet_string(&frame).unwrap(), value);
        }
    }

    #[test]
    fn octet_string_rejects_constructed_and_malformed_frames() {
        for frame in [
            &[][..], &[4], &[4, 1], &[4, 0x81],
            &[4, 0x81, 1, 0], &[0x24, 0], &[0x84, 0],
            &[2, 1, 0], &[4, 0, 4, 0],
        ] {
            assert!(decode_octet_string(frame).is_err(), "accepted {frame:?}");
        }
        assert!(encode_octet_string(&vec![0; MAX_VALUE_BYTES + 1]).is_err());
        let nested = [4, 2, 2, 1];
        assert_eq!(decode_octet_string(&nested).unwrap(), &[2, 1]);
    }

    #[test]
    fn null_is_present_primitive_and_empty() {
        assert_eq!(encode_null().unwrap(), [5, 0]);
        assert_eq!(decode_null(&[5, 0]), Ok(()));
        assert_eq!(null_value(decode_prefix(&[5, 0, 2, 1, 0]).unwrap()), Ok(()));
        assert!(decode_null(&[]).is_err());
    }

    #[test]
    fn null_rejects_nonempty_constructed_and_noncanonical_frames() {
        for frame in [
            &[][..], &[5], &[5, 1], &[5, 1, 0], &[0x25, 0],
            &[0x85, 0], &[4, 0], &[5, 0x81, 0], &[5, 0, 5, 0],
        ] {
            assert!(decode_null(frame).is_err(), "accepted {frame:?}");
        }
        assert!(null_value(decode_prefix(&[5, 1, 0]).unwrap()).is_err());
    }

    #[test]
    fn oid_packs_first_two_arcs_and_preserves_known_values() {
        for (arcs, frame) in [
            (vec![vec![0], vec![0]], vec![6, 1, 0]),
            (vec![vec![0], vec![39]], vec![6, 1, 39]),
            (vec![vec![1], vec![0]], vec![6, 1, 40]),
            (vec![vec![1], vec![39]], vec![6, 1, 79]),
            (vec![vec![2], vec![0]], vec![6, 1, 80]),
            (vec![vec![2], vec![3, 231], vec![3]], vec![6, 3, 0x88, 0x37, 3]),
        ] {
            assert_eq!(encode_oid(&arcs).unwrap(), frame);
            assert_eq!(decode_oid(&frame).unwrap(), arcs);
        }
        let rsa_encryption = [6, 9, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 1, 1];
        let arcs = decode_oid(&rsa_encryption).unwrap();
        assert_eq!(&arcs[..3], &[vec![1], vec![2], vec![3, 72]]);
        assert_eq!(encode_oid(&arcs).unwrap(), rsa_encryption);
        assert_ne!(decode_oid(&[6, 1, 42]).unwrap(), decode_oid(&[6, 1, 43]).unwrap());
    }

    #[test]
    fn oid_large_arcs_round_trip_without_machine_integer_truncation() {
        let mut large = vec![0xff; 128];
        large[0] = 0x80;
        let arcs = vec![vec![2], large, vec![0], vec![0x80, 0, 1]];
        let frame = encode_oid(&arcs).unwrap();
        assert!(frame.len() > 64);
        assert_eq!(decode_oid(&frame).unwrap(), arcs);
        assert_eq!(encode_oid(&decode_oid(&frame).unwrap()).unwrap(), frame);
    }

    #[test]
    fn oid_refuses_nonminimal_truncated_wrong_tag_and_invalid_roots() {
        for frame in [
            &[][..], &[6], &[6, 0], &[6, 1], &[0x26, 1, 0], &[0x86, 1, 0],
            &[6, 2, 0x80, 0], &[6, 1, 0x81], &[6, 2, 0x81, 0x80],
            &[6, 0x81, 1, 0], &[6, 1, 0, 6, 1, 0],
        ] {
            assert!(decode_oid(frame).is_err(), "accepted {frame:?}");
        }
        for arcs in [
            vec![], vec![vec![2]], vec![vec![3], vec![0]],
            vec![vec![0], vec![40]], vec![vec![1], vec![40]],
            vec![vec![2], vec![]], vec![vec![2], vec![0, 1]],
        ] {
            assert!(encode_oid(&arcs).is_err(), "encoded {arcs:?}");
        }
        assert!(encode_oid(&[vec![2], vec![1; MAX_OID_ARC_BYTES + 1]]).is_err());
        assert!(encode_oid(&vec![vec![0]; MAX_OID_ARCS + 1]).is_err());
        let mut huge_subidentifier = vec![0x81; 5_000];
        *huge_subidentifier.last_mut().unwrap() = 1;
        let huge_frame = encode(OID_TAG, &huge_subidentifier).unwrap();
        assert!(decode_oid(&huge_frame).is_err());
    }

    #[test]
    fn relative_oid_encodes_each_arc_without_absolute_root_packing() {
        let base = vec![vec![1], vec![2], vec![3]];
        for (arcs, frame) in [
            (vec![vec![0]], vec![13, 1, 0]),
            (vec![vec![40], vec![0], vec![128]], vec![13, 4, 40, 0, 0x81, 0]),
            (vec![vec![2], vec![3, 231]], vec![13, 3, 2, 0x87, 0x67]),
        ] {
            let value = RelativeOid { base: base.clone(), arcs };
            assert_eq!(encode_relative_oid(&value).unwrap(), frame);
            assert_eq!(decode_relative_oid(&frame, &base).unwrap(), value);
            assert_ne!(frame[0], OID_TAG.number as u8);
        }
    }

    #[test]
    fn relative_oid_keeps_starting_node_out_of_contents_and_identity() {
        let first = vec![vec![1], vec![2], vec![3]];
        let second = vec![vec![2], vec![5], vec![4]];
        let encoding = [13, 2, 0, 40];
        let one = decode_relative_oid(&encoding, &first).unwrap();
        let two = decode_relative_oid(&encoding, &second).unwrap();
        assert_ne!(one, two);
        assert_eq!(one.arcs, two.arcs);
        assert_eq!(encode_relative_oid(&one).unwrap(), encoding);
        assert_eq!(encode_relative_oid(&two).unwrap(), encoding);
    }

    #[test]
    fn relative_oid_large_arcs_and_finite_limits() {
        let base = vec![vec![2], vec![0]];
        let mut large = vec![0xff; 128];
        large[0] = 0x80;
        let value = RelativeOid { base: base.clone(), arcs: vec![large, vec![0]] };
        let frame = encode_relative_oid(&value).unwrap();
        assert!(frame.len() > 128);
        assert_eq!(decode_relative_oid(&frame, &base).unwrap(), value);
        assert!(encode_relative_oid(&RelativeOid { base: base.clone(), arcs: vec![] }).is_err());
        assert!(encode_relative_oid(&RelativeOid { base: base.clone(), arcs: vec![vec![0, 1]] }).is_err());
        assert!(encode_relative_oid(&RelativeOid { base: base.clone(), arcs: vec![vec![1; MAX_OID_ARC_BYTES + 1]] }).is_err());
        assert!(encode_relative_oid(&RelativeOid { base: base.clone(), arcs: vec![vec![0]; MAX_OID_ARCS + 1] }).is_err());
        let huge = encode(RELATIVE_OID_TAG, &vec![0; MAX_OID_ARCS + 1]).unwrap();
        assert!(decode_relative_oid(&huge, &base).is_err());
    }

    #[test]
    fn relative_oid_refuses_bad_tag_form_groups_and_bounds() {
        let base = vec![vec![1], vec![2]];
        for frame in [
            &[][..], &[13][..], &[13, 0][..], &[0x2d, 1, 0][..],
            &[6, 1, 0][..], &[13, 2, 0x80, 0][..], &[13, 1, 0x81][..],
            &[13, 2, 0x81, 0x80][..], &[13, 0x81, 1, 0][..],
            &[13, 1, 0, 13, 1, 0][..],
        ] {
            assert!(decode_relative_oid(frame, &base).is_err(), "accepted {frame:?}");
        }
        assert!(decode_relative_oid(&[13, 1, 0], &[vec![3], vec![0]]).is_err());
        assert!(encode_relative_oid(&RelativeOid { base: vec![vec![0]], arcs: vec![vec![0]] }).is_err());
        let mut huge_arc = vec![0x81; 5_000];
        *huge_arc.last_mut().unwrap() = 1;
        let huge_frame = encode(RELATIVE_OID_TAG, &huge_arc).unwrap();
        assert!(decode_relative_oid(&huge_frame, &base).is_err());
    }

    fn generalized_time_example() -> GeneralizedTime {
        GeneralizedTime {
            year: 2000, month: 2, day: 29, hour: 17, minute: 23,
            second: 45, fraction: Vec::new(),
        }
    }

    #[test]
    fn generalized_time_round_trips_canonical_utc_and_exact_fraction() {
        let mut value = generalized_time_example();
        assert_eq!(encode_generalized_time(&value).unwrap(), b"\x18\x0f20000229172345Z");
        assert_eq!(decode_generalized_time(b"\x18\x0f20000229172345Z").unwrap(), value);
        value.fraction = b"0012300".to_vec();
        let canonical = encode_generalized_time(&value).unwrap();
        assert_eq!(canonical, encode(GENERALIZED_TIME_TAG, b"20000229172345.00123Z").unwrap());
        value.fraction = b"00123".to_vec();
        assert_eq!(decode_generalized_time(&canonical).unwrap(), value);
        value.fraction = b"000".to_vec();
        assert_eq!(encode_generalized_time(&value).unwrap(), b"\x18\x0f20000229172345Z");
        value.fraction = [vec![b'0'; 120], vec![b'7']].concat();
        assert_eq!(decode_generalized_time(&encode_generalized_time(&value).unwrap()).unwrap(), value);
    }

    #[test]
    fn generalized_time_calendar_keeps_year_zero_and_gregorian_boundaries() {
        let mut value = generalized_time_example();
        value.year = 0;
        assert_eq!(encode_generalized_time(&value).unwrap(), b"\x18\x0f00000229172345Z");
        value.year = 1900;
        assert!(encode_generalized_time(&value).is_err());
        value.year = 2100;
        assert!(encode_generalized_time(&value).is_err());
        value.year = 2000;
        value.hour = 24;
        assert!(encode_generalized_time(&value).is_err());
        value.hour = 0;
        value.minute = 0;
        value.second = 0;
        value.year = 9999;
        value.month = 12;
        value.day = 31;
        assert_eq!(encode_generalized_time(&value).unwrap(), b"\x18\x0f99991231000000Z");
        value.year = 10000;
        assert!(encode_generalized_time(&value).is_err());
    }

    #[test]
    fn generalized_time_admission_requires_early_year_and_leap_evidence() {
        let mut value = generalized_time_example();
        let mut context = GeneralizedTimeAdmission {
            early_year_agreement: None, leap_coverage: None,
            validate_last_second_occurrence: false,
        };
        value.year = 0;
        assert_eq!(admit_generalized_time(&value, context), Err(TimeAdmissionError::ContextUnavailable));
        context.early_year_agreement = Some(false);
        assert_eq!(admit_generalized_time(&value, context), Err(TimeAdmissionError::InapplicableOccurrence));
        context.early_year_agreement = Some(true);
        assert_eq!(admit_generalized_time(&value, context), Ok(()));
        value.year = 2000;
        value.hour = 23;
        value.minute = 59;
        value.second = 60;
        assert_eq!(admit_generalized_time(&value, context), Err(TimeAdmissionError::ContextUnavailable));
        context.leap_coverage = Some(LeapCoverage { year: 2000, month: 2, day: 29, change: None });
        assert_eq!(admit_generalized_time(&value, context), Err(TimeAdmissionError::InapplicableOccurrence));
        context.leap_coverage.as_mut().unwrap().change = Some(LeapChange::Positive);
        assert_eq!(admit_generalized_time(&value, context), Ok(()));
        value.minute = 58;
        assert_eq!(admit_generalized_time(&value, context), Err(TimeAdmissionError::InapplicableOccurrence));
        value.minute = 59;
        context.leap_coverage.as_mut().unwrap().day = 28;
        assert_eq!(admit_generalized_time(&value, context), Err(TimeAdmissionError::ContextUnavailable));
    }

    #[test]
    fn generalized_time_negative_leap_context_is_explicit_and_synthetic() {
        let mut value = generalized_time_example();
        value.hour = 23;
        value.minute = 59;
        value.second = 59;
        let mut context = GeneralizedTimeAdmission {
            early_year_agreement: None, leap_coverage: None,
            validate_last_second_occurrence: true,
        };
        assert_eq!(admit_generalized_time(&value, context), Err(TimeAdmissionError::ContextUnavailable));
        context.leap_coverage = Some(LeapCoverage { year: 2000, month: 2, day: 29,
                                                   change: Some(LeapChange::Negative) });
        assert_eq!(admit_generalized_time(&value, context), Err(TimeAdmissionError::InapplicableOccurrence));
        context.leap_coverage.as_mut().unwrap().change = None;
        assert_eq!(admit_generalized_time(&value, context), Ok(()));
        context.validate_last_second_occurrence = false;
        context.leap_coverage = None;
        assert_eq!(admit_generalized_time(&value, context), Ok(()));
    }

    #[test]
    fn generalized_time_refuses_noncanonical_and_malformed_wire_values() {
        for bytes in [
            b"20000229172345.0Z".as_slice(), b"20000229172345.0012300Z",
            b"20000229172345.Z", b"20000229172345,1Z", b"200002291723Z",
            b"20000229242345Z", b"20000229252345Z", b"19000229172345Z",
            b"21000229172345Z", b"20000229172345+0000", b"20000229172345 Z",
            b"20000229172345.\xffZ",
        ] {
            assert!(decode_generalized_time(&encode(GENERALIZED_TIME_TAG, bytes).unwrap()).is_err(),
                    "accepted {bytes:?}");
        }
        for frame in [&[][..], &[0x18][..], &[0x18, 0][..],
                      &[0x38, 0][..], &[0x17, 0][..],
                      &[0x18, 0x81, 15][..], &[0x18, 1, 0][..]] {
            assert!(decode_generalized_time(frame).is_err());
        }
        let mut too_large = generalized_time_example();
        too_large.fraction = vec![b'1'; MAX_VALUE_BYTES];
        assert!(encode_generalized_time(&too_large).is_err());
    }

    fn utc_time_example() -> UtcTime {
        UtcTime { year_digits: 1, month: 1, day: 2, hour: 17, minute: 23, second: 45 }
    }

    fn utc_time_context(year: Option<u16>) -> UtcTimeAdmission {
        UtcTimeAdmission { full_year: year, leap_coverage: None,
                           validate_last_second_occurrence: false }
    }

    #[test]
    fn utc_time_uses_tag_23_fixed_seconds_and_explicit_full_year() {
        let value = utc_time_example();
        let frame = b"\x17\x0d010102172345Z";
        assert_eq!(decode_utc_time(frame).unwrap(), value);
        assert_eq!(encode_utc_time(&value, utc_time_context(Some(2001))).unwrap(), frame);
        assert_eq!(admit_utc_time(&value, utc_time_context(None)),
                   Err(TimeAdmissionError::ContextUnavailable));
        assert_eq!(admit_utc_time(&value, utc_time_context(Some(1901))), Ok(()));
        assert_eq!(admit_utc_time(&value, utc_time_context(Some(2000))),
                   Err(TimeAdmissionError::InapplicableOccurrence));
    }

    #[test]
    fn utc_time_february_29_depends_on_bound_century() {
        let value = decode_utc_time(b"\x17\x0d000229172345Z").unwrap();
        assert_eq!(admit_utc_time(&value, utc_time_context(None)),
                   Err(TimeAdmissionError::ContextUnavailable));
        assert_eq!(admit_utc_time(&value, utc_time_context(Some(2000))), Ok(()));
        assert_eq!(admit_utc_time(&value, utc_time_context(Some(1900))),
                   Err(TimeAdmissionError::InapplicableOccurrence));
        assert_eq!(admit_utc_time(&value, utc_time_context(Some(2001))),
                   Err(TimeAdmissionError::InapplicableOccurrence));
        assert_eq!(encode_utc_time(&value, utc_time_context(Some(1900))),
                   Err(UtcTimeCodecError::Admission(TimeAdmissionError::InapplicableOccurrence)));
    }

    #[test]
    fn utc_time_year_rollover_and_negative_leap_evidence() {
        let before = UtcTime { year_digits: 99, month: 12, day: 31,
                               hour: 23, minute: 59, second: 59 };
        let after = UtcTime { year_digits: 0, month: 1, day: 1,
                              hour: 0, minute: 0, second: 0 };
        assert_eq!(encode_utc_time(&before, utc_time_context(Some(1999))).unwrap(),
                   b"\x17\x0d991231235959Z");
        assert_eq!(encode_utc_time(&after, utc_time_context(Some(2000))).unwrap(),
                   b"\x17\x0d000101000000Z");
        let mut context = utc_time_context(Some(1999));
        context.validate_last_second_occurrence = true;
        assert_eq!(admit_utc_time(&before, context), Err(TimeAdmissionError::ContextUnavailable));
        context.leap_coverage = Some(LeapCoverage {
            year: 1999, month: 12, day: 31, change: Some(LeapChange::Negative),
        });
        assert_eq!(admit_utc_time(&before, context), Err(TimeAdmissionError::InapplicableOccurrence));
        context.leap_coverage.as_mut().unwrap().change = None;
        assert_eq!(admit_utc_time(&before, context), Ok(()));
    }

    #[test]
    fn utc_time_refuses_noncanonical_frames_and_invalid_fields() {
        for bytes in [
            b"0101021723Z".as_slice(), b"010102172345.1Z", b"010102172345+0000",
            b"010102172360Z", b"010102242345Z", b"010002172345Z",
            b"011302172345Z", b"010132172345Z", b"010102172345z",
            b"01010217234\xffZ",
        ] {
            assert!(decode_utc_time(&encode(UTC_TIME_TAG, bytes).unwrap()).is_err(),
                    "accepted {bytes:?}");
        }
        for frame in [&[][..], &[0x17][..], &[0x37, 0][..],
                      &[0x18, 0][..], &[0x17, 0x81, 13][..],
                      &[0x17, 13][..], &[0x17, 0, 0x17, 0][..]] {
            assert!(decode_utc_time(frame).is_err());
        }
        let invalid = UtcTime { year_digits: 100, ..utc_time_example() };
        assert_eq!(admit_utc_time(&invalid, utc_time_context(Some(2000))),
                   Err(TimeAdmissionError::InapplicableOccurrence));
    }

    #[test]
    fn object_descriptor_ir6_empty_and_basic_graphics_have_own_tag() {
        let empty = ObjectDescriptor { graphics: Vec::new() };
        assert_eq!(encode_object_descriptor(&empty).unwrap(), [7, 0]);
        assert_eq!(decode_object_descriptor(&[7, 0]).unwrap(), empty);
        let a = ObjectDescriptor { graphics: vec![DescriptorGraphic::Ir6(b'A')] };
        assert_eq!(encode_object_descriptor(&a).unwrap(), [7, 1, b'A']);
        assert_eq!(decode_object_descriptor(&[7, 1, b'A']).unwrap(), a);
        assert!(decode_object_descriptor(&[0x19, 1, b'A']).is_err());
        assert!(decode_object_descriptor(&[7, 3, 0x19, 1, b'A']).is_err());
    }

    #[test]
    fn object_descriptor_ir102_exclamation_keeps_source_association() {
        let ir6 = descriptor_exclamation_mark(Some(6)).unwrap();
        let ir102 = descriptor_exclamation_mark(Some(102)).unwrap();
        assert_eq!(ir6.source_character_name(), Some("EXCLAMATION MARK"));
        assert_eq!(ir102.source_character_name(), ir6.source_character_name());
        assert_ne!(ir6, ir102);
        assert_eq!(descriptor_exclamation_mark(None), Err(ObjectDescriptorError::UnsupportedAssociation));
        assert_eq!(descriptor_exclamation_mark(Some(100)), Err(ObjectDescriptorError::UnsupportedAssociation));
        let direct = ObjectDescriptor { graphics: vec![ir6] };
        let designated = ObjectDescriptor { graphics: vec![ir102] };
        assert_eq!(encode_object_descriptor(&direct).unwrap(), [7, 1, b'!']);
        assert_eq!(encode_object_descriptor(&designated).unwrap(), [7, 4, 0x1b, 0x28, 0x75, b'!']);
        assert_eq!(decode_object_descriptor(&[7, 1, b'!']).unwrap(), direct);
        assert_eq!(decode_object_descriptor(&[7, 4, 0x1b, 0x28, 0x75, b'!']).unwrap(), designated);
    }

    #[test]
    fn object_descriptor_constraints_count_abstract_characters_not_transfer_bytes() {
        let value = ObjectDescriptor { graphics: vec![DescriptorGraphic::Ir102ExclamationMark] };
        let size_one = [ObjectDescriptorConstraint::Size { min: 1, max: 1 }];
        let size_two = [ObjectDescriptorConstraint::Size { min: 2, max: 2 }];
        let frame = [7, 4, 0x1b, 0x28, 0x75, b'!'];
        assert_eq!(encode_object_descriptor_constrained(&value, &size_one).unwrap(), frame);
        assert_eq!(decode_object_descriptor_constrained(&frame, &size_one).unwrap(), value);
        assert!(encode_object_descriptor_constrained(&value, &size_two).is_err());
        assert!(decode_object_descriptor_constrained(&frame, &size_two).is_err());
        let empty = ObjectDescriptor { graphics: Vec::new() };
        assert_eq!(encode_object_descriptor_constrained(&empty,
                   &[ObjectDescriptorConstraint::Size { min: 0, max: 0 }]).unwrap(), [7, 0]);
        assert!(validate_object_descriptor_constraints(&empty,
                &[ObjectDescriptorConstraint::Size { min: 2, max: 1 }]).is_err());
    }

    #[test]
    fn object_descriptor_alphabet_and_single_value_use_known_source_identity() {
        let ir6 = [DescriptorGraphic::Ir6(b'!')];
        let ir102 = ObjectDescriptor { graphics: vec![DescriptorGraphic::Ir102ExclamationMark] };
        let allowed = [ObjectDescriptorConstraint::PermittedAlphabet(&ir6),
                       ObjectDescriptorConstraint::SingleValue(&ir6)];
        assert_eq!(encode_object_descriptor_constrained(&ir102, &allowed).unwrap(),
                   [7, 4, 0x1b, 0x28, 0x75, b'!']);
        assert_eq!(decode_object_descriptor_constrained(&[7, 4, 0x1b, 0x28, 0x75, b'!'],
                   &allowed).unwrap(), ir102);
        let other = ObjectDescriptor { graphics: vec![DescriptorGraphic::Ir6(b'A')] };
        assert!(encode_object_descriptor_constrained(&other, &allowed).is_err());
        assert!(decode_object_descriptor_constrained(&[7, 1, b'A'], &allowed).is_err());
        let unsupported = [DescriptorGraphic::UnsupportedAssociation(102, b'A')];
        assert_eq!(validate_object_descriptor_constraints(&ir102,
                   &[ObjectDescriptorConstraint::PermittedAlphabet(&unsupported)]),
                   Err(ObjectDescriptorError::UnsupportedAssociation));
    }

    #[test]
    fn object_descriptor_ir102_transfer_resets_and_refuses_unregistered_positions() {
        let value = ObjectDescriptor { graphics: vec![
            DescriptorGraphic::Ir102ExclamationMark,
            DescriptorGraphic::Ir102ExclamationMark,
            DescriptorGraphic::Ir6(b'A'),
            DescriptorGraphic::Ir102ExclamationMark,
        ] };
        let frame = [7, 13, 0x1b, 0x28, 0x75, b'!', b'!',
                     0x1b, 0x28, 0x42, b'A', 0x1b, 0x28, 0x75, b'!'];
        assert_eq!(encode_object_descriptor(&value).unwrap(), frame);
        assert_eq!(decode_object_descriptor(&frame).unwrap(), value);
        assert_eq!(decode_object_descriptor(&[7, 1, b'!']).unwrap().graphics,
                   vec![DescriptorGraphic::Ir6(b'!')]);
        for content in [
            &[0x1b, 0x28, 0x75, b'A'][..],
            &[0x1b, 0x28, 0x75][..],
            &[0x1b, 0x28, 0x75, 0x1b, 0x28, 0x75, b'!'][..],
            &[0x1b, 0x28, 0x75, b'!', 0x1b, 0x28, 0x42][..],
            &[0x1b, 0x28][..],
        ] {
            assert!(decode_object_descriptor(&encode(OBJECT_DESCRIPTOR_TAG, content).unwrap()).is_err(),
                    "accepted {content:?}");
        }
    }

    #[test]
    fn object_descriptor_ir100_designates_invokes_once_and_resets_per_value() {
        let value = ObjectDescriptor { graphics: vec![
            DescriptorGraphic::Ir6(b'A'), DescriptorGraphic::Ir100(0xe9),
            DescriptorGraphic::Ir6(b'B'), DescriptorGraphic::Ir100(0xa0),
            DescriptorGraphic::Ir100(0xff),
        ] };
        let frame = [7, 10, b'A', 0x1b, 0x2d, 0x41, 0x1b, 0x7e,
                     0xe9, b'B', 0xa0, 0xff];
        assert_eq!(encode_object_descriptor(&value).unwrap(), frame);
        assert_eq!(decode_object_descriptor(&frame).unwrap(), value);
        assert_eq!(decode_object_descriptor(&[7, 1, b'B']).unwrap().graphics,
                   vec![DescriptorGraphic::Ir6(b'B')]);
        assert_eq!(decode_object_descriptor(&[7, 1, 0xe9]),
                   Err(ObjectDescriptorError::UnsupportedAssociation));
    }

    #[test]
    fn object_descriptor_rejects_redundant_or_unknown_transfer_state() {
        for contents in [
            &[0x1b, 0x28, 0x42, b'A'][..],
            &[0x1b, 0x2d, 0x41, b'A'][..],
            &[0x1b, 0x7e, 0xe9][..],
            &[0x1b, 0x2d, 0x41, 0x1b, 0x7e][..],
            &[0x1b, 0x2d, 0x41, 0x1b, 0x7e, 0xe9, 0x1b, 0x7e, 0xe9][..],
            &[0x1b, 0x2d, 0x41, 0x1b, 0x2d, 0x41, 0x1b, 0x7e, 0xe9][..],
            &[0x1b][..], &[0x1b, 0x2d][..], &[0x1b, 0x24, 0x42][..],
        ] {
            assert!(decode_object_descriptor(&encode(OBJECT_DESCRIPTOR_TAG, contents).unwrap()).is_err(),
                    "accepted {contents:?}");
        }
    }

    #[test]
    fn object_descriptor_rejects_controls_wrong_forms_unknown_entries_and_bounds() {
        for contents in [&[0x00][..], &[0x09][..], &[0x1f][..], &[0x7f][..],
                         &[0x80][..], &[0x9f][..], &[0xff][..]] {
            assert!(decode_object_descriptor(&encode(OBJECT_DESCRIPTOR_TAG, contents).unwrap()).is_err());
        }
        for frame in [&[][..], &[7][..], &[0x27, 0][..], &[0x87, 0][..],
                      &[7, 0x81, 1, b'A'][..], &[7, 0, 7, 0][..]] {
            assert!(decode_object_descriptor(frame).is_err());
        }
        for graphic in [DescriptorGraphic::Ir6(0x20), DescriptorGraphic::Ir6(0x7f),
                        DescriptorGraphic::Ir100(0x9f)] {
            assert!(encode_object_descriptor(&ObjectDescriptor { graphics: vec![graphic] }).is_err());
        }
        assert_eq!(encode_object_descriptor(&ObjectDescriptor {
            graphics: vec![DescriptorGraphic::UnsupportedAssociation(102, 0x21)] }),
            Err(ObjectDescriptorError::UnsupportedAssociation));
        assert!(encode_object_descriptor(&ObjectDescriptor {
            graphics: vec![DescriptorGraphic::Space; MAX_VALUE_BYTES + 1] }).is_err());
    }

    #[test]
    fn videotex_initial_candidate_preserves_own_tag_and_ir102_graphics() {
        let mut count = 0;
        for byte in 0x21..=0x7e {
            if !videotex_initial_ir102_graphic(byte) {
                continue;
            }
            let value = VideotexInitialCandidate { characters: vec![
                VideotexInitialCharacter::Ir102(byte),
            ] };
            let frame = [0x15, 1, byte];
            assert_eq!(encode_videotex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_videotex_initial_candidate(&frame).unwrap(), value);
            assert!(decode_teletex_initial_candidate(&frame).is_err());
            count += 1;
        }
        assert_eq!(count, 87);
        assert_eq!(encode_videotex_initial_candidate(&VideotexInitialCandidate {
            characters: vec![] }).unwrap(), [0x15, 0]);
        let value = VideotexInitialCandidate { characters: vec![
            VideotexInitialCharacter::Space, VideotexInitialCharacter::Ir102(b'A'),
            VideotexInitialCharacter::Ir102(b'A'), VideotexInitialCharacter::Delete,
        ] };
        let frame = [0x15, 4, b' ', b'A', b'A', 0x7f];
        assert_eq!(encode_videotex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_videotex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn videotex_initial_candidate_refuses_unestablished_transfers_and_malformed_der() {
        for byte in [0x00, 0x08, 0x1b, 0x5c, 0x5e, 0x5f, 0x60, 0x7b,
                     0x7d, 0x7e, 0x9b, 0xff] {
            assert!(decode_videotex_initial_candidate(&[0x15, 1, byte]).is_err());
            assert!(encode_videotex_initial_candidate(&VideotexInitialCandidate {
                characters: vec![VideotexInitialCharacter::Ir102(byte)] }).is_err());
        }
        for frame in [&[][..], &[0x15][..], &[0x15, 1][..], &[0x14, 1, b'A'][..],
                      &[0x35, 0][..], &[0x15, 0x81, 1, b'A'][..],
                      &[0x15, 0, 0x15, 0][..]] {
            assert!(decode_videotex_initial_candidate(frame).is_err(), "accepted {frame:?}");
        }
        assert!(encode_videotex_initial_candidate(&VideotexInitialCandidate {
            characters: vec![VideotexInitialCharacter::Ir102(b' ')] }).is_err());
        assert!(encode_videotex_initial_candidate(&VideotexInitialCandidate {
            characters: vec![VideotexInitialCharacter::Ir102(0x7f)] }).is_err());
    }

    #[test]
    fn videotex_initial_candidate_roundtrips_every_direct_ir73_control() {
        let mut count = 0;
        for byte in 0x80..=0x9f {
            if byte == 0x9b { continue; }
            let value = VideotexInitialCandidate { characters: vec![
                VideotexInitialCharacter::Ir73(byte),
            ] };
            let frame = [0x15, 1, byte];
            assert_eq!(encode_videotex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_videotex_initial_candidate(&frame).unwrap(), value);
            count += 1;
        }
        assert_eq!(count, 31);
        let mixed = VideotexInitialCandidate { characters: vec![
            VideotexInitialCharacter::Ir102(b'A'), VideotexInitialCharacter::Ir73(0x80),
            VideotexInitialCharacter::Space, VideotexInitialCharacter::Ir73(0x9f),
        ] };
        let frame = [0x15, 4, b'A', 0x80, b' ', 0x9f];
        assert_eq!(encode_videotex_initial_candidate(&mixed).unwrap(), frame);
        assert_eq!(decode_videotex_initial_candidate(&frame).unwrap(), mixed);
    }

    #[test]
    fn videotex_initial_candidate_rejects_incomplete_csi_and_wrong_control_class() {
        for byte in [0x00, 0x1b, 0x7f, 0x9b, 0xa0, 0xff] {
            assert!(encode_videotex_initial_candidate(&VideotexInitialCandidate {
                characters: vec![VideotexInitialCharacter::Ir73(byte)] }).is_err());
        }
        for value in [&[0x9b][..], &[0x9b, 0x30][..], &[0x9b, 0x30, 0x40][..]] {
            let mut frame = vec![0x15, value.len() as u8];
            frame.extend_from_slice(value);
            assert!(decode_videotex_initial_candidate(&frame).is_err());
        }
        assert!(decode_videotex_initial_candidate(&[0x15, 2, 0x80]).is_err());
    }

    #[test]
    fn videotex_initial_candidate_associates_ir102_underline_with_immediate_graphic() {
        let mut count = 0;
        for target in 0x20..=0x7e {
            if target != b' ' && !videotex_initial_ir102_graphic(target) { continue; }
            let value = VideotexInitialCandidate { characters: vec![
                VideotexInitialCharacter::Ir102NonSpacingUnderline(target),
            ] };
            let frame = [0x15, 2, 0x5f, target];
            assert_eq!(encode_videotex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_videotex_initial_candidate(&frame).unwrap(), value);
            count += 1;
        }
        assert_eq!(count, 88);
        let value = VideotexInitialCandidate { characters: vec![
            VideotexInitialCharacter::Ir102(b'A'),
            VideotexInitialCharacter::Ir102NonSpacingUnderline(b'B'),
            VideotexInitialCharacter::Ir73(0x80),
            VideotexInitialCharacter::Ir102NonSpacingUnderline(b' '),
            VideotexInitialCharacter::Delete,
        ] };
        let frame = [0x15, 7, b'A', 0x5f, b'B', 0x80, 0x5f, b' ', 0x7f];
        assert_eq!(encode_videotex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_videotex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn videotex_initial_candidate_refuses_orphan_or_unestablished_underline_target() {
        for target in [0x00, 0x1b, 0x5c, 0x5e, 0x5f, 0x60, 0x7b, 0x7d,
                       0x7e, 0x7f, 0x80, 0x9b, 0xff] {
            assert!(encode_videotex_initial_candidate(&VideotexInitialCandidate {
                characters: vec![VideotexInitialCharacter::Ir102NonSpacingUnderline(target)]
            }).is_err());
            assert!(decode_videotex_initial_candidate(&[0x15, 2, 0x5f, target]).is_err());
        }
        for frame in [&[0x15, 1, 0x5f][..], &[0x15, 3, 0x5f, 0x5f, b'A'][..],
                      &[0x15, 2, 0x5f][..]] {
            assert!(decode_videotex_initial_candidate(frame).is_err());
        }
        assert!(encode_videotex_initial_candidate(&VideotexInitialCandidate {
            characters: vec![VideotexInitialCharacter::Ir102NonSpacingUnderline(b'A');
                             MAX_VALUE_BYTES / 2 + 1]
        }).is_err());
    }

    #[test]
    fn videotex_initial_underline_retains_each_intervening_ir73_control() {
        for control in 0x80..=0x9f {
            if control == 0x9b { continue; }
            for target in [b' ', b'A'] {
                let value = VideotexInitialCandidate { characters: vec![
                    VideotexInitialCharacter::Ir102NonSpacingUnderlineWithIr73 {
                        controls: vec![control], target,
                    },
                ] };
                let frame = [0x15, 3, 0x5f, control, target];
                assert_eq!(encode_videotex_initial_candidate(&value).unwrap(), frame);
                assert_eq!(decode_videotex_initial_candidate(&frame).unwrap(), value);
            }
        }
        let value = VideotexInitialCandidate { characters: vec![
            VideotexInitialCharacter::Ir102NonSpacingUnderlineWithIr73 {
                controls: vec![0x80, 0x9a, 0x9f], target: b'Z',
            },
        ] };
        let frame = [0x15, 5, 0x5f, 0x80, 0x9a, 0x9f, b'Z'];
        assert_eq!(encode_videotex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_videotex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn videotex_initial_underline_refuses_incomplete_or_unsupported_control_chain() {
        for controls in [vec![], vec![0x9b], vec![0x80, 0x9b], vec![0x80, 0x1b],
                         vec![0x80, 0x7f], vec![0x80, 0xa0]] {
            let value = VideotexInitialCandidate { characters: vec![
                VideotexInitialCharacter::Ir102NonSpacingUnderlineWithIr73 {
                    controls, target: b'A',
                },
            ] };
            assert!(encode_videotex_initial_candidate(&value).is_err());
        }
        for frame in [&[0x15, 2, 0x5f, 0x80][..], &[0x15, 3, 0x5f, 0x9b, b'A'][..],
                      &[0x15, 4, 0x5f, 0x80, 0x9b, b'A'][..],
                      &[0x15, 4, 0x5f, 0x80, 0x7f, b'A'][..],
                      &[0x15, 4, 0x5f, 0x80, 0x5c, b'A'][..]] {
            assert!(decode_videotex_initial_candidate(frame).is_err(), "{frame:?}");
        }
        assert!(encode_videotex_initial_candidate(&VideotexInitialCandidate { characters: vec![
            VideotexInitialCharacter::Ir102NonSpacingUnderlineWithIr73 {
                controls: vec![0x80; MAX_VALUE_BYTES - 1], target: b'A',
            },
        ] }).is_err());
    }

    #[test]
    fn teletex_initial_candidate_keeps_registered_graphics_and_own_tag() {
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Space, TeletexInitialCharacter::Ir102(b'!'),
            TeletexInitialCharacter::Ir102(b'A'), TeletexInitialCharacter::Ir102(b'A'),
            TeletexInitialCharacter::Ir102(b'z'), TeletexInitialCharacter::Delete,
        ] };
        let frame = encode_teletex_initial_candidate(&value).unwrap();
        assert_eq!(frame, [0x14, 6, b' ', b'!', b'A', b'A', b'z', 0x7f]);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        assert_eq!(encode_teletex_initial_candidate(&TeletexInitialCandidate {
            characters: vec![] }).unwrap(), [0x14, 0]);
        for byte in 0x21..=0x7e {
            if matches!(byte, 0x23 | 0x24 | 0x5f | 0x5c | 0x5e | 0x60 | 0x7b | 0x7d | 0x7e) {
                continue;
            }
            let character = TeletexInitialCharacter::Ir102(byte);
            let value = TeletexInitialCandidate { characters: vec![character] };
            let frame = encode_teletex_initial_candidate(&value).unwrap();
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
    }

    #[test]
    fn teletex_initial_candidate_refuses_unassigned_positions() {
        for byte in [0x5c, 0x5e, 0x60, 0x7b, 0x7d, 0x7e] {
            assert!(matches!(decode_teletex_initial_candidate(&[0x14, 1, byte]),
                Err(TeletexInitialError::Invalid(_))));
        }
        assert!(encode_teletex_initial_candidate(&TeletexInitialCandidate {
            characters: vec![TeletexInitialCharacter::Ir102(b' ')] }).is_err());
    }

    #[test]
    fn teletex_initial_candidate_distinguishes_quotation_and_number_sign() {
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir102(b'A'),
            TeletexInitialCharacter::Ir102(b'"'),
            TeletexInitialCharacter::Ir102(b'B'),
        ] };
        let frame = [0x14, 3, b'A', b'"', b'B'];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        let number = TeletexInitialCandidate {
            characters: vec![TeletexInitialCharacter::Ir102(b'#')]
        };
        assert_eq!(decode_teletex_initial_candidate(&[0x14, 1, b'#']).unwrap(), number);
        assert_eq!(encode_teletex_initial_candidate(&number).unwrap(), [0x14, 1, b'#']);
    }

    #[test]
    fn teletex_initial_candidate_keeps_ir103_supplementary_graphics() {
        for byte in (0xa1..=0xa8).chain([0xab]).chain(0xb0..=0xb8).chain(0xbb..=0xbf) {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir102(b'A'),
                TeletexInitialCharacter::Ir103(byte),
                TeletexInitialCharacter::Ir102(b'B'),
            ] };
            let frame = [0x14, 3, b'A', byte, b'B'];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir103(0xa6); 128
        ] };
        let frame = encode_teletex_initial_candidate(&value).unwrap();
        assert_eq!(&frame[..3], &[0x14, 0x81, 0x80]);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir103_column_six_and_seven() {
        for byte in (0xe0..=0xe4).chain(0xe6..=0xfe) {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir102(b'A'),
                TeletexInitialCharacter::Ir103(byte),
                TeletexInitialCharacter::Ir102(b'B'),
            ] };
            let frame = [0x14, 3, b'A', byte, b'B'];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
    }

    #[test]
    fn teletex_initial_candidate_designates_ir6_g0_with_registered_identity() {
        for byte in 0x21..=0x7e {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir6(byte),
            ] };
            let frame = [0x14, 4, 0x1b, 0x28, 0x42, byte];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        assert_eq!(decode_teletex_initial_candidate(&[0x14, 2, 0x5f, b'A']).unwrap().characters,
                   vec![TeletexInitialCharacter::Ir102NonSpacingUnderline,
                        TeletexInitialCharacter::Ir102(b'A')]);
        assert_eq!(decode_teletex_initial_candidate(&[0x14, 4, 0x1b, 0x28, 0x42, 0x5f]).unwrap().characters,
                   vec![TeletexInitialCharacter::Ir6(0x5f)]);
    }

    #[test]
    fn teletex_initial_candidate_switches_g0_only_for_distinct_graphics() {
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir102(b'A'),
            TeletexInitialCharacter::Ir6(b'_'),
            TeletexInitialCharacter::Ir103(0xa6),
            TeletexInitialCharacter::Ir6(b'B'),
            TeletexInitialCharacter::Ir102NonSpacingUnderline,
            TeletexInitialCharacter::Ir102(b'C'),
        ] };
        let frame = [0x14, 12, b'A', 0x1b, 0x28, 0x42, b'_', 0xa6, b'B',
                     0x1b, 0x28, 0x40, 0x5f, b'C'];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_rejects_noncanonical_g0_designations() {
        for contents in [
            &[0x1b, 0x28, 0x40, b'A'][..],
            &[0x1b, 0x28, 0x42, 0x1b, 0x28, 0x40, b'A'],
            &[0x1b, 0x28, 0x42, b'A', 0x1b, 0x28, 0x42, b'B'],
            &[0x1b, 0x28, 0x42, b'A', 0x1b, 0x28, 0x40],
            &[0x1b, 0x28, 0x42, 0xa6, b'A'],
            &[0x1b, 0x28, 0x42, 0x08, b'A'],
        ] {
            let mut frame = vec![0x14, contents.len() as u8];
            frame.extend_from_slice(contents);
            assert!(decode_teletex_initial_candidate(&frame).is_err(), "accepted {frame:?}");
        }
        for contents in [&[0x1b][..], &[0x1b, 0x28], &[0x1b, 0x28, 0x43, b'A']] {
            let mut frame = vec![0x14, contents.len() as u8];
            frame.extend_from_slice(contents);
            assert_eq!(decode_teletex_initial_candidate(&frame), Err(TeletexInitialError::UnsupportedTransfer));
        }
        for character in [TeletexInitialCharacter::Ir6(0x20),
                          TeletexInitialCharacter::Ir6(0x7f),
                          TeletexInitialCharacter::Ir102(0x5f)] {
            assert!(encode_teletex_initial_candidate(&TeletexInitialCandidate {
                characters: vec![character],
            }).is_err());
        }
    }

    #[test]
    fn teletex_initial_candidate_designates_ir156_spacing_graphics() {
        let mut assigned = 0;
        for byte in 0xa0..=0xff {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir156(byte),
            ] };
            let frame = [0x14, 4, 0x1b, 0x2e, 0x52, byte];
            if ir156_spacing_graphic(byte) {
                assigned += 1;
                assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
                assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
            } else {
                assert!(encode_teletex_initial_candidate(&value).is_err());
                assert!(decode_teletex_initial_candidate(&frame).is_err());
            }
        }
        assert_eq!(assigned, 73);
    }

    #[test]
    fn teletex_initial_candidate_switches_g2_registered_identity() {
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir103(0xa6),
            TeletexInitialCharacter::Ir156(0xa0),
            TeletexInitialCharacter::Ir156(0xa6 + 1),
            TeletexInitialCharacter::Ir103(0xa6),
            TeletexInitialCharacter::Ir156(0xff),
        ] };
        let frame = [0x14, 14, 0xa6, 0x1b, 0x2e, 0x52, 0xa0, 0xa7,
                     0x1b, 0x2a, 0x7e, 0xa6, 0x1b, 0x2e, 0x52, 0xff];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        let underlined = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir102NonSpacingUnderline,
            TeletexInitialCharacter::Ir156(0xa0),
        ] };
        assert_eq!(decode_teletex_initial_candidate(
            &encode_teletex_initial_candidate(&underlined).unwrap()).unwrap(), underlined);
    }

    #[test]
    fn teletex_initial_candidate_rejects_unused_g2_designations() {
        for contents in [
            &[0x1b, 0x2a, 0x7e, 0xa6][..],
            &[0x1b, 0x2e, 0x52][..],
            &[0x1b, 0x2e, 0x52, b'A'][..],
            &[0x1b, 0x2e, 0x52, 0x1b, 0x2a, 0x7e, 0xa6][..],
            &[0x1b, 0x2e, 0x52, 0xa0, 0x1b, 0x2e, 0x52, 0xa1][..],
            &[0x1b, 0x2e, 0x52, 0xc1][..],
            &[0x1b, 0x2e, 0x53, 0xa0][..],
        ] {
            let mut frame = vec![0x14, contents.len() as u8];
            frame.extend_from_slice(contents);
            assert!(decode_teletex_initial_candidate(&frame).is_err(), "accepted {frame:?}");
        }
        assert!(encode_teletex_initial_candidate(&TeletexInitialCandidate {
            characters: vec![TeletexInitialCharacter::Ir103(0xa0)] }).is_err());
    }

    #[test]
    fn teletex_initial_candidate_pairs_ir156_separate_marks_with_space() {
        let marks = [0xc2, 0xc5, 0xc6, 0xc7, 0xc8, 0xca, 0xcb, 0xcd, 0xce, 0xcf];
        for mark in marks {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir156NonSpacingDiacritic(mark),
                TeletexInitialCharacter::Space,
            ] };
            let frame = [0x14, 5, 0x1b, 0x2e, 0x52, mark, b' '];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir156NonSpacingDiacritic(0xc2),
            TeletexInitialCharacter::Space,
            TeletexInitialCharacter::Ir156NonSpacingDiacritic(0xcf),
            TeletexInitialCharacter::Space,
            TeletexInitialCharacter::Ir103(0xa6),
        ] };
        let frame = [0x14, 11, 0x1b, 0x2e, 0x52, 0xc2, b' ', 0xcf, b' ',
                     0x1b, 0x2a, 0x7e, 0xa6];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_unresolved_ir156_mark_associations() {
        for mark in [0xc1, 0xc3, 0xc4] {
            let frame = [0x14, 5, 0x1b, 0x2e, 0x52, mark, b' '];
            assert!(decode_teletex_initial_candidate(&frame).is_err());
            assert!(encode_teletex_initial_candidate(&TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir156NonSpacingDiacritic(mark),
                TeletexInitialCharacter::Space,
            ] }).is_err());
        }
        for suffix in [&[][..], &[b'B'][..], &[0xa0][..], &[0xc2, b' '][..]] {
            let mut contents = vec![0x1b, 0x2e, 0x52, 0xc2];
            contents.extend_from_slice(suffix);
            let mut frame = vec![0x14, contents.len() as u8];
            frame.extend_from_slice(&contents);
            assert!(decode_teletex_initial_candidate(&frame).is_err(), "accepted {frame:?}");
        }
        for next in [None, Some(TeletexInitialCharacter::Ir102(b'B')),
                     Some(TeletexInitialCharacter::Ir156(0xa0))] {
            let mut characters = vec![TeletexInitialCharacter::Ir156NonSpacingDiacritic(0xc2)];
            characters.extend(next);
            assert!(encode_teletex_initial_candidate(&TeletexInitialCandidate { characters }).is_err());
        }
    }

    #[test]
    fn teletex_initial_candidate_pairs_ir156_marks_with_latin_letters() {
        // ISO/IEC 6937:1994 Table 4 includes these thirteen distinct marks.
        // The acute-g and cedilla-G cells deliberately have different cases.
        for (mark, letter) in [
            (0xc1, b'A'), (0xc2, b'g'), (0xc3, b'J'), (0xc4, b'N'),
            (0xc5, b'U'), (0xc6, b'G'), (0xc7, b'I'), (0xc8, b'Y'),
            (0xca, b'A'), (0xcb, b'G'), (0xcd, b'O'), (0xce, b'I'),
            (0xcf, b'Z'),
        ] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir156NonSpacingDiacritic(mark),
                TeletexInitialCharacter::Ir102(letter),
            ] };
            let frame = [0x14, 5, 0x1b, 0x2e, 0x52, mark, letter];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir156NonSpacingDiacritic(0xc2),
            TeletexInitialCharacter::Ir102(b'e'),
            TeletexInitialCharacter::Ir103(0xa6),
        ] };
        let frame = [0x14, 9, 0x1b, 0x2e, 0x52, 0xc2, b'e',
                     0x1b, 0x2a, 0x7e, 0xa6];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_unassigned_ir156_letter_pairs() {
        for (mark, letter) in [(0xc1, b'B'), (0xc2, b'G'), (0xc7, b'i'),
                               (0xcb, b'g'), (0xcf, b'A')] {
            let frame = [0x14, 5, 0x1b, 0x2e, 0x52, mark, letter];
            assert!(decode_teletex_initial_candidate(&frame).is_err());
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir156NonSpacingDiacritic(mark),
                TeletexInitialCharacter::Ir102(letter),
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
        }
        for mark in [0xc9, 0xcc] {
            let frame = [0x14, 5, 0x1b, 0x2e, 0x52, mark, b'A'];
            assert!(decode_teletex_initial_candidate(&frame).is_err());
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir87_hiragana_row() {
        // ISO-IR 87 uses ESC $ B for its two-byte G0 graphics. JIS X 0208
        // row 4 has 83 assigned Hiragana cells, ending at cell 0x73.
        for cell in 0x21..=0x73 {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir87Hiragana(cell),
            ] };
            let frame = [0x14, 5, 0x1b, 0x24, 0x42, 0x24, cell];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir87Hiragana(0x21),
            TeletexInitialCharacter::Ir87Hiragana(0x73),
            TeletexInitialCharacter::Ir102(b'A'),
        ] };
        let frame = [0x14, 11, 0x1b, 0x24, 0x42, 0x24, 0x21, 0x24, 0x73,
                     0x1b, 0x28, 0x40, b'A'];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_incomplete_ir87_graphics() {
        for contents in [
            vec![0x1b, 0x24, 0x42],
            vec![0x1b, 0x24, 0x42, 0x24],
            vec![0x1b, 0x24, 0x42, 0x24, 0x74],
            vec![0x1b, 0x24, 0x42, 0x23, 0x21],
            vec![0x1b, 0x24, 0x42, 0x24, 0x20],
            vec![0x1b, 0x24, 0x42, 0x24, 0x21, 0x1b, 0x24, 0x42, 0x24, 0x22],
        ] {
            let mut frame = vec![0x14, contents.len() as u8];
            frame.extend_from_slice(&contents);
            assert!(decode_teletex_initial_candidate(&frame).is_err(), "accepted {frame:?}");
        }
        for cell in [0x20, 0x74, 0x7e] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir87Hiragana(cell),
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir87_katakana_row() {
        // ISO-IR 87 row 5 has 86 assigned Katakana cells, ending at 0x76.
        for cell in 0x21..=0x76 {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir87Katakana(cell),
            ] };
            let frame = [0x14, 5, 0x1b, 0x24, 0x42, 0x25, cell];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir87Hiragana(0x21),
            TeletexInitialCharacter::Ir87Katakana(0x76),
            TeletexInitialCharacter::Ir102(b'A'),
        ] };
        let frame = [0x14, 11, 0x1b, 0x24, 0x42, 0x24, 0x21, 0x25, 0x76,
                     0x1b, 0x28, 0x40, b'A'];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_incomplete_ir87_katakana_graphics() {
        for contents in [
            vec![0x1b, 0x24, 0x42, 0x25],
            vec![0x1b, 0x24, 0x42, 0x25, 0x77],
            vec![0x1b, 0x24, 0x42, 0x25, 0x20],
            vec![0x1b, 0x24, 0x42, 0x28, 0x7e],
            vec![0x1b, 0x24, 0x42, 0x25, 0x21, 0x1b, 0x24, 0x42, 0x25, 0x22],
        ] {
            let mut frame = vec![0x14, contents.len() as u8];
            frame.extend_from_slice(&contents);
            assert!(decode_teletex_initial_candidate(&frame).is_err(), "accepted {frame:?}");
        }
        for cell in [0x20, 0x77, 0x7e] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir87Katakana(cell),
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir165_kana_rows() {
        // ISO-IR 165 pages 4-8: row 4 has 83 cells; row 5 has 86.
        for (row, last) in [(0x24, 0x73), (0x25, 0x76)] {
            for cell in 0x21..=last {
                let character = if row == 0x24 {
                    TeletexInitialCharacter::Ir165Hiragana(cell)
                } else {
                    TeletexInitialCharacter::Ir165Katakana(cell)
                };
                let value = TeletexInitialCandidate { characters: vec![character] };
                let frame = [0x14, 6, 0x1b, 0x24, 0x28, 0x45, row, cell];
                assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
                assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
            }
        }
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir165Hiragana(0x21),
            TeletexInitialCharacter::Ir165Katakana(0x76),
            TeletexInitialCharacter::Ir87Hiragana(0x21),
            TeletexInitialCharacter::Ir165Hiragana(0x21),
            TeletexInitialCharacter::Ir102(b'A'),
        ] };
        let frame = [0x14, 23,
                     0x1b, 0x24, 0x28, 0x45, 0x24, 0x21, 0x25, 0x76,
                     0x1b, 0x24, 0x42, 0x24, 0x21,
                     0x1b, 0x24, 0x28, 0x45, 0x24, 0x21,
                     0x1b, 0x28, 0x40, b'A'];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_invalid_ir165_kana_transfer() {
        for body in [
            &[0x1b, 0x24, 0x28][..],
            &[0x1b, 0x24, 0x28, 0x45][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x24][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x24, 0x74][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x25, 0x77][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x23, 0x21][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x24, 0x20][..],
            &[0x1b, 0x24, 0x45, 0x24, 0x21][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x24, 0x21,
              0x1b, 0x24, 0x28, 0x45, 0x25, 0x21][..],
        ] {
            let mut frame = vec![0x14, body.len() as u8];
            frame.extend_from_slice(body);
            assert!(decode_teletex_initial_candidate(&frame).is_err(),
                    "admitted invalid ISO-IR 165 transfer {body:?}");
        }
        for character in [TeletexInitialCharacter::Ir165Hiragana(0x74),
                          TeletexInitialCharacter::Ir165Katakana(0x77)] {
            assert!(encode_teletex_initial_candidate(&TeletexInitialCandidate {
                characters: vec![character],
            }).is_err());
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir165_greek_row() {
        // ISO-IR 165 pages 4-6: row 6 has two runs of 24 assigned Greek cells.
        for cell in (0x21..=0x38).chain(0x41..=0x58) {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir165Greek(cell),
            ] };
            let frame = [0x14, 6, 0x1b, 0x24, 0x28, 0x45, 0x26, cell];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir165Hiragana(0x21),
            TeletexInitialCharacter::Ir165Greek(0x58),
            TeletexInitialCharacter::Ir87Greek(0x58),
            TeletexInitialCharacter::Ir165Greek(0x21),
        ] };
        let frame = [0x14, 19,
                     0x1b, 0x24, 0x28, 0x45, 0x24, 0x21, 0x26, 0x58,
                     0x1b, 0x24, 0x42, 0x26, 0x58,
                     0x1b, 0x24, 0x28, 0x45, 0x26, 0x21];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_invalid_ir165_greek_transfer() {
        for cell in [0x20, 0x39, 0x40, 0x59, 0x7e] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir165Greek(cell),
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
            let frame = [0x14, 6, 0x1b, 0x24, 0x28, 0x45, 0x26, cell];
            assert!(decode_teletex_initial_candidate(&frame).is_err());
        }
        for body in [
            &[0x1b, 0x24, 0x28, 0x45, 0x26][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x29, 0x7e][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x26, 0x21,
              0x1b, 0x24, 0x28, 0x45, 0x26, 0x22][..],
        ] {
            let mut frame = vec![0x14, body.len() as u8];
            frame.extend_from_slice(body);
            assert!(decode_teletex_initial_candidate(&frame).is_err(),
                    "admitted invalid ISO-IR 165 Greek transfer {body:?}");
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir165_cyrillic_row() {
        // ISO-IR 165 pages 4-7: row 7 has two runs of 33 Cyrillic cells.
        for cell in (0x21..=0x41).chain(0x51..=0x71) {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir165Cyrillic(cell),
            ] };
            let frame = [0x14, 6, 0x1b, 0x24, 0x28, 0x45, 0x27, cell];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir165Greek(0x21),
            TeletexInitialCharacter::Ir165Cyrillic(0x71),
            TeletexInitialCharacter::Ir87Cyrillic(0x71),
            TeletexInitialCharacter::Ir165Cyrillic(0x21),
        ] };
        let frame = [0x14, 19,
                     0x1b, 0x24, 0x28, 0x45, 0x26, 0x21, 0x27, 0x71,
                     0x1b, 0x24, 0x42, 0x27, 0x71,
                     0x1b, 0x24, 0x28, 0x45, 0x27, 0x21];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_invalid_ir165_cyrillic_transfer() {
        for cell in [0x20, 0x42, 0x50, 0x72, 0x7e] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir165Cyrillic(cell),
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
            let frame = [0x14, 6, 0x1b, 0x24, 0x28, 0x45, 0x27, cell];
            assert!(decode_teletex_initial_candidate(&frame).is_err());
        }
        for body in [
            &[0x1b, 0x24, 0x28, 0x45, 0x27][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x29, 0x7e][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x27, 0x21,
              0x1b, 0x24, 0x28, 0x45, 0x27, 0x22][..],
        ] {
            let mut frame = vec![0x14, body.len() as u8];
            frame.extend_from_slice(body);
            assert!(decode_teletex_initial_candidate(&frame).is_err(),
                    "admitted invalid ISO-IR 165 Cyrillic transfer {body:?}");
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir165_row8() {
        // ISO-IR 165 pages 3-7: row 8 assigns 32 Pinyin and 37 Zhuyin cells.
        for cell in (0x21..=0x40).chain(0x45..=0x69) {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir165Row8(cell),
            ] };
            let frame = [0x14, 6, 0x1b, 0x24, 0x28, 0x45, 0x28, cell];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir165Cyrillic(0x21),
            TeletexInitialCharacter::Ir165Row8(0x40),
            TeletexInitialCharacter::Ir165Row8(0x45),
            TeletexInitialCharacter::Ir87Hiragana(0x21),
            TeletexInitialCharacter::Ir165Row8(0x69),
        ] };
        let frame = [0x14, 21,
                     0x1b, 0x24, 0x28, 0x45, 0x27, 0x21, 0x28, 0x40, 0x28, 0x45,
                     0x1b, 0x24, 0x42, 0x24, 0x21,
                     0x1b, 0x24, 0x28, 0x45, 0x28, 0x69];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_invalid_ir165_row8_transfer() {
        for cell in [0x20, 0x41, 0x42, 0x43, 0x44, 0x6a, 0x7e] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir165Row8(cell),
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
            let frame = [0x14, 6, 0x1b, 0x24, 0x28, 0x45, 0x28, cell];
            assert!(decode_teletex_initial_candidate(&frame).is_err());
        }
        for body in [
            &[0x1b, 0x24, 0x28, 0x45, 0x28][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x29, 0x7e][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x28, 0x21,
              0x1b, 0x24, 0x28, 0x45, 0x28, 0x22][..],
        ] {
            let mut frame = vec![0x14, body.len() as u8];
            frame.extend_from_slice(body);
            assert!(decode_teletex_initial_candidate(&frame).is_err(),
                    "admitted invalid ISO-IR 165 row-8 transfer {body:?}");
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir165_row9_first_eighteen() {
        // ISO-IR 165 code-table page 3: row 9 columns 1 through 18 are assigned.
        for cell in 0x21..=0x32 {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir165Row9(cell),
            ] };
            let frame = [0x14, 6, 0x1b, 0x24, 0x28, 0x45, 0x29, cell];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir165Row9(0x32),
            TeletexInitialCharacter::Ir165Row8(0x40),
        ] };
        let frame = [0x14, 8, 0x1b, 0x24, 0x28, 0x45, 0x29, 0x32, 0x28, 0x40];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_invalid_ir165_row9_transfer() {
        for cell in [0x00, 0x20, 0x7e] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir165Row9(cell),
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
            let frame = [0x14, 6, 0x1b, 0x24, 0x28, 0x45, 0x29, cell];
            assert!(decode_teletex_initial_candidate(&frame).is_err());
        }
        for body in [
            &[0x1b, 0x24, 0x28, 0x45, 0x29][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x29, 0x7e][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x29, 0x21,
              0x1b, 0x24, 0x28, 0x45, 0x29, 0x22][..],
        ] {
            let mut frame = vec![0x14, body.len() as u8];
            frame.extend_from_slice(body);
            assert!(decode_teletex_initial_candidate(&frame).is_err(),
                    "admitted invalid ISO-IR 165 row-9 transfer {body:?}");
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir165_row9_columns_20_to_37() {
        // ISO-IR 165 code-table page 4 assigns row 9 columns 20 through 37.
        for cell in 0x34..=0x45 {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir165Row9(cell),
            ] };
            let frame = [0x14, 6, 0x1b, 0x24, 0x28, 0x45, 0x29, cell];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir165Row9(0x32),
            TeletexInitialCharacter::Ir165Row9(0x34),
            TeletexInitialCharacter::Ir165Row9(0x45),
        ] };
        let frame = [0x14, 10, 0x1b, 0x24, 0x28, 0x45,
                     0x29, 0x32, 0x29, 0x34, 0x29, 0x45];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_invalid_ir165_row9_columns_20_to_37_transfer() {
        for body in [
            &[0x1b, 0x24, 0x28, 0x45, 0x29][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x29, 0x7e][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x29, 0x34,
              0x1b, 0x24, 0x28, 0x45, 0x29, 0x45][..],
        ] {
            let mut frame = vec![0x14, body.len() as u8];
            frame.extend_from_slice(body);
            assert!(decode_teletex_initial_candidate(&frame).is_err(),
                    "admitted invalid ISO-IR 165 row-9 transfer {body:?}");
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir165_row9_columns_39_to_57() {
        // ISO-IR 165 code-table page 5 assigns row 9 columns 39 through 57.
        for cell in 0x47..=0x59 {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir165Row9(cell),
            ] };
            let frame = [0x14, 6, 0x1b, 0x24, 0x28, 0x45, 0x29, cell];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir165Row9(0x45),
            TeletexInitialCharacter::Ir165Row9(0x47),
            TeletexInitialCharacter::Ir165Row9(0x59),
        ] };
        let frame = [0x14, 10, 0x1b, 0x24, 0x28, 0x45,
                     0x29, 0x45, 0x29, 0x47, 0x29, 0x59];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_invalid_ir165_row9_columns_39_to_57_transfer() {
        for body in [
            &[0x1b, 0x24, 0x28, 0x45, 0x29][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x29, 0x46][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x29, 0x47,
              0x1b, 0x24, 0x28, 0x45, 0x29, 0x59][..],
        ] {
            let mut frame = vec![0x14, body.len() as u8];
            frame.extend_from_slice(body);
            assert!(decode_teletex_initial_candidate(&frame).is_err(),
                    "admitted invalid ISO-IR 165 row-9 transfer {body:?}");
        }
        for cell in [0x46, 0x6c] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir165Row9(cell),
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir165_row9_final_graphics() {
        // ISO-IR 165 code-table pages 6-7 assign columns 58-75 and 77-79.
        for cell in (0x5a..=0x6b).chain(0x6d..=0x6f) {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir165Row9(cell),
            ] };
            let frame = [0x14, 6, 0x1b, 0x24, 0x28, 0x45, 0x29, cell];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir165Row9(0x59),
            TeletexInitialCharacter::Ir165Row9(0x5a),
            TeletexInitialCharacter::Ir165Row9(0x6f),
        ] };
        let frame = [0x14, 10, 0x1b, 0x24, 0x28, 0x45,
                     0x29, 0x59, 0x29, 0x5a, 0x29, 0x6f];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_invalid_ir165_row9_final_transfers() {
        for body in [
            &[0x1b, 0x24, 0x28, 0x45, 0x29][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x29, 0x6c][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x29, 0x70][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x29, 0x5a,
              0x1b, 0x24, 0x28, 0x45, 0x29, 0x6f][..],
        ] {
            let mut frame = vec![0x14, body.len() as u8];
            frame.extend_from_slice(body);
            assert!(decode_teletex_initial_candidate(&frame).is_err(),
                    "admitted invalid ISO-IR 165 row-9 transfer {body:?}");
        }
        for cell in [0x6c, 0x70] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir165Row9(cell),
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir165_row10_graphics() {
        // ISO-IR 165 code-table pages 3-7 show 91 assigned row-10 cells.
        let cells = (0x21..=0x32).chain(0x34..=0x45)
            .chain(0x47..=0x6b).chain(0x6d..=0x7e);
        assert_eq!(cells.clone().count(), 91);
        for cell in cells {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir165Row10(cell),
            ] };
            let frame = [0x14, 6, 0x1b, 0x24, 0x28, 0x45, 0x2a, cell];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir165Row9(0x6f),
            TeletexInitialCharacter::Ir165Row10(0x21),
            TeletexInitialCharacter::Ir165Row10(0x7e),
        ] };
        let frame = [0x14, 10, 0x1b, 0x24, 0x28, 0x45,
                     0x29, 0x6f, 0x2a, 0x21, 0x2a, 0x7e];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_invalid_ir165_row10_transfers() {
        for cell in [0x20, 0x33, 0x46, 0x6c, 0x7f] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir165Row10(cell),
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
        }
        for body in [
            &[0x1b, 0x24, 0x28, 0x45, 0x2a][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x2a, 0x33][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x2a, 0x46][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x2a, 0x6c][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x2a, 0x21,
              0x1b, 0x24, 0x28, 0x45, 0x2a, 0x7e][..],
        ] {
            let mut frame = vec![0x14, body.len() as u8];
            frame.extend_from_slice(body);
            assert!(decode_teletex_initial_candidate(&frame).is_err(),
                    "admitted invalid ISO-IR 165 row-10 transfer {body:?}");
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir165_row11_graphics() {
        // ISO-IR 165 code-table pages 3-7 show 31 assigned row-11 cells.
        let cells = (0x21..=0x32).chain(0x34..=0x40);
        assert_eq!(cells.clone().count(), 31);
        for cell in cells {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir165Row11(cell),
            ] };
            let frame = [0x14, 6, 0x1b, 0x24, 0x28, 0x45, 0x2b, cell];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir165Row10(0x7e),
            TeletexInitialCharacter::Ir165Row11(0x21),
            TeletexInitialCharacter::Ir165Row11(0x40),
        ] };
        let frame = [0x14, 10, 0x1b, 0x24, 0x28, 0x45,
                     0x2a, 0x7e, 0x2b, 0x21, 0x2b, 0x40];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_invalid_ir165_row11_transfers() {
        for cell in [0x20, 0x33, 0x41, 0x7e, 0x7f] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir165Row11(cell),
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
        }
        for body in [
            &[0x1b, 0x24, 0x28, 0x45, 0x2b][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x2b, 0x33][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x2b, 0x41][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x2b, 0x21,
              0x1b, 0x24, 0x28, 0x45, 0x2b, 0x40][..],
        ] {
            let mut frame = vec![0x14, body.len() as u8];
            frame.extend_from_slice(body);
            assert!(decode_teletex_initial_candidate(&frame).is_err(),
                    "admitted invalid ISO-IR 165 row-11 transfer {body:?}");
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir165_rows12_to19_graphics() {
        // ISO-IR 165 code-table pages 3-7 show 91 cells in each of rows 12-19.
        let cells = (0x21..=0x32).chain(0x34..=0x45)
            .chain(0x47..=0x6b).chain(0x6d..=0x7e);
        assert_eq!(cells.clone().count(), 91);
        let mut total = 0;
        for row in 0x2c..=0x33 {
            for cell in cells.clone() {
                let value = TeletexInitialCandidate { characters: vec![
                    TeletexInitialCharacter::Ir165Rows12To19 { row, cell },
                ] };
                let frame = [0x14, 6, 0x1b, 0x24, 0x28, 0x45, row, cell];
                assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
                assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
                total += 1;
            }
        }
        assert_eq!(total, 728);
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir165Row11(0x40),
            TeletexInitialCharacter::Ir165Rows12To19 { row: 0x2c, cell: 0x21 },
            TeletexInitialCharacter::Ir165Rows12To19 { row: 0x33, cell: 0x7e },
        ] };
        let frame = [0x14, 10, 0x1b, 0x24, 0x28, 0x45,
                     0x2b, 0x40, 0x2c, 0x21, 0x33, 0x7e];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_invalid_ir165_rows12_to19_transfers() {
        for (row, cell) in [(0x2b, 0x21), (0x34, 0x21),
                            (0x2c, 0x20), (0x2c, 0x33), (0x33, 0x46),
                            (0x33, 0x6c), (0x33, 0x7f)] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir165Rows12To19 { row, cell },
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
        }
        for body in [
            &[0x1b, 0x24, 0x28, 0x45, 0x2c][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x2c, 0x33][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x33, 0x46][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x33, 0x7e,
              0x1b, 0x24, 0x28, 0x45, 0x2c, 0x21][..],
        ] {
            let mut frame = vec![0x14, body.len() as u8];
            frame.extend_from_slice(body);
            assert!(decode_teletex_initial_candidate(&frame).is_err(),
                    "admitted invalid ISO-IR 165 rows 12-19 transfer {body:?}");
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir165_rows20_to38_graphics() {
        // ISO-IR 165 code-table pages 8-11 show 73 source-visible cells per row.
        let cells = (0x21..=0x32).chain(0x34..=0x45).chain(0x47..=0x6b);
        assert_eq!(cells.clone().count(), 73);
        let mut total = 0;
        for row in 0x34..=0x46 {
            for cell in cells.clone() {
                let value = TeletexInitialCandidate { characters: vec![
                    TeletexInitialCharacter::Ir165Rows20To38 { row, cell },
                ] };
                let frame = [0x14, 6, 0x1b, 0x24, 0x28, 0x45, row, cell];
                assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
                assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
                total += 1;
            }
        }
        assert_eq!(total, 1387);
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir165Rows12To19 { row: 0x33, cell: 0x7e },
            TeletexInitialCharacter::Ir165Rows20To38 { row: 0x34, cell: 0x21 },
            TeletexInitialCharacter::Ir165Rows20To38 { row: 0x46, cell: 0x6b },
        ] };
        let frame = [0x14, 10, 0x1b, 0x24, 0x28, 0x45,
                     0x33, 0x7e, 0x34, 0x21, 0x46, 0x6b];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_invalid_ir165_rows20_to38_transfers() {
        for (row, cell) in [(0x33, 0x21), (0x47, 0x21),
                            (0x34, 0x20), (0x34, 0x33), (0x46, 0x46),
                            (0x46, 0x6c), (0x46, 0x7f)] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir165Rows20To38 { row, cell },
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
        }
        for body in [
            &[0x1b, 0x24, 0x28, 0x45, 0x34][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x34, 0x33][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x46, 0x46][..],
            &[0x1b, 0x24, 0x28, 0x45, 0x46, 0x6b,
              0x1b, 0x24, 0x28, 0x45, 0x34, 0x21][..],
        ] {
            let mut frame = vec![0x14, body.len() as u8];
            frame.extend_from_slice(body);
            assert!(decode_teletex_initial_candidate(&frame).is_err(),
                    "admitted invalid ISO-IR 165 rows 20-38 transfer {body:?}");
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir87_greek_row() {
        for cell in (0x21..=0x38).chain(0x41..=0x58) {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir87Greek(cell),
            ] };
            let frame = [0x14, 5, 0x1b, 0x24, 0x42, 0x26, cell];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir87Hiragana(0x21),
            TeletexInitialCharacter::Ir87Katakana(0x76),
            TeletexInitialCharacter::Ir87Greek(0x58),
            TeletexInitialCharacter::Ir102(b'A'),
        ] };
        let frame = [0x14, 13, 0x1b, 0x24, 0x42, 0x24, 0x21, 0x25, 0x76,
                     0x26, 0x58, 0x1b, 0x28, 0x40, b'A'];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_unassigned_ir87_greek_cells() {
        for cell in [0x20, 0x39, 0x40, 0x59, 0x7e] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir87Greek(cell),
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
            let frame = [0x14, 5, 0x1b, 0x24, 0x42, 0x26, cell];
            assert!(decode_teletex_initial_candidate(&frame).is_err());
        }
        for contents in [
            vec![0x1b, 0x24, 0x42, 0x26],
            vec![0x1b, 0x24, 0x42, 0x26, 0x21, 0x1b, 0x24, 0x42, 0x26, 0x22],
            vec![0x1b, 0x24, 0x42, 0x29, 0x21],
        ] {
            let mut frame = vec![0x14, contents.len() as u8];
            frame.extend_from_slice(&contents);
            assert!(decode_teletex_initial_candidate(&frame).is_err(), "accepted {frame:?}");
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir87_cyrillic_row() {
        for cell in (0x21..=0x41).chain(0x51..=0x71) {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir87Cyrillic(cell),
            ] };
            let frame = [0x14, 5, 0x1b, 0x24, 0x42, 0x27, cell];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir87Greek(0x21),
            TeletexInitialCharacter::Ir87Cyrillic(0x71),
            TeletexInitialCharacter::Ir102(b'A'),
        ] };
        let frame = [0x14, 11, 0x1b, 0x24, 0x42, 0x26, 0x21, 0x27, 0x71,
                     0x1b, 0x28, 0x40, b'A'];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_unassigned_ir87_cyrillic_cells() {
        for cell in [0x20, 0x42, 0x50, 0x72, 0x7e] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir87Cyrillic(cell),
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
            let frame = [0x14, 5, 0x1b, 0x24, 0x42, 0x27, cell];
            assert!(decode_teletex_initial_candidate(&frame).is_err());
        }
        for contents in [
            vec![0x1b, 0x24, 0x42, 0x27],
            vec![0x1b, 0x24, 0x42, 0x27, 0x21, 0x1b, 0x24, 0x42, 0x27, 0x22],
            vec![0x1b, 0x24, 0x42, 0x29, 0x21],
        ] {
            let mut frame = vec![0x14, contents.len() as u8];
            frame.extend_from_slice(&contents);
            assert!(decode_teletex_initial_candidate(&frame).is_err(), "accepted {frame:?}");
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir87_box_drawing_row() {
        for cell in 0x21..=0x40 {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir87BoxDrawing(cell),
            ] };
            let frame = [0x14, 5, 0x1b, 0x24, 0x42, 0x28, cell];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir87Cyrillic(0x21),
            TeletexInitialCharacter::Ir87BoxDrawing(0x40),
            TeletexInitialCharacter::Ir102(b'A'),
        ] };
        let frame = [0x14, 11, 0x1b, 0x24, 0x42, 0x27, 0x21, 0x28, 0x40,
                     0x1b, 0x28, 0x40, b'A'];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_unassigned_ir87_box_drawing_cells() {
        for cell in [0x20, 0x41, 0x7e] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir87BoxDrawing(cell),
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
            let frame = [0x14, 5, 0x1b, 0x24, 0x42, 0x28, cell];
            assert!(decode_teletex_initial_candidate(&frame).is_err());
        }
        for contents in [
            vec![0x1b, 0x24, 0x42, 0x28],
            vec![0x1b, 0x24, 0x42, 0x28, 0x21, 0x1b, 0x24, 0x42, 0x28, 0x22],
            vec![0x1b, 0x24, 0x42, 0x29, 0x21],
        ] {
            let mut frame = vec![0x14, contents.len() as u8];
            frame.extend_from_slice(&contents);
            assert!(decode_teletex_initial_candidate(&frame).is_err(), "accepted {frame:?}");
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir87_first_kanji_row() {
        for cell in 0x21..=0x7e {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir87FirstKanji(cell),
            ] };
            let frame = [0x14, 5, 0x1b, 0x24, 0x42, 0x30, cell];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir87BoxDrawing(0x21),
            TeletexInitialCharacter::Ir87FirstKanji(0x7e),
            TeletexInitialCharacter::Ir102(b'A'),
        ] };
        let frame = [0x14, 11, 0x1b, 0x24, 0x42, 0x28, 0x21, 0x30, 0x7e,
                     0x1b, 0x28, 0x40, b'A'];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_invalid_ir87_first_kanji_cells() {
        for cell in [0x20, 0x7f] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir87FirstKanji(cell),
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
            let frame = [0x14, 5, 0x1b, 0x24, 0x42, 0x30, cell];
            assert!(decode_teletex_initial_candidate(&frame).is_err());
        }
        for contents in [
            vec![0x1b, 0x24, 0x42, 0x30],
            vec![0x1b, 0x24, 0x42, 0x30, 0x21, 0x1b, 0x24, 0x42, 0x30, 0x22],
            vec![0x1b, 0x24, 0x42, 0x29, 0x21],
        ] {
            let mut frame = vec![0x14, contents.len() as u8];
            frame.extend_from_slice(&contents);
            assert!(decode_teletex_initial_candidate(&frame).is_err(), "accepted {frame:?}");
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_remaining_ir87_kanji() {
        let mut assigned = 0;
        for row in 0x31..=0x74 {
            for cell in 0x21..=0x7e {
                if !ir87_remaining_kanji_cell(row, cell) {
                    continue;
                }
                assigned += 1;
                let value = TeletexInitialCandidate { characters: vec![
                    TeletexInitialCharacter::Ir87Kanji { row, cell },
                ] };
                let frame = [0x14, 5, 0x1b, 0x24, 0x42, row, cell];
                assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
                assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
            }
        }
        assert_eq!(assigned, 6259);
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir87FirstKanji(0x21),
            TeletexInitialCharacter::Ir87Kanji { row: 0x31, cell: 0x21 },
            TeletexInitialCharacter::Ir87Kanji { row: 0x74, cell: 0x24 },
            TeletexInitialCharacter::Ir102(b'A'),
        ] };
        let frame = [0x14, 13, 0x1b, 0x24, 0x42, 0x30, 0x21, 0x31, 0x21,
                     0x74, 0x24, 0x1b, 0x28, 0x40, b'A'];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_vacant_ir87_kanji_cells() {
        for (row, cell) in [(0x31, 0x20), (0x31, 0x7f), (0x4f, 0x54),
                            (0x4f, 0x7e), (0x74, 0x25), (0x74, 0x26),
                            (0x74, 0x7e), (0x75, 0x21), (0x2f, 0x7e)] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir87Kanji { row, cell },
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err(), "encoded {row:02x}{cell:02x}");
            let frame = [0x14, 5, 0x1b, 0x24, 0x42, row, cell];
            assert!(decode_teletex_initial_candidate(&frame).is_err(), "decoded {row:02x}{cell:02x}");
        }
        for contents in [
            vec![0x1b, 0x24, 0x42, 0x31],
            vec![0x1b, 0x24, 0x42, 0x31, 0x21, 0x1b, 0x24, 0x42, 0x31, 0x22],
        ] {
            let mut frame = vec![0x14, contents.len() as u8];
            frame.extend_from_slice(&contents);
            assert!(decode_teletex_initial_candidate(&frame).is_err(), "accepted {frame:?}");
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir87_non_kanji_rows() {
        let mut assigned = 0;
        for row in 0x21..=0x23 {
            for cell in 0x21..=0x7e {
                if !ir87_non_kanji_cell(row, cell) {
                    continue;
                }
                assigned += 1;
                let value = TeletexInitialCandidate { characters: vec![
                    TeletexInitialCharacter::Ir87NonKanji { row, cell },
                ] };
                let frame = [0x14, 5, 0x1b, 0x24, 0x42, row, cell];
                assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
                assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
            }
        }
        assert_eq!(assigned, 209);
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir87NonKanji { row: 0x21, cell: 0x21 },
            TeletexInitialCharacter::Ir87NonKanji { row: 0x22, cell: 0x7e },
            TeletexInitialCharacter::Ir87NonKanji { row: 0x23, cell: 0x7a },
            TeletexInitialCharacter::Ir87Kanji { row: 0x74, cell: 0x24 },
            TeletexInitialCharacter::Ir102(b'A'),
        ] };
        let frame = [0x14, 15, 0x1b, 0x24, 0x42, 0x21, 0x21, 0x22, 0x7e,
                     0x23, 0x7a, 0x74, 0x24, 0x1b, 0x28, 0x40, b'A'];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_vacant_ir87_non_kanji_cells() {
        for row in 0x21..=0x23 {
            for cell in 0x21..=0x7e {
                if ir87_non_kanji_cell(row, cell) {
                    continue;
                }
                let value = TeletexInitialCandidate { characters: vec![
                    TeletexInitialCharacter::Ir87NonKanji { row, cell },
                ] };
                assert!(encode_teletex_initial_candidate(&value).is_err(), "encoded {row:02x}{cell:02x}");
                let frame = [0x14, 5, 0x1b, 0x24, 0x42, row, cell];
                assert!(decode_teletex_initial_candidate(&frame).is_err(), "decoded {row:02x}{cell:02x}");
            }
        }
        for row in 0x29..=0x2f {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir87NonKanji { row, cell: 0x21 },
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
            assert!(decode_teletex_initial_candidate(&[0x14, 5, 0x1b, 0x24, 0x42, row, 0x21]).is_err());
        }
        for contents in [
            vec![0x1b, 0x24, 0x42, 0x21],
            vec![0x1b, 0x24, 0x42, 0x21, 0x21, 0x1b, 0x24, 0x42, 0x22, 0x21],
        ] {
            let mut frame = vec![0x14, contents.len() as u8];
            frame.extend_from_slice(&contents);
            assert!(decode_teletex_initial_candidate(&frame).is_err(), "accepted {frame:?}");
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir168_revision() {
        let mut assigned = 0;
        for row in 0x21..=0x74 {
            for cell in 0x21..=0x7e {
                if !ir168_cell(row, cell) {
                    continue;
                }
                assigned += 1;
                let value = TeletexInitialCandidate { characters: vec![
                    TeletexInitialCharacter::Ir168 { row, cell },
                ] };
                let frame = [0x14, 8, 0x1b, 0x26, 0x40, 0x1b, 0x24, 0x42, row, cell];
                assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
                assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
            }
        }
        assert_eq!(assigned, 6879);
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir87Kanji { row: 0x74, cell: 0x24 },
            TeletexInitialCharacter::Ir168 { row: 0x74, cell: 0x25 },
            TeletexInitialCharacter::Ir168 { row: 0x74, cell: 0x26 },
            TeletexInitialCharacter::Ir87Kanji { row: 0x74, cell: 0x24 },
            TeletexInitialCharacter::Ir102(b'A'),
        ] };
        let frame = [0x14, 24, 0x1b, 0x24, 0x42, 0x74, 0x24,
                     0x1b, 0x26, 0x40, 0x1b, 0x24, 0x42, 0x74, 0x25, 0x74, 0x26,
                     0x1b, 0x24, 0x42, 0x74, 0x24, 0x1b, 0x28, 0x40, b'A'];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_malformed_ir168_revision() {
        for (row, cell) in [(0x74, 0x27), (0x4f, 0x54), (0x29, 0x21),
                            (0x21, 0x20), (0x75, 0x21)] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir168 { row, cell },
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
            let frame = [0x14, 8, 0x1b, 0x26, 0x40, 0x1b, 0x24, 0x42, row, cell];
            assert!(decode_teletex_initial_candidate(&frame).is_err());
        }
        for contents in [
            vec![0x1b, 0x26, 0x40],
            vec![0x1b, 0x26, 0x40, 0x1b, 0x24],
            vec![0x1b, 0x26, 0x40, 0x1b, 0x24, 0x43, 0x74, 0x25],
            vec![0x1b, 0x26, 0x40, 0x1b, 0x24, 0x42],
            vec![0x1b, 0x26, 0x40, 0x1b, 0x24, 0x42,
                 0x1b, 0x26, 0x40, 0x1b, 0x24, 0x42, 0x74, 0x25],
            vec![0x1b, 0x24, 0x42, 0x74, 0x25],
        ] {
            let mut frame = vec![0x14, contents.len() as u8];
            frame.extend_from_slice(&contents);
            assert!(decode_teletex_initial_candidate(&frame).is_err(), "accepted {frame:?}");
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir150_greek_primary() {
        let mut assigned = 0;
        for byte in 0x21..=0x7e {
            if !ir150_cell(byte) {
                continue;
            }
            assigned += 1;
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir150(byte),
            ] };
            let frame = [0x14, 5, 0x1b, 0x28, 0x21, 0x40, byte];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        assert_eq!(assigned, 90);

        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir150(0x41),
            TeletexInitialCharacter::Ir150(0x53),
            TeletexInitialCharacter::Ir102(b'A'),
            TeletexInitialCharacter::Ir150(0x41),
            TeletexInitialCharacter::Ir6(b'A'),
        ] };
        let frame = [0x14, 19, 0x1b, 0x28, 0x21, 0x40, 0x41, 0x53,
                     0x1b, 0x28, 0x40, b'A', 0x1b, 0x28, 0x21, 0x40, 0x41,
                     0x1b, 0x28, 0x42, b'A'];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_invalid_ir150_and_normalizes_sigma_alias() {
        let alias = [0x14, 5, 0x1b, 0x28, 0x21, 0x40, 0x52];
        let sigma = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir150(0x53),
        ] };
        assert_eq!(decode_teletex_initial_candidate(&alias).unwrap(), sigma);
        assert_eq!(encode_teletex_initial_candidate(&sigma).unwrap(),
                   [0x14, 5, 0x1b, 0x28, 0x21, 0x40, 0x53]);
        assert!(encode_teletex_initial_candidate(&TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir150(0x52),
        ] }).is_err());
        for byte in [0x5a, 0x60, 0x7a] {
            assert!(decode_teletex_initial_candidate(&[0x14, 5, 0x1b, 0x28, 0x21, 0x40, byte]).is_err());
            assert!(encode_teletex_initial_candidate(&TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir150(byte),
            ] }).is_err());
        }
        for contents in [
            vec![0x1b, 0x28, 0x21],
            vec![0x1b, 0x28, 0x21, 0x41, 0x41],
            vec![0x1b, 0x28, 0x21, 0x40],
            vec![0x1b, 0x28, 0x21, 0x40, 0x1b, 0x28, 0x21, 0x40, 0x41],
        ] {
            let mut frame = vec![0x14, contents.len() as u8];
            frame.extend_from_slice(&contents);
            assert!(decode_teletex_initial_candidate(&frame).is_err(), "accepted {frame:?}");
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir126_right_hand_greek() {
        let mut assigned = 0;
        for byte in 0xa0..=0xff {
            if !ir126_cell(byte) {
                continue;
            }
            assigned += 1;
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir126(byte),
            ] };
            let frame = [0x14, 6, 0x1b, 0x2d, 0x46, 0x1b, 0x7e, byte];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        assert_eq!(assigned, 90);

        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir126(0xa6),
            TeletexInitialCharacter::Ir103(0xa6),
            TeletexInitialCharacter::Ir126(0xc1),
            TeletexInitialCharacter::Ir102(b'A'),
        ] };
        let frame = [0x14, 13, 0x1b, 0x2d, 0x46, 0x1b, 0x7e, 0xa6,
                     0x1b, 0x7d, 0xa6, 0x1b, 0x7e, 0xc1, b'A'];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_invalid_ir126_transfer() {
        for byte in [0xa4, 0xa5, 0xaa, 0xae, 0xd2, 0xff] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir126(byte),
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
            assert!(decode_teletex_initial_candidate(&[0x14, 6, 0x1b, 0x2d, 0x46,
                                                       0x1b, 0x7e, byte]).is_err());
        }
        for contents in [
            vec![0x1b, 0x2d],
            vec![0x1b, 0x2d, 0x47, 0x1b, 0x7e, 0xa0],
            vec![0x1b, 0x7e, 0xa0],
            vec![0x1b, 0x2d, 0x46, 0xa0],
            vec![0x1b, 0x2d, 0x46, 0x1b, 0x7e],
            vec![0x1b, 0x2d, 0x46, 0x1b, 0x7e, 0x1b, 0x7e, 0xa0],
            vec![0x1b, 0x2d, 0x46, 0x1b, 0x7d, 0xa0],
            vec![0x1b, 0x2d, 0x46, 0x1b, 0x7e, 0xa0,
                 0x1b, 0x2d, 0x46, 0xa0],
        ] {
            let mut frame = vec![0x14, contents.len() as u8];
            frame.extend_from_slice(&contents);
            assert!(decode_teletex_initial_candidate(&frame).is_err(), "accepted {frame:?}");
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir144_right_hand_cyrillic() {
        let mut assigned = 0;
        for byte in 0xa1..=0xff {
            assert!(ir144_cell(byte));
            assigned += 1;
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir144(byte),
            ] };
            let frame = [0x14, 6, 0x1b, 0x2d, 0x4c, 0x1b, 0x7e, byte];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        assert_eq!(assigned, 95);

        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir144(0xa1),
            TeletexInitialCharacter::Ir126(0xa6),
            TeletexInitialCharacter::Ir144(0xff),
            TeletexInitialCharacter::Ir103(0xa6),
            TeletexInitialCharacter::Ir144(0xc1),
            TeletexInitialCharacter::Ir102(b'A'),
        ] };
        let frame = [0x14, 21, 0x1b, 0x2d, 0x4c, 0x1b, 0x7e, 0xa1,
                     0x1b, 0x2d, 0x46, 0xa6, 0x1b, 0x2d, 0x4c, 0xff,
                     0x1b, 0x7d, 0xa6, 0x1b, 0x7e, 0xc1, b'A'];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_invalid_ir144_transfer() {
        assert!(!ir144_cell(0xa0));
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir144(0xa0),
        ] };
        assert!(encode_teletex_initial_candidate(&value).is_err());
        for contents in [
            vec![0x1b, 0x2d],
            vec![0x1b, 0x2d, 0x4d, 0x1b, 0x7e, 0xa1],
            vec![0x1b, 0x2d, 0x4c, 0xa1],
            vec![0x1b, 0x2d, 0x4c, 0x1b, 0x7e],
            vec![0x1b, 0x2d, 0x4c, 0x1b, 0x7e, 0xa0],
            vec![0x1b, 0x2d, 0x4c, 0x1b, 0x7e, 0x1b, 0x7e, 0xa1],
            vec![0x1b, 0x2d, 0x4c, 0x1b, 0x7e, 0xa1,
                 0x1b, 0x2d, 0x4c, 0xa1],
        ] {
            let mut frame = vec![0x14, contents.len() as u8];
            frame.extend_from_slice(&contents);
            assert!(decode_teletex_initial_candidate(&frame).is_err(), "accepted {frame:?}");
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir153_basic_cyrillic() {
        let mut assigned = 0;
        for byte in 0xa0..=0xff {
            if !ir153_cell(byte) {
                continue;
            }
            assigned += 1;
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir153(byte),
            ] };
            let frame = [0x14, 6, 0x1b, 0x2d, 0x4f, 0x1b, 0x7e, byte];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        assert_eq!(assigned, 68);

        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir153(0xa0),
            TeletexInitialCharacter::Ir144(0xa1),
            TeletexInitialCharacter::Ir153(0xad),
            TeletexInitialCharacter::Ir103(0xa6),
            TeletexInitialCharacter::Ir153(0xf1),
            TeletexInitialCharacter::Ir102(b'A'),
        ] };
        let frame = [0x14, 21, 0x1b, 0x2d, 0x4f, 0x1b, 0x7e, 0xa0,
                     0x1b, 0x2d, 0x4c, 0xa1, 0x1b, 0x2d, 0x4f, 0xad,
                     0x1b, 0x7d, 0xa6, 0x1b, 0x7e, 0xf1, b'A'];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_invalid_ir153_transfer() {
        for byte in 0xa0..=0xff {
            if ir153_cell(byte) {
                continue;
            }
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir153(byte),
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
            assert!(decode_teletex_initial_candidate(&[0x14, 6, 0x1b, 0x2d, 0x4f,
                                                       0x1b, 0x7e, byte]).is_err());
        }
        for contents in [
            vec![0x1b, 0x2d],
            vec![0x1b, 0x2d, 0x50, 0x1b, 0x7e, 0xb0],
            vec![0x1b, 0x2d, 0x4f, 0xb0],
            vec![0x1b, 0x2d, 0x4f, 0x1b, 0x7e],
            vec![0x1b, 0x2d, 0x4f, 0x1b, 0x7e, 0x1b, 0x7e, 0xb0],
            vec![0x1b, 0x2d, 0x4f, 0x1b, 0x7e, 0xb0,
                 0x1b, 0x2d, 0x4f, 0xb1],
        ] {
            let mut frame = vec![0x14, contents.len() as u8];
            frame.extend_from_slice(&contents);
            assert!(decode_teletex_initial_candidate(&frame).is_err(), "accepted {frame:?}");
        }
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir164_hebrew_supplement() {
        let mut assigned = 0;
        for byte in 0xa0..=0xff {
            if !ir164_cell(byte) {
                continue;
            }
            assigned += 1;
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir164(byte),
            ] };
            let frame = [0x14, 6, 0x1b, 0x2d, 0x53, 0x1b, 0x7e, byte];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        assert_eq!(assigned, 27);

        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir164(0xe0),
            TeletexInitialCharacter::Ir153(0xb0),
            TeletexInitialCharacter::Ir164(0xfa),
            TeletexInitialCharacter::Ir103(0xa6),
            TeletexInitialCharacter::Ir164(0xe1),
            TeletexInitialCharacter::Ir102(b'A'),
        ] };
        let frame = [0x14, 21, 0x1b, 0x2d, 0x53, 0x1b, 0x7e, 0xe0,
                     0x1b, 0x2d, 0x4f, 0xb0, 0x1b, 0x2d, 0x53, 0xfa,
                     0x1b, 0x7d, 0xa6, 0x1b, 0x7e, 0xe1, b'A'];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_invalid_ir164_transfer() {
        for byte in 0xa0..=0xff {
            if ir164_cell(byte) {
                continue;
            }
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir164(byte),
            ] };
            assert!(encode_teletex_initial_candidate(&value).is_err());
            assert!(decode_teletex_initial_candidate(&[0x14, 6, 0x1b, 0x2d, 0x53,
                                                       0x1b, 0x7e, byte]).is_err());
        }
        for contents in [
            vec![0x1b, 0x2d],
            vec![0x1b, 0x2d, 0x54, 0x1b, 0x7e, 0xe0],
            vec![0x1b, 0x2d, 0x53, 0xe0],
            vec![0x1b, 0x2d, 0x53, 0x1b, 0x7e],
            vec![0x1b, 0x2d, 0x53, 0x1b, 0x7e, 0x1b, 0x7e, 0xe0],
            vec![0x1b, 0x2d, 0x53, 0x1b, 0x7e, 0xe0,
                 0x1b, 0x2d, 0x53, 0xe1],
        ] {
            let mut frame = vec![0x14, contents.len() as u8];
            frame.extend_from_slice(&contents);
            assert!(decode_teletex_initial_candidate(&frame).is_err(), "accepted {frame:?}");
        }
    }

    #[test]
    fn teletex_initial_candidate_refuses_ir103_column_six_and_seven_gaps() {
        assert_eq!(decode_teletex_initial_candidate(&[0x14, 1, 0xe5]),
                   Err(TeletexInitialError::Invalid(
                       "Forbidden ISO-IR 103 position.".into())));
        assert_eq!(decode_teletex_initial_candidate(&[0x14, 1, 0xff]),
                   Err(TeletexInitialError::UnsupportedTransfer));
        for byte in [0xe5, 0xff] {
            assert!(encode_teletex_initial_candidate(&TeletexInitialCandidate {
                characters: vec![TeletexInitialCharacter::Ir103(byte)],
            }).is_err());
        }
        assert!(encode_teletex_initial_candidate(&TeletexInitialCandidate {
            characters: vec![TeletexInitialCharacter::Ir102(0xe0)],
        }).is_err());
        assert!(decode_teletex_initial_candidate(&[0x34, 1, 0xe0]).is_err());
    }

    #[test]
    fn teletex_initial_candidate_refuses_ir103_gaps_and_wrong_identity() {
        for byte in [0xa9, 0xaa, 0xac, 0xad, 0xae, 0xaf, 0xb9, 0xba] {
            assert!(matches!(decode_teletex_initial_candidate(&[0x14, 1, byte]),
                Err(TeletexInitialError::Invalid(_))));
            assert!(encode_teletex_initial_candidate(&TeletexInitialCandidate {
                characters: vec![TeletexInitialCharacter::Ir103(byte)] }).is_err());
        }
        for character in [TeletexInitialCharacter::Ir103(b'#'),
                          TeletexInitialCharacter::Ir102(0xa6)] {
            assert!(encode_teletex_initial_candidate(&TeletexInitialCandidate {
                characters: vec![character] }).is_err());
        }
        assert_eq!(decode_teletex_initial_candidate(&[0x14, 1, b'#']).unwrap().characters,
            vec![TeletexInitialCharacter::Ir102(b'#')]);
        assert_eq!(decode_teletex_initial_candidate(&[0x14, 1, 0xa6]).unwrap().characters,
            vec![TeletexInitialCharacter::Ir103(0xa6)]);
    }

    #[test]
    fn teletex_initial_candidate_keeps_ir103_diacritics_as_separate_graphics() {
        for byte in (0xc1..=0xc8).chain([0xca, 0xcb]).chain(0xcd..=0xcf) {
            let mark = TeletexInitialCharacter::Ir103NonSpacingDiacritic(byte);
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir102(b'A'), mark, TeletexInitialCharacter::Space,
            ] };
            let frame = [0x14, 3, b'A', byte, b' '];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
            let underlined = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir102NonSpacingUnderline, mark,
                TeletexInitialCharacter::Space,
            ] };
            let frame = [0x14, 3, 0x5f, byte, b' '];
            assert_eq!(encode_teletex_initial_candidate(&underlined).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), underlined);
        }
    }

    #[test]
    fn teletex_initial_candidate_refuses_unassociated_and_unassigned_diacritics() {
        for byte in (0xc1..=0xc8).chain([0xca, 0xcb]).chain(0xcd..=0xcf) {
            let mark = TeletexInitialCharacter::Ir103NonSpacingDiacritic(byte);
            for characters in [vec![mark], vec![mark, TeletexInitialCharacter::Ir102(b'B')],
                               vec![mark, TeletexInitialCharacter::Ir106Substitute,
                                    TeletexInitialCharacter::Space]] {
                assert!(encode_teletex_initial_candidate(&TeletexInitialCandidate { characters }).is_err());
            }
            for contents in [vec![byte], vec![byte, b'B'], vec![byte, 0x1a, b' ']] {
                let mut frame = vec![0x14, contents.len() as u8];
                frame.extend(contents);
                assert!(decode_teletex_initial_candidate(&frame).is_err());
            }
            assert!(encode_teletex_initial_candidate(&TeletexInitialCandidate {
                characters: vec![TeletexInitialCharacter::Ir103(byte), TeletexInitialCharacter::Space]
            }).is_err());
        }
        for byte in [0xc0, 0xc9, 0xcc] {
            assert!(matches!(decode_teletex_initial_candidate(&[0x14, 2, byte, b' ']),
                             Err(TeletexInitialError::Invalid(_))));
            assert!(encode_teletex_initial_candidate(&TeletexInitialCandidate {
                characters: vec![TeletexInitialCharacter::Ir103NonSpacingDiacritic(byte),
                                 TeletexInitialCharacter::Space]
            }).is_err());
        }
        for byte in 0xd0..=0xdf {
            assert!(matches!(decode_teletex_initial_candidate(&[0x14, 1, byte]),
                             Err(TeletexInitialError::Invalid(_))));
        }
    }

    #[test]
    fn teletex_initial_candidate_follows_annex_b_letter_combinations() {
        // T.61 Figure B-1: blank cells are undefined, and three cells define
        // only one case. Test every mark against every basic Latin letter.
        let combinations: &[(u8, &[u8])] = &[
            (0xc1, b"AaEeIiOoUu"),
            (0xc2, b"AaCcEegIiLlNnOoRrSsUuYyZz"),
            (0xc3, b"AaCcEeGgHhIiJjOoSsUuWwYy"),
            (0xc4, b"AaIiNnOoUu"),
            (0xc5, b"AaEeIiOoUu"),
            (0xc6, b"AaGgUu"),
            (0xc7, b"CcEeGgIZz"),
            (0xc8, b"AaEeIiOoUuYy"),
            (0xca, b"AaUu"),
            (0xcb, b"CcGKkLlNnRrSsTt"),
            (0xcd, b"OoUu"),
            (0xce, b"AaEeIiUu"),
            (0xcf, b"CcDdEeLlNnRrSsTtZz"),
        ];
        for &(mark, allowed) in combinations {
            for letter in (b'A'..=b'Z').chain(b'a'..=b'z') {
                let value = TeletexInitialCandidate { characters: vec![
                    TeletexInitialCharacter::Ir103NonSpacingDiacritic(mark),
                    TeletexInitialCharacter::Ir102(letter),
                ] };
                let frame = [0x14, 2, mark, letter];
                if allowed.contains(&letter) {
                    assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
                    assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
                } else {
                    assert!(encode_teletex_initial_candidate(&value).is_err(),
                            "accepted undefined {mark:02x} {letter:02x}");
                    assert!(decode_teletex_initial_candidate(&frame).is_err(),
                            "accepted undefined {mark:02x} {letter:02x}");
                }
            }
        }
    }

    #[test]
    fn teletex_initial_candidate_keeps_composites_adjacent_after_underline_controls() {
        let underline = TeletexInitialCharacter::Ir102NonSpacingUnderline;
        let mark = TeletexInitialCharacter::Ir103NonSpacingDiacritic(0xc2);
        let letter = TeletexInitialCharacter::Ir102(b'A');
        let backspace = TeletexInitialCharacter::Ir106Format(TeletexFormatControl::Backspace);
        let value = TeletexInitialCandidate { characters: vec![underline, backspace, mark, letter] };
        let frame = [0x14, 4, 0x5f, 0x08, 0xc2, b'A'];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        let invalid = TeletexInitialCandidate { characters: vec![mark, backspace, letter] };
        assert!(encode_teletex_initial_candidate(&invalid).is_err());
        assert!(decode_teletex_initial_candidate(&[0x14, 3, 0xc2, 0x08, b'A']).is_err());
        assert!(decode_teletex_initial_candidate(&[0x14, 3, 0xc2, 0xc2, b'A']).is_err());
    }

    #[test]
    fn teletex_initial_candidate_keeps_primary_reception_distinct_from_supplementary_graphics() {
        for (primary, supplementary, recommended) in [
            (0x23, 0xa6, TeletexInitialCharacter::number_sign()),
            (0x24, 0xa8, TeletexInitialCharacter::currency_sign()),
        ] {
            let primary_value = TeletexInitialCandidate {
                characters: vec![TeletexInitialCharacter::Ir102(primary)]
            };
            let supplementary_value = TeletexInitialCandidate {
                characters: vec![recommended]
            };
            assert_eq!(recommended, TeletexInitialCharacter::Ir103(supplementary));
            assert_eq!(encode_teletex_initial_candidate(&primary_value).unwrap(),
                [0x14, 1, primary]);
            assert_eq!(decode_teletex_initial_candidate(&[0x14, 1, primary]).unwrap(),
                primary_value);
            assert_eq!(encode_teletex_initial_candidate(&supplementary_value).unwrap(),
                [0x14, 1, supplementary]);
            assert_eq!(decode_teletex_initial_candidate(&[0x14, 1, supplementary]).unwrap(),
                supplementary_value);
            assert_ne!(primary_value, supplementary_value);
            let underlined = TeletexInitialCandidate {
                characters: vec![TeletexInitialCharacter::Ir102NonSpacingUnderline,
                                 TeletexInitialCharacter::Ir102(primary)]
            };
            let frame = [0x14, 2, 0x5f, primary];
            assert_eq!(encode_teletex_initial_candidate(&underlined).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), underlined);
        }
    }

    #[test]
    fn teletex_initial_candidate_associates_nonspacing_underline() {
        let underline = TeletexInitialCharacter::Ir102NonSpacingUnderline;
        for (graphic, byte) in [
            (TeletexInitialCharacter::Space, b' '),
            (TeletexInitialCharacter::Ir102(b'A'), b'A'),
            (TeletexInitialCharacter::Ir103(0xa6), 0xa6),
        ] {
            let value = TeletexInitialCandidate { characters: vec![underline, graphic] };
            let frame = [0x14, 2, 0x5f, byte];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        let value = TeletexInitialCandidate {
            characters: (0..64).flat_map(|_| [underline, TeletexInitialCharacter::Space]).collect(),
        };
        let frame = encode_teletex_initial_candidate(&value).unwrap();
        assert_eq!(&frame[..3], &[0x14, 0x81, 0x80]);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_allows_controls_before_underlined_graphic() {
        let underline = TeletexInitialCharacter::Ir102NonSpacingUnderline;
        let down = TeletexInitialCharacter::Ir107PartialLine(TeletexPartialLineControl::Down);
        let up = TeletexInitialCharacter::Ir107PartialLine(TeletexPartialLineControl::Up);
        let value = TeletexInitialCandidate { characters: vec![
            underline, down, TeletexInitialCharacter::Space, up,
            underline, TeletexInitialCharacter::Ir106Format(TeletexFormatControl::Backspace),
            TeletexInitialCharacter::Ir102(b'A'),
        ] };
        let frame = [0x14, 7, 0x5f, 0x8b, b' ', 0x8c, 0x5f, 0x08, b'A'];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_unassociated_underline() {
        let underline = TeletexInitialCharacter::Ir102NonSpacingUnderline;
        let bs = TeletexInitialCharacter::Ir106Format(TeletexFormatControl::Backspace);
        for (characters, contents) in [
            (vec![underline], vec![0x5f]),
            (vec![TeletexInitialCharacter::Ir102(b'A'), underline], vec![b'A', 0x5f]),
            (vec![underline, bs], vec![0x5f, 0x08]),
            (vec![underline, underline, TeletexInitialCharacter::Space], vec![0x5f, 0x5f, b' ']),
            (vec![underline, TeletexInitialCharacter::Delete], vec![0x5f, 0x7f]),
        ] {
            assert!(encode_teletex_initial_candidate(&TeletexInitialCandidate { characters }).is_err());
            let mut frame = vec![0x14, contents.len() as u8];
            frame.extend_from_slice(&contents);
            assert!(decode_teletex_initial_candidate(&frame).is_err(), "accepted {frame:?}");
        }
        assert!(encode_teletex_initial_candidate(&TeletexInitialCandidate {
            characters: vec![TeletexInitialCharacter::Ir102(0x5f), TeletexInitialCharacter::Space]
        }).is_err());
    }

    #[test]
    fn teletex_initial_candidate_refuses_unsupported_transfer_and_noncanonical_frames() {
        for byte in [0x1b, 0x80, 0xa0, 0xff] {
            assert_eq!(decode_teletex_initial_candidate(&[0x14, 1, byte]),
                Err(TeletexInitialError::UnsupportedTransfer));
        }
        for byte in [0x00, 0x1f] {
            assert!(matches!(decode_teletex_initial_candidate(&[0x14, 1, byte]),
                Err(TeletexInitialError::Invalid(_))));
        }
        for frame in [&[][..], &[0x14][..], &[0x14, 2, b'A'][..],
                      &[0x14, 0x81, 1, b'A'][..], &[0x34, 0][..],
                      &[0x14, 0, 0x14, 0][..], &[0x13, 1, b'A'][..]] {
            assert!(decode_teletex_initial_candidate(frame).is_err(), "accepted {frame:?}");
        }
        let value = TeletexInitialCandidate { characters: vec![TeletexInitialCharacter::Ir102(b'B'); 128] };
        let frame = encode_teletex_initial_candidate(&value).unwrap();
        assert_eq!(&frame[..3], &[0x14, 0x81, 0x80]);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        assert!(encode_teletex_initial_candidate(&TeletexInitialCandidate {
            characters: vec![TeletexInitialCharacter::Space; MAX_VALUE_BYTES + 1] }).is_err());
    }

    #[test]
    fn teletex_initial_candidate_keeps_ir106_format_function_identity() {
        let controls = [
            (TeletexFormatControl::Backspace, 0x08),
            (TeletexFormatControl::LineFeed, 0x0a),
            (TeletexFormatControl::CarriageReturn, 0x0d),
        ];
        for (control, byte) in controls {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir102(b'A'),
                TeletexInitialCharacter::Ir106Format(control),
                TeletexInitialCharacter::Ir102(b'B'),
            ] };
            let frame = [0x14, 3, b'A', byte, b'B'];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir106Format(TeletexFormatControl::LineFeed); 128
        ] };
        let frame = encode_teletex_initial_candidate(&value).unwrap();
        assert_eq!(&frame[..3], &[0x14, 0x81, 0x80]);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_pairs_form_feed_with_carriage_return() {
        let cr = TeletexInitialCharacter::Ir106Format(TeletexFormatControl::CarriageReturn);
        let ff = TeletexInitialCharacter::Ir106Format(TeletexFormatControl::FormFeed);
        for (bytes, characters) in [
            ([0x0d, 0x0c], [cr, ff]),
            ([0x0c, 0x0d], [ff, cr]),
        ] {
            let value = TeletexInitialCandidate { characters: characters.to_vec() };
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(),
                [0x14, 2, bytes[0], bytes[1]]);
            assert_eq!(decode_teletex_initial_candidate(&[0x14, 2, bytes[0], bytes[1]]).unwrap(), value);
        }
        let value = TeletexInitialCandidate {
            characters: (0..64).flat_map(|_| [cr, ff]).collect(),
        };
        let frame = encode_teletex_initial_candidate(&value).unwrap();
        assert_eq!(&frame[..3], &[0x14, 0x81, 0x80]);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_refuses_unpaired_or_reused_form_feed() {
        let cr = TeletexInitialCharacter::Ir106Format(TeletexFormatControl::CarriageReturn);
        let ff = TeletexInitialCharacter::Ir106Format(TeletexFormatControl::FormFeed);
        let a = TeletexInitialCharacter::Ir102(b'A');
        for bytes in [&[0x0c][..], &[0x0c, b'A', 0x0d], &[0x0d, b'A', 0x0c],
                      &[0x0c, 0x0d, 0x0c], &[0x0d, 0x0c, 0x0c]] {
            let mut frame = vec![0x14, bytes.len() as u8];
            frame.extend_from_slice(bytes);
            assert!(decode_teletex_initial_candidate(&frame).is_err(), "accepted {frame:?}");
        }
        for characters in [vec![ff], vec![ff, a, cr], vec![cr, a, ff],
                           vec![ff, cr, ff], vec![cr, ff, ff]] {
            assert!(encode_teletex_initial_candidate(&TeletexInitialCandidate { characters }).is_err());
        }
        // LF may move vertically without CR; a standalone CR also retains its own meaning.
        for byte in [0x0a, 0x0d] {
            assert!(decode_teletex_initial_candidate(&[0x14, 1, byte]).is_ok());
        }
    }

    #[test]
    fn teletex_initial_candidate_keeps_ir106_substitute_identity() {
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir102(b'A'),
            TeletexInitialCharacter::Ir106Substitute,
            TeletexInitialCharacter::Ir102(b'B'),
        ] };
        let frame = [0x14, 3, b'A', 0x1a, b'B'];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);

        let repeated = TeletexInitialCandidate {
            characters: vec![TeletexInitialCharacter::Ir106Substitute; 128]
        };
        let frame = encode_teletex_initial_candidate(&repeated).unwrap();
        assert_eq!(&frame[..4], &[0x14, 0x81, 0x80, 0x1a]);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), repeated);
    }

    #[test]
    fn teletex_initial_candidate_keeps_other_ir106_refusals_after_substitute() {
        for byte in [0x09, 0x0b, 0x0e, 0x0f, 0x19, 0x1b, 0x1c] {
            assert!(decode_teletex_initial_candidate(&[0x14, 1, byte]).is_err(),
                "admitted unresolved control {byte:#x}");
        }
        assert!(encode_teletex_initial_candidate(&TeletexInitialCandidate {
            characters: vec![TeletexInitialCharacter::Ir102(0x1a)]
        }).is_err());
    }

    #[test]
    fn teletex_initial_candidate_refuses_unresolved_ir106_and_ir107_controls() {
        // IR 106 assigns some of these as shifts or ESC, subject to T.61
        // conditions; IR 107 assigns PLD, PLU and CSI with further semantics.
        for byte in [0x00, 0x09, 0x0b, 0x0e, 0x0f, 0x1b,
                     0x8b, 0x8c, 0x9b] {
            assert!(decode_teletex_initial_candidate(&[0x14, 1, byte]).is_err(),
                "admitted unresolved control {byte:#x}");
        }
        assert!(encode_teletex_initial_candidate(&TeletexInitialCandidate {
            characters: vec![TeletexInitialCharacter::Ir102(0x08)]
        }).is_err());
    }

    #[test]
    fn teletex_initial_candidate_keeps_ir107_partial_line_pairs() {
        for (start, end, first, last) in [
            (TeletexPartialLineControl::Down, TeletexPartialLineControl::Up, 0x8b, 0x8c),
            (TeletexPartialLineControl::Up, TeletexPartialLineControl::Down, 0x8c, 0x8b),
        ] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir102(b'A'),
                TeletexInitialCharacter::Ir107PartialLine(start),
                TeletexInitialCharacter::Ir102(b'B'),
                TeletexInitialCharacter::Ir107PartialLine(end),
                TeletexInitialCharacter::Ir102(b'C'),
            ] };
            let frame = [0x14, 5, b'A', first, b'B', last, b'C'];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir107PartialLine(TeletexPartialLineControl::Down),
            TeletexInitialCharacter::Ir107PartialLine(TeletexPartialLineControl::Up),
        ] };
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), [0x14, 2, 0x8b, 0x8c]);
        assert_eq!(decode_teletex_initial_candidate(&[0x14, 2, 0x8b, 0x8c]).unwrap(), value);
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir107_graphic_rendition() {
        use TeletexGraphicRendition::{Default, Underline};
        let value = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir102(b'A'),
            TeletexInitialCharacter::Ir107GraphicRendition(Underline),
            TeletexInitialCharacter::Ir102(b'B'),
            TeletexInitialCharacter::Ir107GraphicRendition(Default),
            TeletexInitialCharacter::Ir102(b'C'),
        ] };
        let frame = [0x14, 9, b'A', 0x9b, b'4', b'm', b'B', 0x9b, b'0', b'm', b'C'];
        assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
        assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        // T.61 also permits omitting a parameter when its default applies.
        let omitted_default = [0x14, 2, 0x9b, b'm'];
        assert_eq!(decode_teletex_initial_candidate(&omitted_default).unwrap().characters,
                   vec![TeletexInitialCharacter::Ir107GraphicRendition(Default)]);
        let with_partial_line = [0x14, 8, 0x9b, b'4', b'm', 0x8b, b'A', 0x8c, 0x9b, b'm'];
        assert_eq!(decode_teletex_initial_candidate(&with_partial_line).unwrap().characters,
                   vec![TeletexInitialCharacter::Ir107GraphicRendition(Underline),
                        TeletexInitialCharacter::Ir107PartialLine(TeletexPartialLineControl::Down),
                        TeletexInitialCharacter::Ir102(b'A'),
                        TeletexInitialCharacter::Ir107PartialLine(TeletexPartialLineControl::Up),
                        TeletexInitialCharacter::Ir107GraphicRendition(Default)]);
    }

    #[test]
    fn teletex_initial_candidate_refuses_invalid_ir107_graphic_rendition() {
        for body in [
            &[0x9b][..], &[0x9b, b'4'][..], &[0x9b, b'5', b'm'][..],
            &[0x9b, b'0', b'4', b'm'][..], &[0x9b, b'4', b';', b'0', b'm'][..],
            &[0x9b, b'4', b'K'][..], &[0x9b, b'4', 0x20, b'm'][..],
            &[0x9b, b'4', b'm', 0x80][..],
        ] {
            let mut frame = vec![0x14, body.len() as u8];
            frame.extend_from_slice(body);
            assert!(decode_teletex_initial_candidate(&frame).is_err(),
                    "admitted invalid CSI sequence {body:?}");
        }
        let frame = [0x14, 6, 0x1b, 0x28, 0x42, 0x9b, b'4', b'm'];
        assert!(decode_teletex_initial_candidate(&frame).is_err());
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir107_vertical_spacing() {
        use TeletexVerticalSpacing::{Six, Four, Three, Twelve};
        for (spacing, parameter) in [(Six, b'0'), (Four, b'1'), (Three, b'2'), (Twelve, b'3')] {
            let value = TeletexInitialCandidate { characters: vec![
                TeletexInitialCharacter::Ir107VerticalSpacing(spacing),
                TeletexInitialCharacter::Ir102(b'A'),
            ] };
            let frame = [0x14, 5, 0x9b, parameter, 0x20, b'L', b'A'];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        assert_eq!(decode_teletex_initial_candidate(&[0x14, 3, 0x9b, 0x20, b'L'])
                   .unwrap().characters,
                   vec![TeletexInitialCharacter::Ir107VerticalSpacing(Six)]);
    }

    #[test]
    fn teletex_initial_candidate_refuses_invalid_ir107_vertical_spacing() {
        for body in [
            &[0x9b, b'4', 0x20, b'L'][..], &[0x9b, b'1', b'L'][..],
            &[0x9b, b'0', b'1', 0x20, b'L'][..], &[0x9b, b'1', b';', b'2', 0x20, b'L'][..],
            &[0x9b, b'1', 0x20][..], &[0x9b, 0x20][..],
        ] {
            let mut frame = vec![0x14, body.len() as u8];
            frame.extend_from_slice(body);
            assert!(decode_teletex_initial_candidate(&frame).is_err(),
                    "admitted invalid SVS sequence {body:?}");
        }
        // An earlier G0 designation cannot be consumed by a presentation control.
        assert!(decode_teletex_initial_candidate(&[0x14, 7, 0x1b, 0x28, 0x42,
                                                    0x9b, b'0', 0x20, b'L']).is_err());
    }

    #[test]
    fn teletex_initial_candidate_roundtrips_ir107_page_and_horizontal_spacing() {
        use TeletexPageFormat::{Vertical, Horizontal};
        for (control, parameter, final_byte) in [
            (TeletexInitialCharacter::Ir107PageFormat(Vertical), b'0', b'J'),
            (TeletexInitialCharacter::Ir107PageFormat(Horizontal), b'1', b'J'),
            (TeletexInitialCharacter::Ir107HorizontalSpacingDefault, b'0', b'K'),
        ] {
            let value = TeletexInitialCandidate { characters: vec![
                control, TeletexInitialCharacter::Ir102(b'A'),
            ] };
            let frame = [0x14, 5, 0x9b, parameter, 0x20, final_byte, b'A'];
            assert_eq!(encode_teletex_initial_candidate(&value).unwrap(), frame);
            assert_eq!(decode_teletex_initial_candidate(&frame).unwrap(), value);
        }
        for (final_byte, control) in [
            (b'J', TeletexInitialCharacter::Ir107PageFormat(Vertical)),
            (b'K', TeletexInitialCharacter::Ir107HorizontalSpacingDefault),
        ] {
            assert_eq!(decode_teletex_initial_candidate(&[0x14, 3, 0x9b, 0x20, final_byte])
                       .unwrap().characters, vec![control]);
        }
    }

    #[test]
    fn teletex_initial_candidate_refuses_invalid_ir107_page_and_horizontal_spacing() {
        for body in [
            &[0x9b, b'2', 0x20, b'J'][..], &[0x9b, b'1', 0x20, b'K'][..],
            &[0x9b, b'0', b'J'][..], &[0x9b, b'0', b'K'][..],
            &[0x9b, b'0', b'1', 0x20, b'J'][..],
            &[0x9b, b'1', b';', b'0', 0x20, b'J'][..],
            &[0x9b, b'1', 0x20][..], &[0x9b, 0x20][..],
        ] {
            let mut frame = vec![0x14, body.len() as u8];
            frame.extend_from_slice(body);
            assert!(decode_teletex_initial_candidate(&frame).is_err(),
                    "admitted invalid page or spacing CSI sequence {body:?}");
        }
        assert!(decode_teletex_initial_candidate(&[0x14, 7, 0x1b, 0x28, 0x42,
                                                    0x9b, b'0', 0x20, b'J']).is_err());
    }

    #[test]
    fn teletex_initial_candidate_refuses_unpaired_or_interrupted_ir107() {
        for body in [
            &[0x8b][..], &[0x8c][..], &[0x8b, 0x8b, 0x8c][..],
            &[0x8c, 0x8c, 0x8b][..], &[0x8b, b'A', 0x0a, 0x8c][..],
            &[0x8c, b'A', 0x0c, 0x8b][..], &[0x8b, b'A', 0x0d, 0x8c][..],
            &[0x8b, 0x8c, 0x8b][..], &[0x8b, 0x9b, 0x8c][..],
        ] {
            let mut frame = vec![0x14, body.len() as u8];
            frame.extend_from_slice(body);
            assert!(decode_teletex_initial_candidate(&frame).is_err(),
                "admitted invalid partial-line sequence {body:?}");
        }
        let invalid = TeletexInitialCandidate { characters: vec![
            TeletexInitialCharacter::Ir107PartialLine(TeletexPartialLineControl::Down),
            TeletexInitialCharacter::Ir106Format(TeletexFormatControl::LineFeed),
            TeletexInitialCharacter::Ir107PartialLine(TeletexPartialLineControl::Up),
        ] };
        assert!(encode_teletex_initial_candidate(&invalid).is_err());
    }

    #[test]
    fn utf8_string_candidate_uses_own_primitive_tag_and_exact_bytes() {
        for (text, expected) in [
            ("", vec![0x0c, 0]),
            ("A", vec![0x0c, 1, 0x41]),
            ("Å", vec![0x0c, 2, 0xc3, 0x85]),
            ("𝄞", vec![0x0c, 4, 0xf0, 0x9d, 0x84, 0x9e]),
        ] {
            assert_eq!(encode_utf8_string_candidate(text).unwrap(), expected);
            let candidate = decode_utf8_string_candidate(&expected).unwrap();
            assert_eq!(candidate.text, text);
            assert_eq!(candidate.scalar_count, text.chars().count());
        }
    }

    #[test]
    fn utf8_string_candidate_keeps_distinct_sequences_and_inert_data() {
        let decomposed = "A\u{030a}";
        let composed = "Å";
        let left = encode_utf8_string_candidate(decomposed).unwrap();
        let right = encode_utf8_string_candidate(composed).unwrap();
        assert_eq!(left, [0x0c, 3, 0x41, 0xcc, 0x8a]);
        assert_ne!(left, right);
        assert_eq!(decode_utf8_string_candidate(&left).unwrap().scalar_count, 2);
        for text in ["\u{feff}A", "\0", "\n", "\u{0301}"] {
            let encoded = encode_utf8_string_candidate(text).unwrap();
            assert_eq!(decode_utf8_string_candidate(&encoded).unwrap().text, text);
        }
    }

    #[test]
    fn utf8_string_candidate_refuses_malformed_nonshortest_and_wrong_tag() {
        for contents in [&[0xc0, 0x80][..], &[0x80][..], &[0xe2, 0x82][..],
                         &[0xed, 0xa0, 0x80][..], &[0xf4, 0x90, 0x80, 0x80][..],
                         &[0xf8, 0x88, 0x80, 0x80, 0x80][..], &[0xfe][..], &[0xff][..]] {
            let frame = encode(UTF8_STRING_TAG, contents).unwrap();
            assert!(decode_utf8_string_candidate(&frame).is_err());
        }
        for frame in [&[][..], &[0x0c][..], &[0x2c, 0][..], &[0x13, 0][..],
                      &[0x0c, 0x81, 1, b'A'][..], &[0x0c, 0, 0x0c, 0][..]] {
            assert!(decode_utf8_string_candidate(frame).is_err());
        }
    }

    #[test]
    fn utf8_string_candidate_enforces_finite_octet_limit() {
        let largest = "A".repeat(MAX_VALUE_BYTES);
        assert!(encode_utf8_string_candidate(&largest).is_ok());
        assert!(encode_utf8_string_candidate(&(largest + "A")).is_err());
        let excessive = vec![b'A'; MAX_VALUE_BYTES + 1];
        let mut frame = vec![0x0c, 0x83, 0x10, 0, 1];
        frame.extend_from_slice(&excessive);
        assert!(decode_utf8_string_candidate(&frame).is_err());
    }

    #[test]
    fn utf8_string_candidate_size_counts_scalars_instead_of_utf8_octets() {
        let text = "\u{1d11e}";
        let size_one = [Utf8StringCandidateConstraint::Size { min: 1, max: 1 }];
        let size_two = [Utf8StringCandidateConstraint::Size { min: 2, max: 2 }];
        let frame = encode_utf8_string_candidate(text).unwrap();
        assert_eq!(frame[0], 0x0c);
        assert_eq!(frame[1], 4);
        assert_eq!(encode_utf8_string_candidate_constrained(text, &size_one).unwrap(), frame);
        assert_eq!(decode_utf8_string_candidate_constrained(&frame, &size_one).unwrap().scalar_count, 1);
        assert!(encode_utf8_string_candidate_constrained(text, &size_two).is_err());
        assert!(decode_utf8_string_candidate_constrained(&frame, &size_two).is_err());
        assert!(validate_utf8_string_candidate_constraints(
            Utf8StringCandidate { text, scalar_count: 4 }, &size_one).is_err());
        assert!(validate_utf8_string_candidate_constraints(
            Utf8StringCandidate { text, scalar_count: 1 },
            &[Utf8StringCandidateConstraint::Size { min: 2, max: 1 }]).is_err());
    }

    #[test]
    fn utf8_string_candidate_alphabet_and_single_value_keep_exact_sequence() {
        let decomposed = "e\u{301}";
        let composed = "\u{e9}";
        let allowed = [Utf8StringCandidateConstraint::PermittedAlphabet(decomposed),
                       Utf8StringCandidateConstraint::SingleValue(decomposed)];
        let frame = encode_utf8_string_candidate_constrained(decomposed, &allowed).unwrap();
        assert_eq!(decode_utf8_string_candidate_constrained(&frame, &allowed).unwrap().text,
                   decomposed);
        assert!(encode_utf8_string_candidate_constrained(composed, &allowed).is_err());
        assert!(decode_utf8_string_candidate_constrained(
            &encode_utf8_string_candidate(composed).unwrap(), &allowed).is_err());
        let alphabet_only = [Utf8StringCandidateConstraint::PermittedAlphabet("e")];
        assert!(encode_utf8_string_candidate_constrained(decomposed, &alphabet_only).is_err());
        assert!(decode_utf8_string_candidate_constrained(&[0x0c, 2, 0xc0, 0xaf], &allowed).is_err());
        assert!(decode_utf8_string_candidate_constrained(&[0x13, 1, b'e'], &allowed).is_err());
    }

    #[test]
    fn numeric_string_preserves_empty_spaces_repeats_and_length_edges() {
        for text in ["", " ", "0", "000  19 ", " 1234567890 "] {
            let frame = encode_numeric_string(text).unwrap();
            assert_eq!(frame[0], 18);
            assert_eq!(decode_numeric_string(&frame).unwrap(), text);
            assert_eq!(numeric_string_value(decode_exact(&frame).unwrap()).unwrap(), text);
        }
        for size in [127, 128, 255, 256, MAX_VALUE_BYTES] {
            let text = "0".repeat(size);
            assert_eq!(decode_numeric_string(&encode_numeric_string(&text).unwrap()).unwrap(), text);
        }
        assert!(encode_numeric_string(&"0".repeat(MAX_VALUE_BYTES + 1)).is_err());
    }

    #[test]
    fn numeric_string_refuses_non_repertoire_and_noncanonical_frames() {
        for text in ["+1", "-1", "1.0", "1e3", "A", "０", "\t", "\n", "\0", "é"] {
            assert!(encode_numeric_string(text).is_err(), "accepted {text:?}");
        }
        for byte in [0, 0x1b, 0x2b, 0x2d, 0x2e, 0x2f, 0x3a, 0x7f, 0xa0, 0xb0, 0xff] {
            assert!(decode_numeric_string(&[18, 1, byte]).is_err(), "accepted {byte:02x}");
        }
        for frame in [&[][..], &[18][..], &[0x32, 0][..], &[19, 0][..],
                      &[18, 1][..], &[18, 0x81, 1, b'0'][..],
                      &[18, 0, 18, 0][..], &[18, 0x80, 0, 0][..]] {
            assert!(decode_numeric_string(frame).is_err(), "accepted {frame:?}");
        }
    }

    #[test]
    fn printable_string_preserves_exact_repertoire_order_and_length_edges() {
        for text in ["", " ", "Aa0", "  AAbb00  ", "'()+,-./:=?", "Zz9"] {
            let frame = encode_printable_string(text).unwrap();
            assert_eq!(frame[0], 19);
            assert_eq!(decode_printable_string(&frame).unwrap(), text);
            assert_eq!(printable_string_value(decode_exact(&frame).unwrap()).unwrap(), text);
        }
        for size in [127, 128, 255, 256, MAX_VALUE_BYTES] {
            let text = "A".repeat(size);
            assert_eq!(decode_printable_string(&encode_printable_string(&text).unwrap()).unwrap(), text);
        }
        assert!(encode_printable_string(&"A".repeat(MAX_VALUE_BYTES + 1)).is_err());
    }

    #[test]
    fn printable_string_exhaustively_checks_single_octet_repertoire() {
        let allowed = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789 '()+,-./:=?";
        for byte in 0..=255u8 {
            let frame = [19, 1, byte];
            assert_eq!(decode_printable_string(&frame).is_ok(), allowed.contains(&byte),
                       "octet {byte:02x}");
        }
        for text in ["!", "\"", "#", "$", "%", "&", "*", ";", "<", ">", "@", "[", "\\", "]", "^", "_", "`", "{", "|", "}", "~", "é", "Ａ"] {
            assert!(encode_printable_string(text).is_err(), "accepted {text:?}");
        }
        for frame in [&[][..], &[19][..], &[0x33, 0][..], &[18, 0][..],
                      &[19, 1][..], &[19, 0x81, 1, b'A'][..],
                      &[19, 0, 19, 0][..], &[19, 0x80, 0, 0][..]] {
            assert!(decode_printable_string(frame).is_err(), "accepted {frame:?}");
        }
    }

    #[test]
    fn ia5_string_preserves_all_fixed_positions_and_length_edges() {
        let all: Vec<u8> = (0..=127).collect();
        for value in [&[][..], b"A", b"\0\x1b[0m\x0e\x0f\r\n\x7f\0", &all] {
            let frame = encode_ia5_string(value).unwrap();
            assert_eq!(frame[0], 22);
            assert_eq!(decode_ia5_string(&frame).unwrap(), value);
            assert_eq!(ia5_string_value(decode_exact(&frame).unwrap()).unwrap(), value);
        }
        for size in [127, 128, 255, 256, MAX_VALUE_BYTES] {
            let value = vec![0x1b; size];
            assert_eq!(decode_ia5_string(&encode_ia5_string(&value).unwrap()).unwrap(), value);
        }
        assert!(encode_ia5_string(&vec![0; MAX_VALUE_BYTES + 1]).is_err());
    }

    #[test]
    fn ia5_string_rejects_high_bit_positions_and_noncanonical_frames() {
        for byte in 0..=255u8 {
            let frame = [22, 1, byte];
            assert_eq!(decode_ia5_string(&frame).is_ok(), byte <= 0x7f,
                       "octet {byte:02x}");
            assert_eq!(encode_ia5_string(&[byte]).is_ok(), byte <= 0x7f,
                       "octet {byte:02x}");
        }
        for frame in [&[][..], &[22][..], &[0x36, 0][..], &[21, 0][..],
                      &[22, 1][..], &[22, 0x81, 1, b'A'][..],
                      &[22, 0, 22, 0][..], &[22, 0x80, 0, 0][..]] {
            assert!(decode_ia5_string(frame).is_err(), "accepted {frame:?}");
        }
    }

    #[test]
    fn ia5_string_constraints_keep_exact_fixed_positions_and_character_counts() {
        let all: Vec<u8> = (0..=127).collect();
        let constraints = [Ia5StringConstraint::Size { min: 128, max: 128 },
                           Ia5StringConstraint::PermittedAlphabet(&all)];
        let frame = encode_ia5_string_constrained(&all, &constraints).unwrap();
        assert_eq!(&frame[..3], &[0x16, 0x81, 0x80]);
        assert_eq!(&frame[3..], &all);
        assert_eq!(decode_ia5_string_constrained(&frame, &constraints).unwrap(), all);

        for value in [&b"\x1b(B"[..], &b"A\0B"[..], &b"\x0eA\x0fB"[..],
                      &b"\r\n\\n\x7f"[..]] {
            let constraints = [Ia5StringConstraint::Size { min: value.len(), max: value.len() },
                               Ia5StringConstraint::PermittedAlphabet(value),
                               Ia5StringConstraint::SingleValue(value)];
            let frame = encode_ia5_string_constrained(value, &constraints).unwrap();
            assert_eq!(&frame[2..], value);
            assert_eq!(decode_ia5_string_constrained(&frame, &constraints).unwrap(), value);
        }
        let empty = [Ia5StringConstraint::Size { min: 0, max: 0 },
                     Ia5StringConstraint::PermittedAlphabet(b"")];
        assert_eq!(encode_ia5_string_constrained(b"", &empty).unwrap(), [0x16, 0]);
        assert_eq!(decode_ia5_string_constrained(&[0x16, 0], &empty).unwrap(), b"");
    }

    #[test]
    fn ia5_string_constraints_refuse_excluded_or_invalid_values_without_rewriting() {
        let escaped = [0x16, 3, 0x1b, b'(', b'B'];
        for constraint in [Ia5StringConstraint::Size { min: 2, max: 2 },
                           Ia5StringConstraint::PermittedAlphabet(b"(B"),
                           Ia5StringConstraint::SingleValue(b"ABC")]
        {
            assert!(decode_ia5_string_constrained(&escaped, &[constraint]).is_err());
        }
        assert!(encode_ia5_string_constrained(b"\x1b(B",
            &[Ia5StringConstraint::PermittedAlphabet(b"(B")]).is_err());
        assert!(encode_ia5_string_constrained(b"ABC",
            &[Ia5StringConstraint::Size { min: 4, max: 2 }]).is_err());
        assert!(encode_ia5_string_constrained(b"A",
            &[Ia5StringConstraint::PermittedAlphabet(&[0xff])]).is_err());
        assert!(encode_ia5_string_constrained(b"A",
            &[Ia5StringConstraint::SingleValue(&[0xff])]).is_err());
        assert!(encode_ia5_string_constrained(&[0x80], &[]).is_err());
        assert!(decode_ia5_string_constrained(&[0x16, 1, 0x80], &[]).is_err());
        for frame in [&[0x36, 0][..], &[0x16, 0x81, 1, b'A'][..],
                      &[0x16, 0x80, 0, 0][..], &[0x16, 2, b'A'][..]] {
            assert!(decode_ia5_string_constrained(frame, &[]).is_err());
        }
        let many: Vec<_> = (0..129).map(|_| Ia5StringConstraint::Size { min: 0, max: 1 }).collect();
        assert!(validate_ia5_string_constraints(b"A", &many).is_err());
    }

    #[test]
    fn ia5_string_whole_value_set_admits_only_complete_fixed_position_values() {
        let values: [&[u8]; 3] = [b"", b"A\0B", b"\x1b(B"];
        let constraints = [Ia5StringConstraint::WholeValueSet(&values)];
        for value in values {
            let frame = encode_ia5_string_constrained(value, &constraints).unwrap();
            assert_eq!(decode_ia5_string_constrained(&frame, &constraints).unwrap(), value);
        }
        for excluded in [b"A".as_slice(), b"\0B", b"\x1b", b"\x1b(b"] {
            assert!(encode_ia5_string_constrained(excluded, &constraints).is_err());
            let frame = encode_ia5_string(excluded).unwrap();
            assert!(decode_ia5_string_constrained(&frame, &constraints).is_err());
        }
        let sized = [Ia5StringConstraint::WholeValueSet(&values),
                     Ia5StringConstraint::Size { min: 3, max: 3 }];
        assert!(encode_ia5_string_constrained(b"", &sized).is_err());
        assert_eq!(decode_ia5_string_constrained(&[0x16, 3, b'A', 0, b'B'], &sized).unwrap(), b"A\0B");
    }

    #[test]
    fn ia5_string_whole_value_set_refuses_invalid_and_unbounded_descriptors() {
        assert!(encode_ia5_string_constrained(b"", &[Ia5StringConstraint::WholeValueSet(&[])]).is_err());
        assert!(encode_ia5_string_constrained(b"A", &[Ia5StringConstraint::WholeValueSet(&[b"A", b"\x80"])]).is_err());
        let too_many = vec![b"A".as_slice(); 129];
        assert!(encode_ia5_string_constrained(b"A", &[Ia5StringConstraint::WholeValueSet(&too_many)]).is_err());
        let large = vec![b'A'; MAX_VALUE_BYTES];
        let values: [&[u8]; 2] = [&large, b"B"];
        assert!(encode_ia5_string_constrained(&large, &[Ia5StringConstraint::WholeValueSet(&values)]).is_err());
    }

    #[test]
    fn visible_string_preserves_ir6_graphics_and_minimal_lengths() {
        assert_eq!(encode_visible_string(" @~").unwrap(), [0x1a, 3, 0x20, 0x40, 0x7e]);
        let all: String = (0x20..=0x7e).map(char::from).collect();
        for text in ["", " ", "A", " @~", "AA  ~", &all] {
            let frame = encode_visible_string(text).unwrap();
            assert_eq!(decode_visible_string(&frame).unwrap(), text);
            assert_eq!(visible_string_value(decode_exact(&frame).unwrap()).unwrap(), text);
        }
        for size in [127, 128, 255, 256, MAX_VALUE_BYTES] {
            let text = "~".repeat(size);
            let frame = encode_visible_string(&text).unwrap();
            if size == 127 {
                assert_eq!(&frame[..2], &[0x1a, 127]);
            } else if size == 128 {
                assert_eq!(&frame[..3], &[0x1a, 0x81, 0x80]);
            }
            assert_eq!(decode_visible_string(&frame).unwrap(), text);
        }
        assert!(encode_visible_string(&"~".repeat(MAX_VALUE_BYTES + 1)).is_err());
    }

    #[test]
    fn visible_string_rejects_every_other_octet_and_noncanonical_frames() {
        for byte in 0..=255u8 {
            let allowed = (0x20..=0x7e).contains(&byte);
            assert_eq!(decode_visible_string(&[0x1a, 1, byte]).is_ok(), allowed,
                       "octet {byte:02x}");
        }
        for frame in [&[][..], &[0x1a][..], &[0x3a, 0][..], &[0x16, 0][..],
                      &[0x1a, 1][..], &[0x1a, 0x81, 1, b'A'][..],
                      &[0x1a, 0, 0x1a, 0][..], &[0x1a, 0x80, 0, 0][..]] {
            assert!(decode_visible_string(frame).is_err(), "accepted {frame:?}");
        }
    }

    #[test]
    fn visible_string_keeps_ir6_identity_through_selected_tagging() {
        fn checked(tlv: Tlv<'_>) -> Result<(), String> {
            visible_string_value(tlv).map(|_| ())
        }
        let text = "\\^`~";
        let own = encode_visible_string(text).unwrap();
        assert_eq!(own, [0x1a, 4, 0x5c, 0x5e, 0x60, 0x7e]);
        let implicit = Tag { class: TagClass::ContextSpecific, constructed: false, number: 0 };
        let explicit = Tag { class: TagClass::ContextSpecific, constructed: true, number: 1 };
        let replaced = encode_implicit(implicit, VISIBLE_STRING_TAG, checked, &own).unwrap();
        assert_eq!(replaced, [0x80, 4, 0x5c, 0x5e, 0x60, 0x7e]);
        let restored = decode_implicit(&replaced, implicit, VISIBLE_STRING_TAG, checked).unwrap();
        assert_eq!(decode_visible_string(&restored).unwrap(), text);
        let wrapped = encode_explicit(explicit, VISIBLE_STRING_TAG, checked, &own).unwrap();
        assert_eq!(wrapped, [0xa1, 6, 0x1a, 4, 0x5c, 0x5e, 0x60, 0x7e]);
        assert_eq!(visible_string_value(decode_explicit(&wrapped, explicit,
            VISIBLE_STRING_TAG, checked).unwrap()).unwrap(), text);
        assert!(decode_visible_string(&replaced).is_err());
        assert!(decode_visible_string(&wrapped).is_err());
        assert!(decode_implicit(&[0x80, 1, 0x7f], implicit, VISIBLE_STRING_TAG, checked).is_err());
        assert!(decode_explicit(&[0xa1, 3, 0x1a, 1, 0], explicit,
            VISIBLE_STRING_TAG, checked).is_err());
        for invalid in ["\n", "\u{7f}", "\u{80}"] {
            assert!(encode_visible_string(invalid).is_err());
        }
    }

    #[test]
    fn universal_string_candidate_preserves_fixed_four_octet_order() {
        assert_eq!(encode_universal_string_candidate(&[]).unwrap(), [0x1c, 0]);
        assert_eq!(encode_universal_string_candidate(&[0x41]).unwrap(),
                   [0x1c, 4, 0, 0, 0, 0x41]);
        let positions = [0x41, 0x1d11e, 0xfeff];
        let frame = encode_universal_string_candidate(&positions).unwrap();
        assert_eq!(frame, [0x1c, 12, 0, 0, 0, 0x41,
                           0, 1, 0xd1, 0x1e, 0, 0, 0xfe, 0xff]);
        assert_eq!(decode_universal_string_candidate(&frame).unwrap().positions, positions);
        assert_eq!(universal_string_candidate_value(decode_exact(&frame).unwrap())
                   .unwrap().positions, positions);
        let boundary = vec![0x41; 32];
        assert_eq!(&encode_universal_string_candidate(&boundary).unwrap()[..3],
                   &[0x1c, 0x81, 0x80]);
        assert!(encode_universal_string_candidate(&vec![0x41; MAX_VALUE_BYTES / 4 + 1]).is_err());
    }

    #[test]
    fn universal_string_candidate_refuses_invalid_units_and_der_frames() {
        for position in [0xd800, 0xdfff, 0xfdd0, 0xfdef, 0xfffe, 0xffff,
                         0x1fffe, 0x10ffff, 0x110000, 0x01000000] {
            assert!(encode_universal_string_candidate(&[position]).is_err(),
                    "accepted position {position:x}");
            let mut frame = vec![0x1c, 4];
            frame.extend_from_slice(&position.to_be_bytes());
            assert!(decode_universal_string_candidate(&frame).is_err(),
                    "accepted position {position:x}");
        }
        for frame in [&[][..], &[0x1c][..], &[0x3c, 0][..], &[0x1a, 0][..],
                      &[0x1c, 3, 0, 0, 0][..], &[0x1c, 4, 0, 0, 0][..],
                      &[0x1c, 0x81, 4, 0, 0, 0, 0x41][..],
                      &[0x1c, 0x80, 0, 0][..], &[0x1c, 0, 0x1c, 0][..]] {
            assert!(decode_universal_string_candidate(frame).is_err(),
                    "accepted frame {frame:?}");
        }
    }

    #[test]
    fn universal_string_candidate_constraints_keep_whole_position_order() {
        let positions = [0x41, 0x1f600, 0x41];
        let allowed = [0x41, 0x1f600];
        let constraints = [
            UniversalStringCandidateConstraint::Size { min: 3, max: 3 },
            UniversalStringCandidateConstraint::PermittedPositions(&allowed),
            UniversalStringCandidateConstraint::SingleValue(&positions),
        ];
        let frame = encode_universal_string_candidate_constrained(&positions, &constraints).unwrap();
        assert_eq!(frame, [0x1c, 12, 0, 0, 0, 0x41,
                           0, 1, 0xf6, 0, 0, 0, 0, 0x41]);
        assert_eq!(decode_universal_string_candidate_constrained(&frame, &constraints)
                   .unwrap().positions, positions);
        assert!(encode_universal_string_candidate_constrained(
            &[0x41, 0x41, 0x1f600], &constraints).is_err());
        assert!(decode_universal_string_candidate_constrained(
            &encode_universal_string_candidate(&[0x41, 0x41, 0x1f600]).unwrap(),
            &constraints).is_err());
        let empty = [UniversalStringCandidateConstraint::Size { min: 0, max: 0 },
                     UniversalStringCandidateConstraint::PermittedPositions(&[])];
        assert_eq!(encode_universal_string_candidate_constrained(&[], &empty).unwrap(), [0x1c, 0]);
        assert!(decode_universal_string_candidate_constrained(&[0x1c, 0], &empty).is_ok());
    }

    #[test]
    fn universal_string_candidate_constraints_reject_invalid_profiles_and_frames() {
        let value = [0x41, 0x1f600];
        for constraint in [
            UniversalStringCandidateConstraint::Size { min: 3, max: 2 },
            UniversalStringCandidateConstraint::Size { min: 0, max: 1 },
            UniversalStringCandidateConstraint::PermittedPositions(&[0x41]),
            UniversalStringCandidateConstraint::PermittedPositions(&[0x1f600, 0x41]),
            UniversalStringCandidateConstraint::PermittedPositions(&[0x41, 0x41]),
            UniversalStringCandidateConstraint::PermittedPositions(&[0x41, 0xd800]),
            UniversalStringCandidateConstraint::SingleValue(&[0x41, 0xd800]),
            UniversalStringCandidateConstraint::SingleValue(&[0x1f600, 0x41]),
        ] {
            assert!(encode_universal_string_candidate_constrained(&value, &[constraint]).is_err());
        }
        let constraints = [UniversalStringCandidateConstraint::Size { min: 2, max: 2 }];
        for frame in [&[0x1c, 0][..], &[0x1a, 0][..], &[0x1c, 4, 0, 0, 0, 0x41, 0][..]] {
            assert!(decode_universal_string_candidate_constrained(frame, &constraints).is_err());
        }
        let many: Vec<_> = (0..129).map(|_| UniversalStringCandidateConstraint::Size { min: 0, max: 2 }).collect();
        assert!(encode_universal_string_candidate_constrained(&value, &many).is_err());
        let too_many = vec![0x41; 4097];
        assert!(encode_universal_string_candidate_constrained(
            &value, &[UniversalStringCandidateConstraint::PermittedPositions(&too_many)]).is_err());
    }

    #[test]
    fn bmp_string_candidate_preserves_fixed_two_octet_order() {
        assert_eq!(encode_bmp_string_candidate(&[]).unwrap(), [0x1e, 0]);
        assert_eq!(encode_bmp_string_candidate(&[0x41]).unwrap(), [0x1e, 2, 0, 0x41]);
        let positions = [0x41, 0x20ac, 0xfeff];
        let frame = encode_bmp_string_candidate(&positions).unwrap();
        assert_eq!(frame, [0x1e, 6, 0, 0x41, 0x20, 0xac, 0xfe, 0xff]);
        assert_eq!(decode_bmp_string_candidate(&frame).unwrap().positions, positions);
        assert_eq!(bmp_string_candidate_value(decode_exact(&frame).unwrap())
                   .unwrap().positions, positions);
        let boundary = vec![0x41; 64];
        assert_eq!(&encode_bmp_string_candidate(&boundary).unwrap()[..3],
                   &[0x1e, 0x81, 0x80]);
        assert!(encode_bmp_string_candidate(&vec![0x41; MAX_VALUE_BYTES / 2 + 1]).is_err());
    }

    #[test]
    fn bmp_string_candidate_refuses_surrogates_reservations_and_bad_frames() {
        for position in [0xd800u16, 0xdbff, 0xdc00, 0xdfff, 0xfdd0, 0xfdef,
                         0xfffe, 0xffff] {
            assert!(encode_bmp_string_candidate(&[position]).is_err(),
                    "accepted position {position:x}");
            let mut frame = vec![0x1e, 2];
            frame.extend_from_slice(&position.to_be_bytes());
            assert!(decode_bmp_string_candidate(&frame).is_err(),
                    "accepted position {position:x}");
        }
        // A UTF-16 surrogate pair is not one UCS-2 BMP character.
        assert!(decode_bmp_string_candidate(&[0x1e, 4, 0xd8, 0x34, 0xdd, 0x1e]).is_err());
        for frame in [&[][..], &[0x1e][..], &[0x3e, 0][..], &[0x1c, 0][..],
                      &[0x1e, 1, 0][..], &[0x1e, 2, 0][..],
                      &[0x1e, 0x81, 2, 0, 0x41][..],
                      &[0x1e, 0x80, 0, 0][..], &[0x1e, 0, 0x1e, 0][..]] {
            assert!(decode_bmp_string_candidate(frame).is_err(),
                    "accepted frame {frame:?}");
        }
    }

    #[test]
    fn bmp_string_candidate_constraints_keep_whole_position_order() {
        let positions = [0x41, 0x20ac, 0x41];
        let allowed = [0x41, 0x20ac];
        let constraints = [
            BmpStringCandidateConstraint::Size { min: 3, max: 3 },
            BmpStringCandidateConstraint::PermittedPositions(&allowed),
            BmpStringCandidateConstraint::SingleValue(&positions),
        ];
        let frame = encode_bmp_string_candidate_constrained(&positions, &constraints).unwrap();
        assert_eq!(frame, [0x1e, 6, 0, 0x41, 0x20, 0xac, 0, 0x41]);
        assert_eq!(decode_bmp_string_candidate_constrained(&frame, &constraints)
                   .unwrap().positions, positions);
        assert!(encode_bmp_string_candidate_constrained(
            &[0x41, 0x41, 0x20ac], &constraints).is_err());
        assert!(decode_bmp_string_candidate_constrained(
            &encode_bmp_string_candidate(&[0x41, 0x41, 0x20ac]).unwrap(),
            &constraints).is_err());
        let empty = [BmpStringCandidateConstraint::Size { min: 0, max: 0 },
                     BmpStringCandidateConstraint::PermittedPositions(&[])];
        assert_eq!(encode_bmp_string_candidate_constrained(&[], &empty).unwrap(), [0x1e, 0]);
        assert!(decode_bmp_string_candidate_constrained(&[0x1e, 0], &empty).is_ok());
    }

    #[test]
    fn bmp_string_candidate_constraints_reject_invalid_profiles_and_frames() {
        let value = [0x41, 0x20ac];
        for constraint in [
            BmpStringCandidateConstraint::Size { min: 3, max: 2 },
            BmpStringCandidateConstraint::Size { min: 0, max: 1 },
            BmpStringCandidateConstraint::PermittedPositions(&[0x41]),
            BmpStringCandidateConstraint::PermittedPositions(&[0x20ac, 0x41]),
            BmpStringCandidateConstraint::PermittedPositions(&[0x41, 0x41]),
            BmpStringCandidateConstraint::PermittedPositions(&[0x41, 0xd800]),
            BmpStringCandidateConstraint::SingleValue(&[0x41, 0xd800]),
            BmpStringCandidateConstraint::SingleValue(&[0x20ac, 0x41]),
        ] {
            assert!(encode_bmp_string_candidate_constrained(&value, &[constraint]).is_err());
        }
        let constraints = [BmpStringCandidateConstraint::Size { min: 2, max: 2 }];
        for frame in [&[0x1e, 0][..], &[0x1c, 0][..], &[0x1e, 2, 0, 0x41, 0][..]] {
            assert!(decode_bmp_string_candidate_constrained(frame, &constraints).is_err());
        }
        let many: Vec<_> = (0..129).map(|_| BmpStringCandidateConstraint::Size { min: 0, max: 2 }).collect();
        assert!(encode_bmp_string_candidate_constrained(&value, &many).is_err());
        let too_many = vec![0x41; 4097];
        assert!(encode_bmp_string_candidate_constrained(
            &value, &[BmpStringCandidateConstraint::PermittedPositions(&too_many)]).is_err());
    }

    #[test]
    fn real_candidate_preserves_zero_and_special_identities() {
        let cases = [
            (RealCandidate::PlusZero, vec![0x09, 0]),
            (RealCandidate::MinusZero, vec![0x09, 1, 0x43]),
            (RealCandidate::PlusInfinity, vec![0x09, 1, 0x40]),
            (RealCandidate::MinusInfinity, vec![0x09, 1, 0x41]),
            (RealCandidate::NotANumber, vec![0x09, 1, 0x42]),
        ];
        for (value, frame) in cases {
            assert_eq!(encode_real_candidate(&value).unwrap(), frame);
            assert_eq!(decode_real_candidate(&frame).unwrap(), value);
        }
        for frame in [&[0x09, 1, 0x44][..], &[0x09, 2, 0x40, 0][..],
                      &[0x29, 0][..], &[0x09, 0, 0x09, 0][..],
                      &[0x09, 1, 1][..], &[0x09, 1, 2][..]] {
            assert!(decode_real_candidate(frame).is_err(), "accepted {frame:?}");
        }
        assert!(encode_real_candidate(&RealCandidate::Binary {
            negative: false, mantissa: 0, exponent: 0,
        }).is_err());
        assert!(encode_real_candidate(&RealCandidate::Decimal {
            negative: false, mantissa: 0, exponent: 0,
        }).is_err());
    }

    #[test]
    fn real_candidate_binary_minimal_exponent_and_odd_magnitude() {
        let one = RealCandidate::Binary { negative: false, mantissa: 1, exponent: 0 };
        let minus_one = RealCandidate::Binary { negative: true, mantissa: 1, exponent: 0 };
        assert_eq!(encode_real_candidate(&one).unwrap(), [0x09, 3, 0x80, 0, 1]);
        assert_eq!(encode_real_candidate(&minus_one).unwrap(), [0x09, 3, 0xc0, 0, 1]);
        assert_eq!(decode_real_candidate(&[0x09, 3, 0x80, 0xff, 3]).unwrap(),
                   RealCandidate::Binary { negative: false, mantissa: 3, exponent: -1 });
        assert_eq!(encode_real_candidate(&RealCandidate::Binary {
            negative: false, mantissa: 6, exponent: -2,
        }).unwrap(), [0x09, 3, 0x80, 0xff, 3]);
        assert_eq!(RealCandidate::Binary { negative: false, mantissa: 6, exponent: -2 },
                   RealCandidate::Binary { negative: false, mantissa: 3, exponent: -1 });
        for (exponent, octets) in [
            (127, vec![0x7f]), (128, vec![0, 0x80]),
            (-128, vec![0x80]), (-129, vec![0xff, 0x7f]),
            (32_768, vec![0, 0x80, 0]),
        ] {
            let frame = encode_real_candidate(&RealCandidate::Binary {
                negative: false, mantissa: 1, exponent,
            }).unwrap();
            let content = &frame[2..];
            assert_eq!(&content[1..1 + octets.len()], &octets);
            assert_eq!(decode_real_candidate(&frame).unwrap(),
                       RealCandidate::Binary { negative: false, mantissa: 1, exponent });
        }
        let wide = encode_real_candidate(&RealCandidate::Binary {
            negative: false, mantissa: 1, exponent: 8_388_608,
        }).unwrap();
        assert_eq!(wide, [0x09, 7, 0x83, 4, 0, 0x80, 0, 0, 1]);
        assert_eq!(decode_real_candidate(&wide).unwrap(),
                   RealCandidate::Binary { negative: false, mantissa: 1, exponent: 8_388_608 });
        let high = RealCandidate::Binary {
            negative: true, mantissa: u128::MAX, exponent: i64::MAX,
        };
        assert_eq!(decode_real_candidate(&encode_real_candidate(&high).unwrap()).unwrap(), high);
        assert!(encode_real_candidate(&RealCandidate::Binary {
            negative: false, mantissa: 2, exponent: i64::MAX,
        }).unwrap_err().contains("representation limit"));
        for content in [&[0x80, 0, 0][..], &[0x80, 0, 2][..],
                        &[0x80, 0, 0, 1][..], &[0x84, 0, 1][..],
                        &[0x90, 0, 1][..], &[0x88, 0, 1][..],
                        &[0x81, 0, 0, 1][..], &[0x83, 0, 0, 1][..],
                        &[0x83, 4, 0, 0x80, 0, 0][..]] {
            let mut frame = vec![0x09, content.len() as u8];
            frame.extend_from_slice(content);
            assert!(decode_real_candidate(&frame).is_err(), "accepted {frame:?}");
        }
        assert!(decode_real_candidate(&[0x09, 11, 0x83, 9, 1, 0, 0, 0, 0, 0, 0, 0, 0])
                .unwrap_err().contains("magnitude"));
        assert!(decode_real_candidate(&[0x09, 12, 0x83, 9, 1, 0, 0, 0, 0, 0, 0, 0, 0, 1])
                .unwrap_err().contains("representation limit"));
    }

    #[test]
    fn real_candidate_decimal_nr3_keeps_base_and_refuses_ber_forms() {
        let value = RealCandidate::Decimal { negative: false, mantissa: 12_300, exponent: -4 };
        let frame = encode_real_candidate(&value).unwrap();
        assert_eq!(frame, [0x09, 8, 0x03, b'1', b'2', b'3', b'.', b'E', b'-', b'2']);
        assert_eq!(decode_real_candidate(&frame).unwrap(),
                   RealCandidate::Decimal { negative: false, mantissa: 123, exponent: -2 });
        assert_eq!(encode_real_candidate(&RealCandidate::Decimal {
            negative: false, mantissa: 100, exponent: -2,
        }).unwrap(), [0x09, 6, 3, b'1', b'.', b'E', b'+', b'0']);
        assert_ne!(decode_real_candidate(&[0x09, 6, 3, b'1', b'.', b'E', b'+', b'0']).unwrap(),
                   RealCandidate::Binary { negative: false, mantissa: 1, exponent: 0 });
        let lowest_exponent = RealCandidate::Decimal {
            negative: true, mantissa: 1, exponent: i64::MIN,
        };
        assert_eq!(decode_real_candidate(&encode_real_candidate(&lowest_exponent).unwrap())
                   .unwrap(), lowest_exponent);
        for text in ["+123.E-2", "0123.E-2", "1230.E-3", "123.E+2",
                     "123.E02", "123.E-0", "123.E0", "123e-2", "123",
                     "1.23E+0", "123.E-2 ", "123. E-2"] {
            let mut content = vec![3];
            content.extend_from_slice(text.as_bytes());
            let mut frame = vec![0x09, content.len() as u8];
            frame.extend_from_slice(&content);
            assert!(decode_real_candidate(&frame).is_err(), "accepted {text}");
        }
        assert!(decode_real_candidate(&[0x09, 4, 3, b'0', b'.', b'E']).is_err());
    }

    #[test]
    fn real_candidate_single_value_keeps_exact_base_and_special_identity() {
        let binary = RealCandidate::Binary { negative: false, mantissa: 6, exponent: -2 };
        let equivalent = RealCandidate::Binary { negative: false, mantissa: 3, exponent: -1 };
        let decimal = RealCandidate::Decimal { negative: false, mantissa: 3, exponent: -1 };
        let constraint = [RealCandidateConstraint::SingleValue(&equivalent)];
        let frame = encode_real_candidate_constrained(&binary, &constraint).unwrap();
        assert_eq!(decode_real_candidate_constrained(&frame, &constraint).unwrap(), equivalent);
        assert!(encode_real_candidate_constrained(&decimal, &constraint).is_err());
        assert!(decode_real_candidate_constrained(
            &encode_real_candidate(&decimal).unwrap(), &constraint).is_err());
        for (value, other) in [
            (RealCandidate::PlusZero, RealCandidate::MinusZero),
            (RealCandidate::PlusInfinity, RealCandidate::MinusInfinity),
            (RealCandidate::NotANumber, RealCandidate::PlusInfinity),
        ] {
            let one = [RealCandidateConstraint::SingleValue(&value)];
            let frame = encode_real_candidate_constrained(&value, &one).unwrap();
            assert_eq!(decode_real_candidate_constrained(&frame, &one).unwrap(), value);
            assert!(encode_real_candidate_constrained(&other, &one).is_err());
        }
        assert!(decode_real_candidate_constrained(&[0x29, 0], &constraint).is_err());
        assert!(decode_real_candidate_constrained(&[0x09, 0, 0x09, 0], &constraint).is_err());
    }

    #[test]
    fn real_candidate_value_set_refuses_invalid_members_and_limits() {
        let negative = RealCandidate::Decimal { negative: true, mantissa: 25, exponent: -1 };
        let positive = RealCandidate::Decimal { negative: false, mantissa: 25, exponent: -1 };
        let allowed = [RealCandidate::MinusZero, negative.clone(), RealCandidate::NotANumber];
        let constraint = [RealCandidateConstraint::PermittedValues(&allowed)];
        let frame = encode_real_candidate_constrained(&negative, &constraint).unwrap();
        assert_eq!(decode_real_candidate_constrained(&frame, &constraint).unwrap(), negative);
        assert!(encode_real_candidate_constrained(&positive, &constraint).is_err());
        assert!(encode_real_candidate_constrained(&RealCandidate::PlusZero, &constraint).is_err());
        assert!(encode_real_candidate_constrained(&negative,
            &[RealCandidateConstraint::PermittedValues(&[])]).is_err());
        let invalid = RealCandidate::Binary { negative: false, mantissa: 0, exponent: 0 };
        assert!(encode_real_candidate_constrained(&invalid,
            &[RealCandidateConstraint::SingleValue(&invalid)]).is_err());
        assert!(encode_real_candidate_constrained(&negative,
            &[RealCandidateConstraint::PermittedValues(&[invalid])]).is_err());
        let too_many = vec![RealCandidate::PlusZero; 4097];
        assert!(encode_real_candidate_constrained(&negative,
            &[RealCandidateConstraint::PermittedValues(&too_many)]).is_err());
        let many: Vec<_> = (0..129)
            .map(|_| RealCandidateConstraint::SingleValue(&negative)).collect();
        assert!(encode_real_candidate_constrained(&negative, &many).is_err());
    }

    fn integer_component(value: Tlv<'_>) -> Result<(), String> {
        integer_value(value).map(|_| ())
    }

    fn oid_component(value: Tlv<'_>) -> Result<(), String> {
        oid_value(value).map(|_| ())
    }

    fn null_component(value: Tlv<'_>) -> Result<(), String> {
        null_value(value)
    }

    fn explicit_integer_component(value: Tlv<'_>) -> Result<(), String> {
        if value.tag.class != TagClass::ContextSpecific || !value.tag.constructed
            || !matches!(value.tag.number, 2 | 3)
        {
            return Err("Wrong explicit INTEGER tag.".into());
        }
        decode_integer(value.value).map(|_| ())
    }

    fn explicit_sequence_component(value: Tlv<'_>) -> Result<(), String> {
        if value.tag.class != TagClass::ContextSpecific || !value.tag.constructed
            || !matches!(value.tag.number, 0 | 1)
            || decode_exact(value.value)?.tag != SEQUENCE_TAG
        {
            return Err("Expected explicit algorithm SEQUENCE.".into());
        }
        Ok(())
    }

    #[test]
    fn sequence_uses_selected_rsa_public_key_order_and_complete_children() {
        // RFC 8017 A.1.1: RSAPublicKey has two required INTEGER components.
        let fields = [
            SequenceField { tag: INTEGER_TAG, presence: SequencePresence::Required, validate: integer_component },
            SequenceField { tag: INTEGER_TAG, presence: SequencePresence::Required, validate: integer_component },
        ];
        let modulus = [2, 2, 0, 0x80];
        let exponent = [2, 3, 1, 0, 1];
        let encoded = encode_sequence_fields(&fields, &[Some(&modulus), Some(&exponent)]).unwrap();
        assert_eq!(encoded, [0x30, 9, 2, 2, 0, 0x80, 2, 3, 1, 0, 1]);
        let decoded = decode_sequence_fields(&encoded, &fields).unwrap();
        assert_eq!(decoded[0].unwrap().full, modulus);
        assert_eq!(decoded[1].unwrap().full, exponent);
        for invalid in [
            &[0x30, 4, 2, 2, 0, 0x80][..],
            &[0x30, 9, 2, 2, 0, 0x80, 2, 3, 1, 0, 1, 0],
            &[0x30, 8, 2, 2, 0, 0x80, 2, 3, 1, 0],
            &[0x30, 9, 2, 2, 0, 0x80, 2, 3, 0, 0, 1],
            &[0x10, 0],
            &[0x31, 0],
        ] {
            assert!(decode_sequence_fields(invalid, &fields).is_err(), "accepted {invalid:?}");
        }
        assert!(encode_sequence_fields(&fields, &[Some(&modulus), None]).is_err());
        assert!(encode_sequence_fields(&fields, &[Some(&modulus), Some(&[2, 1, 0, 0])]).is_err());
    }

    #[test]
    fn sequence_distinguishes_optional_absence_from_present_empty_null() {
        // AlgorithmIdentifier has an OID and an optional parameter value; this
        // selected schema admits a present NULL parameter without erasing it.
        let fields = [
            SequenceField { tag: OID_TAG, presence: SequencePresence::Required, validate: oid_component },
            SequenceField { tag: NULL_TAG, presence: SequencePresence::Optional, validate: null_component },
        ];
        let oid = [6, 1, 42];
        let null = [5, 0];
        let absent = encode_sequence_fields(&fields, &[Some(&oid), None]).unwrap();
        let present = encode_sequence_fields(&fields, &[Some(&oid), Some(&null)]).unwrap();
        assert_eq!(absent, [0x30, 3, 6, 1, 42]);
        assert_eq!(present, [0x30, 5, 6, 1, 42, 5, 0]);
        assert!(decode_sequence_fields(&absent, &fields).unwrap()[1].is_none());
        assert_eq!(decode_sequence_fields(&present, &fields).unwrap()[1].unwrap().full, null);
        assert!(decode_sequence_fields(&[0x30, 7, 6, 1, 42, 5, 0, 5, 0], &fields).is_err());
        assert!(decode_sequence_fields(&[0x30, 5, 5, 0, 6, 1, 42], &fields).is_err());
        assert!(encode_sequence_fields(&fields, &[Some(&oid), Some(&[5, 1, 0])]).is_err());
    }

    #[test]
    fn sequence_omits_selected_pss_salt_default_and_rejects_explicit_default() {
        // RFC 8017 A.2.3: saltLength [2] INTEGER DEFAULT 20.
        let salt = [0xa2, 3, 2, 1, 20];
        let fields = [SequenceField {
            tag: Tag { class: TagClass::ContextSpecific, constructed: true, number: 2 },
            presence: SequencePresence::Default(&salt), validate: explicit_integer_component,
        }];
        assert_eq!(encode_sequence_fields(&fields, &[Some(&salt)]).unwrap(), [0x30, 0]);
        assert_eq!(encode_sequence_fields(&fields, &[None]).unwrap(), [0x30, 0]);
        assert!(decode_sequence_fields(&[0x30, 0], &fields).unwrap()[0].is_none());
        assert!(decode_sequence_fields(&[0x30, 5, 0xa2, 3, 2, 1, 20], &fields).is_err());
        let nondefault = [0xa2, 3, 2, 1, 32];
        let encoded = encode_sequence_fields(&fields, &[Some(&nondefault)]).unwrap();
        assert_eq!(decode_sequence_fields(&encoded, &fields).unwrap()[0].unwrap().full, nondefault);
        for malformed in [
            &[0x30, 5, 0xa2, 3, 2, 2, 32][..],
            &[0x30, 5, 0xa2, 3, 2, 2, 0],
            &[0x30, 5, 0x82, 3, 2, 1, 32],
        ] {
            assert!(decode_sequence_fields(malformed, &fields).is_err());
        }
    }

    #[test]
    fn sequence_omits_all_rfc8017_pss_parameter_defaults() {
        // RFC 8017 A.2.3 uses four distinct explicit context tags. Their
        // algorithm values are still subject to the selected consumer policy.
        let sha1 = [0x30, 9, 6, 5, 0x2b, 0x0e, 3, 2, 0x1a, 5, 0];
        let hash = encode(Tag { class: TagClass::ContextSpecific, constructed: true, number: 0 }, &sha1).unwrap();
        let mut mgf_content = vec![6, 9, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 1, 8];
        mgf_content.extend_from_slice(&sha1);
        let mgf_algorithm = encode(SEQUENCE_TAG, &mgf_content).unwrap();
        let mgf = encode(Tag { class: TagClass::ContextSpecific, constructed: true, number: 1 }, &mgf_algorithm).unwrap();
        let salt = [0xa2, 3, 2, 1, 20];
        let trailer = [0xa3, 3, 2, 1, 1];
        let fields = [
            SequenceField { tag: Tag { class: TagClass::ContextSpecific, constructed: true, number: 0 }, presence: SequencePresence::Default(&hash), validate: explicit_sequence_component },
            SequenceField { tag: Tag { class: TagClass::ContextSpecific, constructed: true, number: 1 }, presence: SequencePresence::Default(&mgf), validate: explicit_sequence_component },
            SequenceField { tag: Tag { class: TagClass::ContextSpecific, constructed: true, number: 2 }, presence: SequencePresence::Default(&salt), validate: explicit_integer_component },
            SequenceField { tag: Tag { class: TagClass::ContextSpecific, constructed: true, number: 3 }, presence: SequencePresence::Default(&trailer), validate: explicit_integer_component },
        ];
        assert_eq!(encode_sequence_fields(&fields, &[Some(&hash), Some(&mgf), Some(&salt), Some(&trailer)]).unwrap(), [0x30, 0]);
        assert_eq!(decode_sequence_fields(&[0x30, 0], &fields).unwrap().len(), 4);
        let nondefault_salt = [0xa2, 3, 2, 1, 32];
        let encoded = encode_sequence_fields(&fields, &[None, None, Some(&nondefault_salt), None]).unwrap();
        assert_eq!(encoded, [0x30, 5, 0xa2, 3, 2, 1, 32]);
        let decoded = decode_sequence_fields(&encoded, &fields).unwrap();
        assert!(decoded[0].is_none() && decoded[1].is_none() && decoded[3].is_none());
        assert_eq!(decoded[2].unwrap().full, nondefault_salt);
        for default in [&hash[..], &mgf, &salt, &trailer] {
            let mut frame = vec![0x30, default.len() as u8];
            frame.extend_from_slice(default);
            assert!(decode_sequence_fields(&frame, &fields).is_err());
        }
        assert!(decode_sequence_fields(&[0x30, 10, 0xa2, 3, 2, 1, 32, 0xa2, 3, 2, 1, 33], &fields).is_err());
        assert!(decode_sequence_fields(&[0x30, 10, 0xa3, 3, 2, 1, 2, 0xa2, 3, 2, 1, 32], &fields).is_err());
    }

    #[test]
    fn sequence_rejects_ambiguous_schema_and_excess_fields() {
        let optional = SequenceField { tag: INTEGER_TAG, presence: SequencePresence::Optional, validate: integer_component };
        let required = SequenceField { tag: INTEGER_TAG, presence: SequencePresence::Required, validate: integer_component };
        assert!(decode_sequence_fields(&[0x30, 0], &[optional, required]).is_err());
        assert!(encode_sequence_fields(&[optional, required], &[None, Some(&[2, 1, 1])]).is_err());
        assert!(decode_sequence_fields(&[0x30, 0], &vec![required; MAX_SEQUENCE_FIELDS + 1]).is_err());
    }

    fn other_prime_info(value: Tlv<'_>) -> Result<(), String> {
        let field = SequenceField {
            tag: INTEGER_TAG, presence: SequencePresence::Required, validate: integer_component,
        };
        decode_sequence_fields(value.full, &[field; 3]).map(|_| ())
    }

    #[test]
    fn sequence_of_keeps_selected_other_prime_info_order_and_empty_grammar() {
        // RFC 8017 A.1.2: OtherPrimeInfos is a SEQUENCE OF three-INTEGER
        // OtherPrimeInfo values. Its SIZE(1..MAX) is a separate key rule.
        let first = [0x30, 9, 2, 1, 7, 2, 1, 3, 2, 1, 4];
        let second = [0x30, 9, 2, 1, 11, 2, 1, 5, 2, 1, 6];
        assert_eq!(encode_sequence_of(SEQUENCE_TAG, other_prime_info, &[]).unwrap(), [0x30, 0]);
        assert!(decode_sequence_of(&[0x30, 0], SEQUENCE_TAG, other_prime_info).unwrap().is_empty());
        let encoded = encode_sequence_of(SEQUENCE_TAG, other_prime_info, &[&second, &first]).unwrap();
        let decoded = decode_sequence_of(&encoded, SEQUENCE_TAG, other_prime_info).unwrap();
        assert_eq!(decoded.len(), 2);
        assert_eq!(decoded[0].full, second);
        assert_eq!(decoded[1].full, first);
        assert_eq!(encode_sequence_of(SEQUENCE_TAG, other_prime_info, &[decoded[0].full, decoded[1].full]).unwrap(), encoded);
        assert_ne!(encoded, encode_sequence_of(SEQUENCE_TAG, other_prime_info, &[&first, &second]).unwrap());
        // The selected key consumer applies its nonempty constraint after the
        // generic DER grammar has decoded the value.
        assert!(decode_sequence_of(&[0x30, 0], SEQUENCE_TAG, other_prime_info).unwrap().is_empty());
    }

    #[test]
    fn sequence_of_rejects_wrong_type_truncation_and_invalid_members() {
        let valid = [0x30, 9, 2, 1, 7, 2, 1, 3, 2, 1, 4];
        assert!(encode_sequence_of(SEQUENCE_TAG, other_prime_info, &[&valid, &[2, 1, 1]]).is_err());
        assert!(encode_sequence_of(SEQUENCE_TAG, other_prime_info, &[&valid, &[0x30, 3, 2, 1, 1]]).is_err());
        for invalid in [
            &[0x10, 0][..], &[0x31, 0], &[0x30, 3, 2, 1, 1],
            &[0x30, 4, 0x30, 3, 2, 1],
            &[0x30, 8, 0x30, 6, 2, 1, 7, 2, 1, 3],
            &[0x30, 0, 0],
        ] {
            assert!(decode_sequence_of(invalid, SEQUENCE_TAG, other_prime_info).is_err(), "accepted {invalid:?}");
        }
        let mut wrong = vec![2, 1, 1];
        wrong.extend_from_slice(&valid);
        let wrong_outer = encode(SEQUENCE_TAG, &wrong).unwrap();
        assert!(decode_sequence_of(&wrong_outer, SEQUENCE_TAG, other_prime_info).is_err());
    }

    #[test]
    fn sequence_of_has_finite_member_and_storage_bounds() {
        let item = [2, 1, 1];
        let too_many = vec![&item[..]; MAX_SEQUENCE_OF_ELEMENTS + 1];
        assert!(encode_sequence_of(INTEGER_TAG, integer_component, &too_many).is_err());
        let encoded = encode(SEQUENCE_TAG, &item.repeat(MAX_SEQUENCE_OF_ELEMENTS + 1)).unwrap();
        assert!(decode_sequence_of(&encoded, INTEGER_TAG, integer_component).is_err());
        let large = encode_octet_string(&vec![7; MAX_VALUE_BYTES / 2]).unwrap();
        assert!(encode_sequence_of(OCTET_STRING_TAG,
            |value| octet_string_value(value).map(|_| ()), &[&large, &large]).is_err());
    }

    fn ec_public_bits(value: Tlv<'_>) -> Result<(), String> {
        bit_string_value(value).map(|_| ())
    }

    fn empty_pkcs8_attributes(value: Tlv<'_>) -> Result<(), String> {
        let set = Tag { class: TagClass::Universal, constructed: true, number: 17 };
        if value.tag != set || !value.value.is_empty() {
            return Err("Expected selected empty PKCS8 Attributes SET OF.".into());
        }
        Ok(())
    }

    #[test]
    fn tagged_explicit_ec_private_key_fields_keep_complete_base_values() {
        // RFC 5915's EXPLICIT TAGS module selects [0] namedCurve and [1]
        // publicKey; point validity belongs to the EC key consumer.
        let parameters = [6, 8, 0x2a, 0x86, 0x48, 0xce, 0x3d, 3, 1, 7];
        let context0 = Tag { class: TagClass::ContextSpecific, constructed: true, number: 0 };
        let tagged = encode_explicit(context0, OID_TAG, oid_component, &parameters).unwrap();
        assert_eq!(tagged, [0xa0, 10, 6, 8, 0x2a, 0x86, 0x48, 0xce, 0x3d, 3, 1, 7]);
        assert_eq!(decode_explicit(&tagged, context0, OID_TAG, oid_component).unwrap().full, parameters);

        let context1 = Tag { class: TagClass::ContextSpecific, constructed: true, number: 1 };
        let public = encode_bit_string(&[4, 0x11, 0x22], 0).unwrap();
        let tagged_public = encode_explicit(context1, BIT_STRING_TAG, ec_public_bits, &public).unwrap();
        assert_eq!(tagged_public, [0xa1, 6, 3, 4, 0, 4, 0x11, 0x22]);
        assert_eq!(decode_explicit(&tagged_public, context1, BIT_STRING_TAG, ec_public_bits).unwrap().full, public);

        let high = Tag { class: TagClass::ContextSpecific, constructed: true, number: 31 };
        let integer = [2, 1, 0];
        assert_eq!(encode_explicit(high, INTEGER_TAG, integer_component, &integer).unwrap(),
            [0xbf, 0x1f, 3, 2, 1, 0]);
        assert_eq!(decode_explicit(&[0xbf, 0x1f, 3, 2, 1, 0], high,
            INTEGER_TAG, integer_component).unwrap().full, integer);
    }

    #[test]
    fn tagged_implicit_pkcs8_attributes_replace_only_the_identifier() {
        // RFC 5208 uses IMPLICIT TAGS: [0] Attributes keeps the SET OF form.
        let set = Tag { class: TagClass::Universal, constructed: true, number: 17 };
        let context0 = Tag { class: TagClass::ContextSpecific, constructed: true, number: 0 };
        let empty = [0x31, 0];
        let tagged = encode_implicit(context0, set, empty_pkcs8_attributes, &empty).unwrap();
        assert_eq!(tagged, [0xa0, 0]);
        assert_eq!(decode_implicit(&tagged, context0, set, empty_pkcs8_attributes).unwrap(), empty);

        let primitive0 = Tag { class: TagClass::ContextSpecific, constructed: false, number: 0 };
        let integer = [2, 1, 0];
        assert_eq!(encode_implicit(primitive0, INTEGER_TAG, integer_component, &integer).unwrap(),
            [0x80, 1, 0]);
        assert_eq!(decode_implicit(&[0x80, 1, 0], primitive0, INTEGER_TAG, integer_component).unwrap(), integer);
    }

    #[test]
    fn tagged_values_reject_wrong_class_form_schema_and_extra_bytes() {
        let explicit = Tag { class: TagClass::ContextSpecific, constructed: true, number: 0 };
        let implicit = Tag { class: TagClass::ContextSpecific, constructed: false, number: 0 };
        let integer = [2, 1, 0];
        assert!(encode_explicit(implicit, INTEGER_TAG, integer_component, &integer).is_err());
        assert!(encode_explicit(INTEGER_TAG, INTEGER_TAG, integer_component, &integer).is_err());
        assert!(encode_explicit(explicit, OID_TAG, oid_component, &integer).is_err());
        assert!(encode_explicit(explicit, INTEGER_TAG, integer_component, &[2, 1, 0, 0]).is_err());
        for invalid in [
            &[0x80, 3, 2, 1, 0][..], // primitive tag cannot be EXPLICIT
            &[0xa1, 3, 2, 1, 0], // wrong tag number
            &[0xa0, 3, 6, 1, 0], // wrong base type
            &[0xa0, 4, 2, 1, 0, 0], // extra inner content
            &[0xa0, 4, 2, 2, 0, 0], // nonminimal INTEGER
            &[0xa0, 3, 2, 1, 0, 0], // trailing outer content
        ] {
            assert!(decode_explicit(invalid, explicit, INTEGER_TAG, integer_component).is_err(),
                "accepted {invalid:?}");
        }
        assert!(encode_implicit(explicit, INTEGER_TAG, integer_component, &integer).is_err());
        assert!(encode_implicit(implicit, INTEGER_TAG, integer_component, &[2, 1, 0, 0]).is_err());
        for invalid in [
            &[0xa0, 1, 0][..], // constructed wrapper is not an implicit INTEGER
            &[0x40, 1, 0], // wrong class
            &[0x81, 1, 0], // wrong tag number
            &[0x80, 2, 0, 1], // nonminimal restored INTEGER
            &[0x80, 1], // truncated
            &[0x80, 1, 0, 0], // trailing bytes
        ] {
            assert!(decode_implicit(invalid, implicit, INTEGER_TAG, integer_component).is_err(),
                "accepted {invalid:?}");
        }
        let huge = encode_octet_string(&vec![0; MAX_VALUE_BYTES]).unwrap();
        assert!(encode_explicit(explicit,
            Tag { class: TagClass::Universal, constructed: false, number: 4 },
            |value| octet_string_value(value).map(|_| ()), &huge).is_err());
    }

    #[test]
    fn set_of_sorts_complete_values_and_preserves_duplicates() {
        let zero = [2, 1, 0];
        let one = [2, 1, 1];
        let encoded = encode_set_of(INTEGER_TAG, integer_component, &[&one, &zero, &one]).unwrap();
        assert_eq!(encoded, [0x31, 9, 2, 1, 0, 2, 1, 1, 2, 1, 1]);
        let values = decode_set_of(&encoded, INTEGER_TAG, integer_component).unwrap();
        assert_eq!(values.iter().map(|value| value.full).collect::<Vec<_>>(),
            vec![&zero[..], &one[..], &one[..]]);
        assert_eq!(encode_set_of(INTEGER_TAG, integer_component, &[]).unwrap(), [0x31, 0]);
        assert!(decode_set_of(&[0x31, 0], INTEGER_TAG, integer_component).unwrap().is_empty());
    }

    #[test]
    fn set_of_comparison_padding_never_enters_encoding() {
        assert_eq!(set_of_order(&[1], &[1, 0]), Ordering::Equal);
        assert_eq!(set_of_order(&[1], &[1, 0, 1]), Ordering::Less);
        assert_eq!(set_of_order(&[1, 0, 1], &[1]), Ordering::Greater);
        let shorter = [4, 1, 0];
        let longer = [4, 2, 0, 1];
        let encoded = encode_set_of(OCTET_STRING_TAG,
            |value| octet_string_value(value).map(|_| ()), &[&longer, &shorter]).unwrap();
        assert_eq!(encoded, [0x31, 7, 4, 1, 0, 4, 2, 0, 1]);
        assert_eq!(decode_set_of(&encoded, OCTET_STRING_TAG,
            |value| octet_string_value(value).map(|_| ())).unwrap().len(), 2);
    }

    #[test]
    fn set_of_rejects_wrong_order_type_and_unbounded_members() {
        let zero = [2, 1, 0];
        let one = [2, 1, 1];
        assert!(encode_set_of(INTEGER_TAG, integer_component, &[&one, &[4, 1, 0]]).is_err());
        assert!(encode_set_of(INTEGER_TAG, integer_component, &[&[2, 2, 0, 0]]).is_err());
        for invalid in [
            &[0x31, 6, 2, 1, 1, 2, 1, 0][..], // descending complete encodings
            &[0x30, 3, 2, 1, 0], // SEQUENCE OF is a different grammar
            &[0x31, 3, 4, 1, 0], // wrong selected element type
            &[0x31, 4, 2, 2, 0, 0], // nonminimal INTEGER
            &[0x31, 3, 2, 1], // truncated child
            &[0x31, 0, 0], // trailing data
        ] {
            assert!(decode_set_of(invalid, INTEGER_TAG, integer_component).is_err(),
                "accepted {invalid:?}");
        }
        let too_many = vec![&zero[..]; MAX_SET_OF_ELEMENTS + 1];
        assert!(encode_set_of(INTEGER_TAG, integer_component, &too_many).is_err());
        let encoded = encode(SET_TAG, &zero.repeat(MAX_SET_OF_ELEMENTS + 1)).unwrap();
        assert!(decode_set_of(&encoded, INTEGER_TAG, integer_component).is_err());
        let large = encode_octet_string(&vec![7; MAX_VALUE_BYTES / 2]).unwrap();
        assert!(encode_set_of(OCTET_STRING_TAG,
            |value| octet_string_value(value).map(|_| ()), &[&large, &large]).is_err());
        assert_eq!(encode_set_of(INTEGER_TAG, integer_component, &[&one, &zero]).unwrap(),
            [0x31, 6, 2, 1, 0, 2, 1, 1]);
    }

    fn selected_attribute_values(value: Tlv<'_>) -> Result<(), String> {
        decode_set_of(value.full, INTEGER_TAG, integer_component).map(|_| ())
    }

    fn selected_attribute(value: Tlv<'_>) -> Result<(), String> {
        let fields = [
            SequenceField { tag: OID_TAG, presence: SequencePresence::Required, validate: oid_component },
            SequenceField { tag: SET_TAG, presence: SequencePresence::Required, validate: selected_attribute_values },
        ];
        decode_sequence_fields(value.full, &fields).map(|_| ())
    }

    fn selected_attributes(value: Tlv<'_>) -> Result<(), String> {
        decode_set_of(value.full, SEQUENCE_TAG, selected_attribute).map(|_| ())
    }

    #[test]
    fn set_of_composes_with_selected_implicit_attributes_without_schema_confusion() {
        // PKCS8's outer [0] replaces the Attributes SET OF tag. The Attribute
        // value SET OF remains a separate selected schema; this test uses one
        // illustrative INTEGER value type without admitting an attribute OID.
        let oid = [6, 2, 0x2a, 3];
        let values = encode_set_of(INTEGER_TAG, integer_component, &[&[2, 1, 1], &[2, 1, 0]]).unwrap();
        let fields = [
            SequenceField { tag: OID_TAG, presence: SequencePresence::Required, validate: oid_component },
            SequenceField { tag: SET_TAG, presence: SequencePresence::Required, validate: selected_attribute_values },
        ];
        let attribute = encode_sequence_fields(&fields, &[Some(&oid), Some(&values)]).unwrap();
        let attributes = encode_set_of(SEQUENCE_TAG, selected_attribute, &[&attribute]).unwrap();
        let context0 = Tag { class: TagClass::ContextSpecific, constructed: true, number: 0 };
        let tagged = encode_implicit(context0, SET_TAG, selected_attributes, &attributes).unwrap();
        assert_eq!(decode_implicit(&tagged, context0, SET_TAG, selected_attributes).unwrap(), attributes);
        assert_eq!(decode_set_of(&attributes, SEQUENCE_TAG, selected_attribute).unwrap().len(), 1);
        assert!(decode_set_of(&tagged, SEQUENCE_TAG, selected_attribute).is_err());
    }

    #[test]
    fn choice_uses_exact_selected_primitive_alternative_without_wrapper() {
        let alternatives = [
            ChoiceAlternative { tag: BOOLEAN_TAG, validate: |value| boolean_value(value).map(|_| ()) },
            ChoiceAlternative { tag: OCTET_STRING_TAG, validate: |value| octet_string_value(value).map(|_| ()) },
        ];
        for (index, value) in [(0, &[1, 1, 0xff][..]), (1, &[4, 2, 0x11, 0x22][..])] {
            let encoded = encode_choice(&alternatives, index, value).unwrap();
            assert_eq!(encoded, value);
            let (selected, decoded) = decode_choice(&encoded, &alternatives).unwrap();
            assert_eq!(selected, index);
            assert_eq!(decoded.full, value);
        }
        assert!(encode_choice(&alternatives, 0, &[4, 0]).is_err());
        assert!(encode_choice(&alternatives, 2, &[4, 0]).is_err());
    }

    #[test]
    fn choice_selected_constructed_and_high_tags_keep_exact_form() {
        let constructed = Tag { class: TagClass::ContextSpecific, constructed: true, number: 4 };
        let high = Tag { class: TagClass::Private, constructed: false, number: 128 };
        let alternatives = [
            ChoiceAlternative { tag: constructed, validate: |value| {
                if value.value == [2, 1, 1] { Ok(()) } else { Err("Wrong selected child".into()) }
            } },
            ChoiceAlternative { tag: high, validate: |value| {
                if value.value == [7] { Ok(()) } else { Err("Wrong selected value".into()) }
            } },
        ];
        for (index, value) in [(0, &[0xa4, 3, 2, 1, 1][..]), (1, &[0xdf, 0x81, 0, 1, 7][..])] {
            assert_eq!(encode_choice(&alternatives, index, value).unwrap(), value);
            assert_eq!(decode_choice(value, &alternatives).unwrap().0, index);
        }
        assert!(decode_choice(&[0x84, 3, 2, 1, 1], &alternatives).is_err());
        assert!(decode_choice(&[0xdf, 0x81, 0, 1, 8], &alternatives).is_err());
    }

    #[test]
    fn choice_explicit_wrapper_is_separate_selected_tagged_codec() {
        let context0 = Tag { class: TagClass::ContextSpecific, constructed: true, number: 0 };
        let alternatives = [ChoiceAlternative { tag: INTEGER_TAG, validate: integer_component }];
        let selected = encode_choice(&alternatives, 0, &[2, 1, 9]).unwrap();
        let wrapped = encode_explicit(context0, INTEGER_TAG, integer_component, &selected).unwrap();
        assert_eq!(wrapped, [0xa0, 3, 2, 1, 9]);
        let inner = decode_explicit(&wrapped, context0, INTEGER_TAG, integer_component).unwrap();
        assert_eq!(decode_choice(inner.full, &alternatives).unwrap().0, 0);
        assert!(decode_choice(&wrapped, &alternatives).is_err());
        assert!(decode_explicit(&[0xa0, 4, 2, 1, 9, 0], context0, INTEGER_TAG, integer_component).is_err());
    }

    #[test]
    fn choice_refuses_ambiguous_or_unbounded_schema_and_noncanonical_values() {
        let integer = ChoiceAlternative { tag: INTEGER_TAG, validate: integer_component };
        assert!(decode_choice(&[2, 1, 1], &[]).is_err());
        assert!(decode_choice(&[2, 1, 1], &[integer, integer]).is_err());
        assert!(encode_choice(&[integer, integer], 0, &[2, 1, 1]).is_err());
        assert!(decode_choice(&[2, 1, 1], &vec![integer; MAX_CHOICE_ALTERNATIVES + 1]).is_err());
        for invalid in [
            &[2, 2, 0, 1][..], // nonminimal selected INTEGER
            &[2, 1][..], // truncated selected value
            &[2, 1, 1, 0][..], // trailing data outside the selected value
            &[0x22, 1, 1][..], // wrong constructed form
            &[6, 1, 1][..], // open OID is not an admitted alternative
        ] {
            assert!(decode_choice(invalid, &[integer]).is_err(), "accepted {invalid:?}");
            assert!(encode_choice(&[integer], 0, invalid).is_err(), "encoded {invalid:?}");
        }
    }

    fn selected_open_octets_abc(value: Tlv<'_>) -> Result<(), String> {
        if octet_string_value(value)? == b"abc" { Ok(()) }
        else { Err("Wrong selected octet value.".into()) }
    }

    fn selected_open_octets_xyz(value: Tlv<'_>) -> Result<(), String> {
        if octet_string_value(value)? == b"xyz" { Ok(()) }
        else { Err("Wrong selected octet value.".into()) }
    }

    fn selected_open_private(value: Tlv<'_>) -> Result<(), String> {
        if value.value == b"cat" { Ok(()) }
        else { Err("Wrong selected private value.".into()) }
    }

    #[test]
    fn open_value_preserves_complete_selected_integer_oid_and_high_tag_encoding() {
        let integer = OpenValueSchema { tag: INTEGER_TAG, validate: integer_component };
        let signed = encode_integer_i128(-129).unwrap();
        assert_eq!(encode_open_value(integer, &signed).unwrap(), signed);
        assert_eq!(decode_open_value(&signed, integer).unwrap().full, signed);

        let oid = OpenValueSchema { tag: OID_TAG, validate: oid_component };
        let named = [0x06, 0x03, 0x2a, 0x03, 0x04];
        assert_eq!(encode_open_value(oid, &named).unwrap(), named);
        assert_eq!(decode_open_value(&named, oid).unwrap().full, named);

        let sequence = OpenValueSchema { tag: SEQUENCE_TAG, validate: other_prime_info };
        let prime_info = [0x30, 0x09, 0x02, 0x01, 0x03, 0x02, 0x01, 0x05,
                          0x02, 0x01, 0x07];
        assert_eq!(encode_open_value(sequence, &prime_info).unwrap(), prime_info);
        assert_eq!(decode_open_value(&prime_info, sequence).unwrap().full, prime_info);
        assert!(decode_open_value(&prime_info[..prime_info.len() - 1], sequence).is_err());

        let private = OpenValueSchema {
            tag: Tag { class: TagClass::Private, constructed: false, number: 129 },
            validate: selected_open_private,
        };
        let high_tag = [0xdf, 0x81, 0x01, 0x03, b'c', b'a', b't'];
        assert_eq!(encode_open_value(private, &high_tag).unwrap(), high_tag);
        assert_eq!(decode_open_value(&high_tag, private).unwrap().full, high_tag);
    }

    #[test]
    fn open_value_governing_schema_distinguishes_values_with_the_same_tag() {
        let abc = OpenValueSchema { tag: OCTET_STRING_TAG, validate: selected_open_octets_abc };
        let xyz = OpenValueSchema { tag: OCTET_STRING_TAG, validate: selected_open_octets_xyz };
        let a = [0x04, 0x03, b'a', b'b', b'c'];
        let x = [0x04, 0x03, b'x', b'y', b'z'];
        assert_eq!(decode_open_value(&a, abc).unwrap().full, a);
        assert_eq!(encode_open_value(xyz, &x).unwrap(), x);
        assert!(decode_open_value(&a, xyz).is_err());
        assert!(encode_open_value(abc, &x).is_err());
    }

    #[test]
    fn open_value_refuses_wrong_type_form_noncanonical_truncation_and_trailing_data() {
        let integer = OpenValueSchema { tag: INTEGER_TAG, validate: integer_component };
        for bad in [
            &[0x06, 0x01, 0x2a][..],
            &[0x22, 0x01, 0x01],
            &[0x02, 0x02, 0x00, 0x01],
            &[0x02, 0x81, 0x01, 0x01],
            &[0x02, 0x02, 0x01],
            &[0x02, 0x01, 0x01, 0x00],
        ] {
            assert!(decode_open_value(bad, integer).is_err(), "{bad:?}");
            assert!(encode_open_value(integer, bad).is_err(), "{bad:?}");
        }
        let eoc = OpenValueSchema {
            tag: Tag { class: TagClass::Universal, constructed: false, number: 0 },
            validate: integer_component,
        };
        assert!(decode_open_value(&[0x00, 0x00], eoc).is_err());
    }

    #[test]
    fn open_value_enforces_shared_finite_value_limit() {
        let octets = OpenValueSchema { tag: OCTET_STRING_TAG, validate: selected_open_octets_abc };
        let too_large = encode(OCTET_STRING_TAG, &vec![0; MAX_VALUE_BYTES + 1]);
        assert!(too_large.is_err());
        let mut frame = vec![0x04, 0x83, 0x10, 0x00, 0x01];
        frame.resize(frame.len() + MAX_VALUE_BYTES + 1, 0);
        assert!(decode_open_value(&frame, octets).is_err());
    }

    fn one_set_octet(value: Tlv<'_>) -> Result<(), String> {
        if value.value.len() == 1 { Ok(()) }
        else { Err("Wrong selected SET component length.".into()) }
    }

    #[test]
    fn set_components_sort_actual_class_and_numeric_high_tags() {
        let private = Tag { class: TagClass::Private, constructed: false, number: 1 };
        let context128 = Tag { class: TagClass::ContextSpecific, constructed: false, number: 128 };
        let context30 = Tag { class: TagClass::ContextSpecific, constructed: false, number: 30 };
        let application = Tag { class: TagClass::Application, constructed: false, number: 3 };
        let p = encode(private, &[1]).unwrap();
        let c128 = encode(context128, &[2]).unwrap();
        let c30 = encode(context30, &[3]).unwrap();
        let a = encode(application, &[4]).unwrap();
        let n = encode_null().unwrap();
        let i = encode_integer_i128(7).unwrap();
        let tags = [
            [ChoiceAlternative { tag: private, validate: one_set_octet }],
            [ChoiceAlternative { tag: context128, validate: one_set_octet }],
            [ChoiceAlternative { tag: context30, validate: one_set_octet }],
            [ChoiceAlternative { tag: application, validate: one_set_octet }],
            [ChoiceAlternative { tag: NULL_TAG, validate: null_component }],
            [ChoiceAlternative { tag: INTEGER_TAG, validate: integer_component }],
        ];
        let fields: Vec<_> = tags.iter().map(|alternatives| SetComponent {
            alternatives, presence: SequencePresence::Required,
        }).collect();
        let encoded = encode_set_components(&fields,
            &[Some(&p), Some(&c128), Some(&c30), Some(&a), Some(&n), Some(&i)]).unwrap();
        let mut ordered = Vec::new();
        for value in [&i, &n, &a, &c30, &c128, &p] {
            ordered.extend_from_slice(value);
        }
        assert_eq!(encoded, encode(SET_TAG, &ordered).unwrap());
        let decoded = decode_set_components(&encoded, &fields).unwrap();
        for (value, expected) in decoded.iter().zip([&p, &c128, &c30, &a, &n, &i]) {
            assert_eq!(value.unwrap().full, expected);
        }
        let mut misordered = Vec::new();
        misordered.extend_from_slice(&n);
        misordered.extend_from_slice(&i);
        misordered.extend_from_slice(&ordered[n.len() + i.len()..]);
        assert!(decode_set_components(&encode(SET_TAG, &misordered).unwrap(), &fields).is_err());
    }

    #[test]
    fn set_uses_chosen_choice_tag_and_preserves_explicit_implicit_forms() {
        let context1 = Tag { class: TagClass::ContextSpecific, constructed: false, number: 1 };
        let context2 = Tag { class: TagClass::ContextSpecific, constructed: true, number: 2 };
        let context3 = Tag { class: TagClass::ContextSpecific, constructed: true, number: 3 };
        let choice = [
            ChoiceAlternative { tag: context1, validate: one_set_octet },
            ChoiceAlternative { tag: context3, validate: explicit_integer_component },
        ];
        let other = [ChoiceAlternative { tag: context2, validate: explicit_integer_component }];
        let fields = [
            SetComponent { alternatives: &choice, presence: SequencePresence::Required },
            SetComponent { alternatives: &other, presence: SequencePresence::Required },
        ];
        let integer = encode_integer_i128(9).unwrap();
        let low = encode(context1, &[9]).unwrap();
        let middle = encode_explicit(context2, INTEGER_TAG, integer_component, &integer).unwrap();
        let high = encode_explicit(context3, INTEGER_TAG, integer_component, &integer).unwrap();
        let selected_high = encode_set_components(&fields, &[Some(&high), Some(&middle)]).unwrap();
        let mut high_order = middle.clone();
        high_order.extend_from_slice(&high);
        assert_eq!(selected_high, encode(SET_TAG, &high_order).unwrap());
        assert_eq!(decode_set_components(&selected_high, &fields).unwrap()[0].unwrap().tag, context3);
        let selected_low = encode_set_components(&fields, &[Some(&low), Some(&middle)]).unwrap();
        let mut low_order = low.clone();
        low_order.extend_from_slice(&middle);
        assert_eq!(selected_low, encode(SET_TAG, &low_order).unwrap());
        assert!(decode_set_components(&encode(SET_TAG, &high).unwrap(), &fields).is_err());
    }

    #[test]
    fn set_required_optional_and_default_components_keep_schema_meaning() {
        let integer = [ChoiceAlternative { tag: INTEGER_TAG, validate: integer_component }];
        let oid = [ChoiceAlternative { tag: OID_TAG, validate: oid_component }];
        let null = [ChoiceAlternative { tag: NULL_TAG, validate: null_component }];
        let default = encode_null().unwrap();
        let fields = [
            SetComponent { alternatives: &integer, presence: SequencePresence::Required },
            SetComponent { alternatives: &oid, presence: SequencePresence::Optional },
            SetComponent { alternatives: &null, presence: SequencePresence::Default(&default) },
        ];
        let required = encode_integer_i128(3).unwrap();
        let encoded = encode_set_components(&fields, &[Some(&required), None, Some(&default)]).unwrap();
        assert_eq!(encoded, encode(SET_TAG, &required).unwrap());
        let decoded = decode_set_components(&encoded, &fields).unwrap();
        assert_eq!(decoded[0].unwrap().full, required);
        assert!(decoded[1].is_none() && decoded[2].is_none());
        assert!(encode_set_components(&fields, &[None, None, None]).is_err());
        let mut explicit_default = required.clone();
        explicit_default.extend_from_slice(&default);
        assert!(decode_set_components(&encode(SET_TAG, &explicit_default).unwrap(), &fields).is_err());
        let named = [0x06, 0x03, 0x2a, 0x03, 0x04];
        let present = encode_set_components(&fields, &[Some(&required), Some(&named), None]).unwrap();
        assert_eq!(decode_set_components(&present, &fields).unwrap()[1].unwrap().full, named);
    }

    #[test]
    fn set_refuses_duplicate_unknown_malformed_and_ambiguous_components() {
        let integer = [ChoiceAlternative { tag: INTEGER_TAG, validate: integer_component }];
        let fields = [SetComponent { alternatives: &integer, presence: SequencePresence::Required }];
        let child = encode_integer_i128(1).unwrap();
        let mut duplicate = child.clone();
        duplicate.extend_from_slice(&child);
        let set_of = encode_set_of(INTEGER_TAG, integer_component, &[&child, &child]).unwrap();
        assert_eq!(set_of, encode(SET_TAG, &duplicate).unwrap());
        assert!(decode_set_components(&set_of, &fields).is_err());
        assert!(decode_set_components(&encode(SET_TAG, &[0x05, 0x00]).unwrap(), &fields).is_err());
        assert!(decode_set_components(&[0x31, 0x03, 0x02, 0x02, 0x00], &fields).is_err());
        assert!(encode_set_components(&fields, &[Some(&[0x02, 0x02, 0x00, 0x01])]).is_err());
        let bad_form = Tag { class: TagClass::Universal, constructed: true, number: 2 };
        let same_rank = [ChoiceAlternative { tag: bad_form, validate: one_set_octet }];
        let ambiguous = [fields[0], SetComponent {
            alternatives: &same_rank, presence: SequencePresence::Optional,
        }];
        assert!(encode_set_components(&ambiguous, &[Some(&child), None]).is_err());
        assert!(decode_set_components(&encode(SET_TAG, &child).unwrap(), &ambiguous).is_err());
        assert!(encode_set_components(&vec![fields[0]; MAX_SET_COMPONENTS + 1], &[]).is_err());
    }

    #[test]
    fn enumerated_round_trips_selected_signed_associations() {
        let associated: [&[u8]; 6] = [
            &[0], &[1], &[0x7f], &[0, 0x80], &[0xff], &[0x80],
        ];
        for (index, expected) in [
            &[10, 1, 0][..], &[10, 1, 1], &[10, 1, 0x7f],
            &[10, 2, 0, 0x80], &[10, 1, 0xff], &[10, 1, 0x80],
        ].iter().enumerate() {
            let encoded = encode_enumerated(&associated, index).unwrap();
            assert_eq!(encoded, *expected);
            let (decoded, value) = decode_enumerated(&encoded, &associated).unwrap();
            assert_eq!(decoded, index);
            assert_eq!(value, associated[index]);
        }
    }

    #[test]
    fn enumerated_tag_and_value_are_distinct_from_integer_and_open_values() {
        let associated: [&[u8]; 2] = [&[0], &[0xff]];
        assert_eq!(encode_enumerated(&associated, 1).unwrap(), [10, 1, 0xff]);
        assert_eq!(encode_integer(&[0xff]).unwrap(), [2, 1, 0xff]);
        for invalid in [
            &[2, 1, 0][..], // INTEGER has the same signed contents but a different type
            &[10, 1, 1], // canonical integer without a declared assignment
            &[0x2a, 1, 0], // constructed ENUMERATED
            &[0x8a, 1, 0], // context-specific tag is a separate schema
            &[10, 1, 0, 0], // trailing bytes
        ] {
            assert!(decode_enumerated(invalid, &associated).is_err(), "accepted {invalid:?}");
        }
        assert!(encode_enumerated(&associated, 2).is_err());
    }

    #[test]
    fn enumerated_refuses_nonminimal_truncated_and_empty_values() {
        let associated: [&[u8]; 2] = [&[0], &[0x80]];
        for invalid in [
            &[10, 0][..], &[10, 2, 0, 0], &[10, 2, 0xff, 0xff],
            &[10, 0x81, 1, 0], &[10, 2, 0], &[10, 1],
        ] {
            assert!(decode_enumerated(invalid, &associated).is_err(), "accepted {invalid:?}");
        }
        assert!(encode_enumerated(&[&[]], 0).is_err());
        assert!(encode_enumerated(&[&[0, 0]], 0).is_err());
    }

    #[test]
    fn enumerated_schema_requires_unique_bounded_canonical_associations() {
        assert!(decode_enumerated(&[10, 1, 0], &[]).is_err());
        assert!(decode_enumerated(&[10, 1, 0], &[&[0], &[0]]).is_err());
        assert!(encode_enumerated(&vec![&[0][..]; MAX_ENUMERATED_ASSOCIATIONS + 1], 0).is_err());
        assert!(encode_enumerated(&[&vec![0x7f; MAX_ENUMERATED_BYTES + 1]], 0).is_err());
        let associated = [&[0][..], &[0xff][..]];
        assert_eq!(decode_enumerated(&[10, 1, 0xff], &associated).unwrap().0, 1);
    }

    fn instance_zero(value: Tlv<'_>) -> Result<(), String> {
        let bytes = integer_value(value)?;
        if bytes == [0] { Ok(()) } else { Err("Selected object requires zero.".into()) }
    }

    fn instance_one(value: Tlv<'_>) -> Result<(), String> {
        let bytes = integer_value(value)?;
        if bytes == [1] { Ok(()) } else { Err("Selected object requires one.".into()) }
    }

    #[test]
    fn instance_of_preserves_exact_universal_eight_and_selected_type() {
        let zero_id = [6, 2, 0x2a, 3];
        let one_id = [6, 2, 0x2a, 4];
        let objects = [
            InstanceBinding { oid_der: &zero_id, value_schema: OpenValueSchema { tag: INTEGER_TAG, validate: instance_zero } },
            InstanceBinding { oid_der: &one_id, value_schema: OpenValueSchema { tag: INTEGER_TAG, validate: instance_one } },
        ];
        let schema = InstanceOfSchema { bindings: &objects, constrained: true, extensible: false };
        let encoded = encode_instance_of(&zero_id, &[2, 1, 0], &schema).unwrap();
        assert_eq!(encoded, [0x28, 9, 6, 2, 0x2a, 3, 0xa0, 3, 2, 1, 0]);
        let (oid, value) = decode_instance_of(&encoded, &schema).unwrap();
        assert_eq!(oid, zero_id);
        assert_eq!(value.full, [2, 1, 0]);
        assert!(encode_instance_of(&zero_id, &[2, 1, 1], &schema).is_err());
        let wrong_row = [0x28, 9, 6, 2, 0x2a, 4, 0xa0, 3, 2, 1, 0];
        assert!(decode_instance_of(&wrong_row, &schema).is_err());
    }

    #[test]
    fn instance_of_rejects_bad_envelopes_and_distinguishes_unresolved_binding() {
        let oid = [6, 2, 0x2a, 3];
        let objects = [InstanceBinding { oid_der: &oid,
            value_schema: OpenValueSchema { tag: INTEGER_TAG, validate: instance_zero } }];
        let schema = InstanceOfSchema { bindings: &objects, constrained: true, extensible: false };
        for bad in [
            &[0x30, 9, 6, 2, 0x2a, 3, 0xa0, 3, 2, 1, 0][..],
            &[0x28, 9, 6, 2, 0x2a, 3, 0x80, 3, 2, 1, 0],
            &[0x28, 8, 6, 2, 0x2a, 3, 0xa0, 2, 2, 1],
            &[0x28, 10, 6, 2, 0x2a, 3, 0xa0, 4, 2, 1, 0, 0],
            &[0x28, 9, 6, 2, 0x2a, 3, 0xa0, 3, 2, 1, 0, 0],
        ] {
            assert!(matches!(decode_instance_of(bad, &schema), Err(InstanceOfError::Malformed(_))), "{bad:?}");
        }
        let unknown = [0x28, 9, 6, 2, 0x2a, 4, 0xa0, 3, 2, 1, 0];
        assert_eq!(decode_instance_of(&unknown, &schema).unwrap_err(), InstanceOfError::Constraint);
        let extension = InstanceOfSchema { bindings: &objects, constrained: true, extensible: true };
        assert_eq!(decode_instance_of(&unknown, &extension).unwrap_err(), InstanceOfError::UnresolvedBinding);
        assert_eq!(encode_instance_of(&[6, 2, 0x2a, 4], &[2, 1, 0], &extension).unwrap_err(), InstanceOfError::UnresolvedBinding);
        let duplicate = InstanceOfSchema { bindings: &[objects[0], objects[0]], constrained: true, extensible: false };
        assert!(matches!(decode_instance_of(&unknown, &duplicate), Err(InstanceOfError::InvalidDescriptor(_))));
    }

    #[test]
    fn instance_of_applies_every_table_to_the_same_actual_value() {
        let oid = [6, 2, 0x2a, 3];
        let actual = InstanceBinding { oid_der: &oid,
            value_schema: OpenValueSchema { tag: INTEGER_TAG, validate: instance_zero } };
        let general = InstanceBinding { oid_der: &oid,
            value_schema: OpenValueSchema { tag: INTEGER_TAG, validate: integer_component } };
        let zero = [actual];
        let any_integer = [general];
        let tables = [
            InstanceOfSchema { bindings: &zero, constrained: true, extensible: false },
            InstanceOfSchema { bindings: &any_integer, constrained: true, extensible: false },
        ];
        let encoded = encode_instance_of_with_constraints(&oid, &[2, 1, 0], &actual, &tables).unwrap();
        assert_eq!(encoded, [0x28, 9, 6, 2, 0x2a, 3, 0xa0, 3, 2, 1, 0]);
        let (read_oid, value) = decode_instance_of_with_constraints(&encoded, &actual, &tables).unwrap();
        assert_eq!(read_oid, oid);
        assert_eq!(value.full, [2, 1, 0]);

        let requires_one = [InstanceBinding { oid_der: &oid,
            value_schema: OpenValueSchema { tag: INTEGER_TAG, validate: instance_one } }];
        let conflicting_value = [tables[0].bindings, &requires_one[..]];
        let all = conflicting_value.map(|bindings|
            InstanceOfSchema { bindings, constrained: true, extensible: false });
        assert_eq!(encode_instance_of_with_constraints(&oid, &[2, 1, 0], &actual, &all).unwrap_err(),
                   InstanceOfError::Constraint);
        assert_eq!(decode_instance_of_with_constraints(&encoded, &actual, &all).unwrap_err(),
                   InstanceOfError::Constraint);
    }

    #[test]
    fn instance_of_table_extension_and_descriptor_conflicts_stay_distinct() {
        let oid = [6, 2, 0x2a, 3];
        let other_oid = [6, 2, 0x2a, 4];
        let actual = InstanceBinding { oid_der: &oid,
            value_schema: OpenValueSchema { tag: INTEGER_TAG, validate: instance_zero } };
        let other = [InstanceBinding { oid_der: &other_oid,
            value_schema: OpenValueSchema { tag: INTEGER_TAG, validate: instance_zero } }];
        let absent = [InstanceOfSchema { bindings: &other, constrained: true, extensible: false }];
        assert_eq!(encode_instance_of_with_constraints(&oid, &[2, 1, 0], &actual, &absent).unwrap_err(),
                   InstanceOfError::Constraint);
        let extension = [InstanceOfSchema { bindings: &other, constrained: true, extensible: true }];
        let encoded = encode_instance_of_with_constraints(&oid, &[2, 1, 0], &actual, &extension).unwrap();
        assert_eq!(decode_instance_of_with_constraints(&encoded, &actual, &extension).unwrap().1.full,
                   [2, 1, 0]);

        let wrong_type = [InstanceBinding { oid_der: &oid,
            value_schema: OpenValueSchema { tag: OCTET_STRING_TAG, validate: selected_open_octets_abc } }];
        let conflicting = [InstanceOfSchema { bindings: &wrong_type, constrained: true, extensible: false }];
        assert!(matches!(decode_instance_of_with_constraints(&encoded, &actual, &conflicting),
                         Err(InstanceOfError::InvalidDescriptor(_))));
        let unstated = [InstanceOfSchema { bindings: &other, constrained: false, extensible: false }];
        assert!(matches!(decode_instance_of_with_constraints(&encoded, &actual, &unstated),
                         Err(InstanceOfError::InvalidDescriptor(_))));
        let too_many: Vec<_> = (0..=MAX_INSTANCE_CONSTRAINT_SETS).map(|_|
            InstanceOfSchema { bindings: &other[..], constrained: true, extensible: true }).collect();
        assert!(matches!(decode_instance_of_with_constraints(&encoded, &actual, &too_many),
                         Err(InstanceOfError::InvalidDescriptor(_))));
    }

    fn embedded_selected_payload(bytes: &[u8]) -> Result<(), String> {
        if bytes == [0xaa, 0xbb] { Ok(()) } else { Err("Selected syntax rejects payload.".into()) }
    }

    #[test]
    fn embedded_pdv_keeps_six_identification_modes_and_non_der_payload() {
        let abstract_oid = vec![vec![1], vec![2], vec![3]];
        let transfer_oid = vec![vec![1], vec![2], vec![4]];
        let modes = [
            EmbeddedIdentification::Syntaxes { abstract_oid: abstract_oid.clone(), transfer_oid: transfer_oid.clone() },
            EmbeddedIdentification::Syntax(abstract_oid.clone()),
            EmbeddedIdentification::PresentationContextId(vec![7]),
            EmbeddedIdentification::ContextNegotiation { context_id: vec![7], transfer_oid: transfer_oid.clone() },
            EmbeddedIdentification::TransferSyntax(transfer_oid),
            EmbeddedIdentification::Fixed,
        ];
        let expected_identifiers = [0xa0, 0x81, 0x82, 0xa3, 0x84, 0x85];
        for (index, mode) in modes.iter().enumerate() {
            let bindings = [EmbeddedPdvBinding {
                identification: mode.clone(), type_identity: "selected abstract type",
                transfer_identity: "selected transfer syntax", validate_payload: embedded_selected_payload,
                handles_invalid_encodings: Some(false), application_handler: false,
            }];
            let ids: [&[u8]; 1] = [&[7]];
            let schema = EmbeddedPdvSchema { bindings: &bindings, osi: Some(EmbeddedOsiContext {
                negotiating: index == 3, defined: &ids, proposed: &ids,
            }) };
            let encoded = encode_embedded_pdv(mode, &[0xaa, 0xbb], &schema).unwrap();
            assert_eq!(encoded[0], 0x2b);
            let outer = decode_exact(&encoded).unwrap();
            let wrapper = decode_prefix(outer.value).unwrap();
            assert_eq!(wrapper.tag, EMBEDDED_IDENTIFICATION_TAG);
            assert_eq!(wrapper.value[0], expected_identifiers[index]);
            assert_eq!(&outer.value[wrapper.full.len()..], &[0x82, 2, 0xaa, 0xbb]);
            let decoded = decode_embedded_pdv(&encoded, &schema).unwrap();
            assert_eq!(decoded.identification, *mode);
            assert_eq!(decoded.data_value, &[0xaa, 0xbb]);
            assert_eq!(decoded.payload_status, EmbeddedPayloadStatus::Valid);
        }
        assert_eq!(encode_embedded_identification(&EmbeddedIdentification::Fixed).unwrap(), [0x85, 0]);
    }

    #[test]
    fn embedded_pdv_refuses_descriptor_wrong_order_and_extra_fields() {
        let bindings = [EmbeddedPdvBinding {
            identification: EmbeddedIdentification::Fixed, type_identity: "fixed type",
            transfer_identity: "fixed syntax", validate_payload: embedded_selected_payload,
            handles_invalid_encodings: Some(false), application_handler: false,
        }];
        let schema = EmbeddedPdvSchema { bindings: &bindings, osi: None };
        let good = [0x2b, 8, 0xa0, 2, 0x85, 0, 0x82, 2, 0xaa, 0xbb];
        assert_eq!(decode_embedded_pdv(&good, &schema).unwrap().data_value, &[0xaa, 0xbb]);
        for bad in [
            &[0x30, 8, 0xa0, 2, 0x85, 0, 0x82, 2, 0xaa, 0xbb][..],
            &[0x2b, 8, 0xa0, 2, 0x85, 0, 0x04, 2, 0xaa, 0xbb],
            &[0x2b, 8, 0xa0, 2, 0x84, 0, 0x82, 2, 0xaa, 0xbb],
            &[0x2b, 8, 0xa0, 2, 0x85, 0, 0xa2, 2, 0xaa, 0xbb],
            &[0x2b, 10, 0xa0, 2, 0x85, 0, 0x81, 0, 0x82, 2, 0xaa, 0xbb],
            &[0x2b, 10, 0xa0, 4, 0x85, 0, 0x85, 0, 0x82, 2, 0xaa, 0xbb],
            &[0x2b, 9, 0xa0, 2, 0x85, 0, 0x82, 2, 0xaa, 0xbb, 0],
        ] {
            assert!(matches!(decode_embedded_pdv(bad, &schema), Err(EmbeddedPdvError::Malformed(_))), "{bad:?}");
        }
    }

    #[test]
    fn embedded_pdv_separates_context_binding_and_handled_invalid_payload() {
        let id = EmbeddedIdentification::PresentationContextId(vec![7]);
        let bindings = [EmbeddedPdvBinding {
            identification: id.clone(), type_identity: "selected type", transfer_identity: "selected syntax",
            validate_payload: embedded_selected_payload, handles_invalid_encodings: Some(false),
            application_handler: false,
        }];
        let defined: [&[u8]; 1] = [&[7]];
        let proposed: [&[u8]; 1] = [&[9]];
        let schema = EmbeddedPdvSchema { bindings: &bindings, osi: Some(EmbeddedOsiContext {
            negotiating: false, defined: &defined, proposed: &proposed,
        }) };
        let encoded = encode_embedded_pdv(&id, &[0xaa, 0xbb], &schema).unwrap();
        assert_eq!(encoded, [0x2b, 9, 0xa0, 3, 0x82, 1, 7, 0x82, 2, 0xaa, 0xbb]);
        assert!(matches!(decode_embedded_pdv(&encoded, &EmbeddedPdvSchema { bindings: &bindings, osi: None }),
            Err(EmbeddedPdvError::UnresolvedBinding)));
        assert!(matches!(decode_embedded_pdv(&encoded, &EmbeddedPdvSchema { bindings: &bindings,
            osi: Some(EmbeddedOsiContext { negotiating: true, defined: &defined, proposed: &proposed }) }),
            Err(EmbeddedPdvError::Constraint)));
        let invalid = [0x2b, 9, 0xa0, 3, 0x82, 1, 7, 0x82, 2, 0, 0];
        assert!(matches!(decode_embedded_pdv(&invalid, &schema), Err(EmbeddedPdvError::Payload(_))));
        let handler_bindings = [EmbeddedPdvBinding {
            identification: id.clone(), type_identity: "selected type", transfer_identity: "selected syntax",
            validate_payload: embedded_selected_payload, handles_invalid_encodings: Some(true),
            application_handler: true,
        }];
        let handler_schema = EmbeddedPdvSchema { bindings: &handler_bindings, osi: Some(EmbeddedOsiContext {
            negotiating: false, defined: &defined, proposed: &proposed,
        }) };
        let handled = decode_embedded_pdv(&invalid, &handler_schema).unwrap();
        assert_eq!(handled.payload_status, EmbeddedPayloadStatus::ApplicationHandledInvalid);
        assert_eq!(handled.data_value, &[0, 0]);
        assert!(matches!(encode_embedded_pdv(&id, &[0, 0], &handler_schema), Err(EmbeddedPdvError::Payload(_))));
    }

    #[test]
    fn embedded_pdv_candidate_requires_the_proposed_transfer_oid() {
        let transfer = vec![vec![1], vec![2], vec![4]];
        let other_transfer = vec![vec![1], vec![2], vec![5]];
        let id = EmbeddedIdentification::ContextNegotiation { context_id: vec![7], transfer_oid: transfer.clone() };
        let bindings = [EmbeddedPdvBinding {
            identification: id.clone(), type_identity: "selected type", transfer_identity: "selected transfer",
            validate_payload: embedded_selected_payload, handles_invalid_encodings: Some(false),
            application_handler: false,
        }];
        let proposed_ids: [&[u8]; 1] = [&[7]];
        let schema = EmbeddedPdvSchema { bindings: &bindings, osi: Some(EmbeddedOsiContext {
            negotiating: true, defined: &[], proposed: &proposed_ids,
        }) };
        let encoded = encode_embedded_pdv(&id, &[0xaa, 0xbb], &schema).unwrap();
        let matching = [EmbeddedProposedContext { context_id: &[7], transfer_oid: &transfer }];
        let allowed = [EmbeddedIdentificationKind::ContextNegotiation];
        let constraints = EmbeddedPdvConstraints { allowed_modes: Some(&allowed), proposed: Some(&matching) };
        assert_eq!(encode_embedded_pdv_with_constraints(&id, &[0xaa, 0xbb], &schema, &constraints).unwrap(), encoded);
        assert_eq!(decode_embedded_pdv_with_constraints(&encoded, &schema, &constraints).unwrap().data_value,
                   &[0xaa, 0xbb]);

        let wrong = [EmbeddedProposedContext { context_id: &[7], transfer_oid: &other_transfer }];
        let constraints = EmbeddedPdvConstraints { allowed_modes: Some(&allowed), proposed: Some(&wrong) };
        assert!(matches!(encode_embedded_pdv_with_constraints(&id, &[0xaa, 0xbb], &schema, &constraints),
                         Err(EmbeddedPdvError::Constraint)));
        assert!(matches!(decode_embedded_pdv_with_constraints(&encoded, &schema, &constraints),
                         Err(EmbeddedPdvError::Constraint)));
        let missing = EmbeddedPdvConstraints { allowed_modes: Some(&allowed), proposed: None };
        assert!(matches!(decode_embedded_pdv_with_constraints(&encoded, &schema, &missing),
                         Err(EmbeddedPdvError::UnresolvedBinding)));
        let duplicate = [
            EmbeddedProposedContext { context_id: &[7], transfer_oid: &transfer },
            EmbeddedProposedContext { context_id: &[7], transfer_oid: &other_transfer },
        ];
        let constraints = EmbeddedPdvConstraints { allowed_modes: Some(&allowed), proposed: Some(&duplicate) };
        assert!(matches!(decode_embedded_pdv_with_constraints(&encoded, &schema, &constraints),
                         Err(EmbeddedPdvError::InvalidDescriptor(_))));
    }

    #[test]
    fn embedded_pdv_candidate_enforces_allowed_identification_mode() {
        let fixed = EmbeddedIdentification::Fixed;
        let syntax = EmbeddedIdentification::Syntax(vec![vec![1], vec![2], vec![3]]);
        let bindings = [
            EmbeddedPdvBinding { identification: fixed.clone(), type_identity: "fixed type",
                transfer_identity: "fixed transfer", validate_payload: embedded_selected_payload,
                handles_invalid_encodings: Some(false), application_handler: false },
            EmbeddedPdvBinding { identification: syntax.clone(), type_identity: "registered type",
                transfer_identity: "registered transfer", validate_payload: embedded_selected_payload,
                handles_invalid_encodings: Some(false), application_handler: false },
        ];
        let schema = EmbeddedPdvSchema { bindings: &bindings, osi: None };
        let allowed = [EmbeddedIdentificationKind::Fixed];
        let constraints = EmbeddedPdvConstraints { allowed_modes: Some(&allowed), proposed: None };
        let fixed_der = encode_embedded_pdv_with_constraints(&fixed, &[0xaa, 0xbb], &schema, &constraints).unwrap();
        assert_eq!(decode_embedded_pdv_with_constraints(&fixed_der, &schema, &constraints).unwrap().identification, fixed);
        let syntax_der = encode_embedded_pdv(&syntax, &[0xaa, 0xbb], &schema).unwrap();
        assert!(matches!(encode_embedded_pdv_with_constraints(&syntax, &[0xaa, 0xbb], &schema, &constraints),
                         Err(EmbeddedPdvError::Constraint)));
        assert!(matches!(decode_embedded_pdv_with_constraints(&syntax_der, &schema, &constraints),
                         Err(EmbeddedPdvError::Constraint)));
    }

    fn external_selected_transfer(bytes: &[u8], unused: u8) -> Result<(), String> {
        if (bytes == [0xaa, 0xbb] || bytes == [2, 1, 7]) && unused == 0
            || bytes == [0xa0] && unused == 3
        { Ok(()) } else { Err("Selected EXTERNAL transfer refuses payload.".into()) }
    }

    fn external_any_transfer(_: &[u8], _: u8) -> Result<(), String> { Ok(()) }

    #[test]
    fn external_historical_direct_reference_descriptor_and_octets() {
        let id = ExternalIdentification::Syntax(vec![vec![1], vec![2], vec![3]]);
        let bindings = [ExternalBinding {
            identification: id.clone(), type_identity: "registered type", transfer_identity: "non DER syntax",
            form: ExternalForm::OctetAligned, selected_type: None,
            validate_transfer: external_selected_transfer, handles_invalid_encodings: Some(false),
            application_handler: false,
        }];
        let schema = ExternalSchema { bindings: &bindings, osi: None, descriptor_allowed: false };
        let value = ExternalValue { identification: id.clone(), descriptor: None,
            form: ExternalForm::OctetAligned, payload: &[0xaa, 0xbb], unused_bits: 0,
            payload_status: ExternalPayloadStatus::Valid };
        let encoded = encode_external(&value, &schema).unwrap();
        assert_eq!(encoded, [0x28, 8, 0x06, 2, 0x2a, 3, 0x81, 2, 0xaa, 0xbb]);
        let decoded = decode_external(&encoded, &schema).unwrap();
        assert_eq!(decoded.identification, id);
        assert_eq!(decoded.payload, &[0xaa, 0xbb]);
        assert_eq!(decoded.form, ExternalForm::OctetAligned);
        let descriptor = ObjectDescriptor { graphics: vec![DescriptorGraphic::Ir6(b'A')] };
        let with_descriptor = ExternalValue { descriptor: Some(descriptor.clone()), ..value };
        assert!(matches!(encode_external(&with_descriptor, &schema), Err(ExternalError::Constraint)));
        let allowed = ExternalSchema { bindings: &bindings, osi: None, descriptor_allowed: true };
        let described = encode_external(&with_descriptor, &allowed).unwrap();
        assert_eq!(described, [0x28, 11, 0x06, 2, 0x2a, 3, 0x07, 1, b'A', 0x81, 2, 0xaa, 0xbb]);
        assert_eq!(decode_external(&described, &allowed).unwrap().descriptor, Some(descriptor));
        assert!(matches!(decode_external(&described, &schema), Err(ExternalError::Constraint)));
        let empty_bindings = [ExternalBinding { identification: id.clone(),
            type_identity: "registered type", transfer_identity: "non DER syntax",
            form: ExternalForm::OctetAligned, selected_type: None,
            validate_transfer: external_any_transfer, handles_invalid_encodings: Some(false),
            application_handler: false }];
        let empty_schema = ExternalSchema { bindings: &empty_bindings, osi: None, descriptor_allowed: false };
        let empty = ExternalValue { identification: ExternalIdentification::Syntax(vec![vec![1], vec![2], vec![3]]),
            descriptor: None, form: ExternalForm::OctetAligned, payload: &[], unused_bits: 0,
            payload_status: ExternalPayloadStatus::Valid };
        assert_eq!(encode_external(&empty, &empty_schema).unwrap(), [0x28, 6, 0x06, 2, 0x2a, 3, 0x81, 0]);
    }

    #[test]
    fn external_context_and_three_payload_forms_keep_exact_boundaries() {
        let id = ExternalIdentification::PresentationContextId(vec![7]);
        let selected = OpenValueSchema { tag: INTEGER_TAG, validate: |tlv| integer_value(tlv).map(|_| ()) };
        let bindings = [ExternalBinding {
            identification: id.clone(), type_identity: "selected integer", transfer_identity: "selected DER",
            form: ExternalForm::SingleAsn1, selected_type: Some(selected),
            validate_transfer: external_selected_transfer, handles_invalid_encodings: Some(false),
            application_handler: false,
        }];
        let defined: [&[u8]; 1] = [&[7]];
        let proposed: [&[u8]; 1] = [&[9]];
        let schema = ExternalSchema { bindings: &bindings, osi: Some(ExternalOsiContext {
            negotiating: false, defined: &defined, proposed: &proposed,
        }), descriptor_allowed: false };
        let value = ExternalValue { identification: id.clone(), descriptor: None,
            form: ExternalForm::SingleAsn1, payload: &[2, 1, 7], unused_bits: 0,
            payload_status: ExternalPayloadStatus::Valid };
        let encoded = encode_external(&value, &schema).unwrap();
        assert_eq!(encoded, [0x28, 8, 2, 1, 7, 0xa0, 3, 2, 1, 7]);
        assert_eq!(decode_external(&encoded, &schema).unwrap().payload, &[2, 1, 7]);
        assert!(matches!(decode_external(&encoded, &ExternalSchema { bindings: &bindings,
            osi: None, descriptor_allowed: false }), Err(ExternalError::UnresolvedBinding)));
        assert!(matches!(decode_external(&encoded, &ExternalSchema { bindings: &bindings,
            osi: Some(ExternalOsiContext { negotiating: true, defined: &defined, proposed: &proposed }),
            descriptor_allowed: false }), Err(ExternalError::Constraint)));
        let negotiation = ExternalIdentification::ContextNegotiation {
            context_id: vec![9], transfer_oid: vec![vec![1], vec![2], vec![4]],
        };
        let bit_bindings = [ExternalBinding { identification: negotiation.clone(),
            type_identity: "selected bits", transfer_identity: "selected bit syntax",
            form: ExternalForm::ArbitraryBits, selected_type: None,
            validate_transfer: external_selected_transfer, handles_invalid_encodings: Some(false),
            application_handler: false }];
        let bit_schema = ExternalSchema { bindings: &bit_bindings,
            osi: Some(ExternalOsiContext { negotiating: true, defined: &defined, proposed: &proposed }),
            descriptor_allowed: false };
        let bit_value = ExternalValue { identification: negotiation.clone(), descriptor: None,
            form: ExternalForm::ArbitraryBits, payload: &[0xa0], unused_bits: 3,
            payload_status: ExternalPayloadStatus::Valid };
        let bits = encode_external(&bit_value, &bit_schema).unwrap();
        assert_eq!(bits, [0x28, 11, 6, 2, 0x2a, 4, 2, 1, 9, 0x82, 2, 3, 0xa0]);
        let decoded = decode_external(&bits, &bit_schema).unwrap();
        assert_eq!((decoded.identification, decoded.payload, decoded.unused_bits),
            (negotiation, &[0xa0][..], 3));
        assert!(matches!(decode_external(&bits, &ExternalSchema { bindings: &bit_bindings,
            osi: Some(ExternalOsiContext { negotiating: false, defined: &defined, proposed: &proposed }),
            descriptor_allowed: false }), Err(ExternalError::Constraint)));
    }

    #[test]
    fn external_candidate_requires_the_proposed_context_transfer_pair() {
        let transfer = vec![vec![1], vec![2], vec![4]];
        let other_transfer = vec![vec![1], vec![2], vec![5]];
        let identification = ExternalIdentification::ContextNegotiation {
            context_id: vec![9], transfer_oid: transfer.clone(),
        };
        let bindings = [ExternalBinding {
            identification: identification.clone(), type_identity: "selected bits",
            transfer_identity: "selected transfer", form: ExternalForm::ArbitraryBits,
            selected_type: None, validate_transfer: external_selected_transfer,
            handles_invalid_encodings: Some(false), application_handler: false,
        }];
        let proposed_ids: [&[u8]; 1] = [&[9]];
        let schema = ExternalSchema { bindings: &bindings, osi: Some(ExternalOsiContext {
            negotiating: true, defined: &[], proposed: &proposed_ids,
        }), descriptor_allowed: false };
        let value = ExternalValue { identification, descriptor: None,
            form: ExternalForm::ArbitraryBits, payload: &[0xa0], unused_bits: 3,
            payload_status: ExternalPayloadStatus::Valid };
        let encoded = encode_external(&value, &schema).unwrap();
        let matching = [ExternalProposedContext { context_id: &[9], transfer_oid: &transfer }];
        let constraints = ExternalCandidateConstraints { proposed: Some(&matching) };
        assert_eq!(encode_external_with_constraints(&value, &schema, &constraints).unwrap(), encoded);
        assert_eq!(decode_external_with_constraints(&encoded, &schema, &constraints).unwrap().payload, &[0xa0]);

        let wrong = [ExternalProposedContext { context_id: &[9], transfer_oid: &other_transfer }];
        let constraints = ExternalCandidateConstraints { proposed: Some(&wrong) };
        assert!(matches!(encode_external_with_constraints(&value, &schema, &constraints),
                         Err(ExternalError::Constraint)));
        assert!(matches!(decode_external_with_constraints(&encoded, &schema, &constraints),
                         Err(ExternalError::Constraint)));
        let missing = ExternalCandidateConstraints { proposed: None };
        assert!(matches!(decode_external_with_constraints(&encoded, &schema, &missing),
                         Err(ExternalError::UnresolvedBinding)));
        let duplicate = [
            ExternalProposedContext { context_id: &[9], transfer_oid: &transfer },
            ExternalProposedContext { context_id: &[9], transfer_oid: &other_transfer },
        ];
        let constraints = ExternalCandidateConstraints { proposed: Some(&duplicate) };
        assert!(matches!(decode_external_with_constraints(&encoded, &schema, &constraints),
                         Err(ExternalError::InvalidDescriptor(_))));
        let wrong_phase = ExternalSchema { bindings: &bindings, osi: Some(ExternalOsiContext {
            negotiating: false, defined: &[], proposed: &proposed_ids,
        }), descriptor_allowed: false };
        assert!(matches!(decode_external_with_constraints(&encoded, &wrong_phase, &constraints),
                         Err(ExternalError::Constraint)));
    }

    #[test]
    fn external_refuses_bad_fields_and_handles_only_invalid_inner_payload() {
        let id = ExternalIdentification::Syntax(vec![vec![1], vec![2], vec![3]]);
        let selected = OpenValueSchema { tag: INTEGER_TAG, validate: |tlv| integer_value(tlv).map(|_| ()) };
        let bindings = [ExternalBinding { identification: id.clone(), type_identity: "integer",
            transfer_identity: "DER", form: ExternalForm::SingleAsn1, selected_type: Some(selected),
            validate_transfer: external_selected_transfer, handles_invalid_encodings: Some(true),
            application_handler: true }];
        let schema = ExternalSchema { bindings: &bindings, osi: None, descriptor_allowed: false };
        let good = [0x28, 9, 6, 2, 0x2a, 3, 0xa0, 3, 2, 1, 7];
        assert_eq!(decode_external(&good, &schema).unwrap().payload_status, ExternalPayloadStatus::Valid);
        let invalid_inner = [0x28, 8, 6, 2, 0x2a, 3, 0xa0, 2, 2, 1];
        let handled = decode_external(&invalid_inner, &schema).unwrap();
        assert_eq!(handled.payload_status, ExternalPayloadStatus::ApplicationHandledInvalid);
        assert_eq!(handled.payload, &[2, 1]);
        let refusing_bindings = [ExternalBinding { identification: id.clone(), type_identity: "integer",
            transfer_identity: "DER", form: ExternalForm::SingleAsn1, selected_type: Some(selected),
            validate_transfer: external_selected_transfer, handles_invalid_encodings: Some(false),
            application_handler: false }];
        let refusing = ExternalSchema { bindings: &refusing_bindings, osi: None, descriptor_allowed: false };
        assert!(matches!(decode_external(&invalid_inner, &refusing), Err(ExternalError::Payload(_))));
        let wrong_form = [0x28, 8, 6, 2, 0x2a, 3, 0x81, 2, 0xaa, 0xbb];
        assert!(matches!(decode_external(&wrong_form, &schema), Err(ExternalError::Constraint)));
        assert!(matches!(decode_external(&good, &ExternalSchema { bindings: &[], osi: None,
            descriptor_allowed: false }), Err(ExternalError::UnresolvedBinding)));
        let unknown_property_bindings = [ExternalBinding { identification: id.clone(),
            type_identity: "integer", transfer_identity: "DER", form: ExternalForm::SingleAsn1,
            selected_type: Some(selected), validate_transfer: external_selected_transfer,
            handles_invalid_encodings: None, application_handler: false }];
        assert!(matches!(decode_external(&good, &ExternalSchema { bindings: &unknown_property_bindings,
            osi: None, descriptor_allowed: false }), Err(ExternalError::UnresolvedBinding)));
        for malformed in [
            &[0x30, 9, 6, 2, 0x2a, 3, 0xa0, 3, 2, 1, 7][..],
            &[0x28, 5, 0xa0, 3, 2, 1, 7],
            &[0x28, 13, 6, 2, 0x2a, 3, 6, 2, 0x2a, 3, 0xa0, 3, 2, 1, 7],
            &[0x28, 12, 2, 1, 7, 6, 2, 0x2a, 3, 0xa0, 3, 2, 1, 7],
            &[0x28, 9, 6, 2, 0x2a, 3, 0x80, 3, 2, 1, 7],
            &[0x28, 9, 6, 2, 0x2a, 3, 0xa1, 3, 2, 1, 7],
            &[0x28, 10, 6, 2, 0x2a, 3, 0xa0, 3, 2, 1, 7, 0],
            &[0x28, 0x81, 9, 6, 2, 0x2a, 3, 0xa0, 3, 2, 1, 7],
            &[0x28, 12, 7, 1, b'A', 6, 2, 0x2a, 3, 0xa0, 3, 2, 1, 7],
        ] {
            assert!(decode_external(malformed, &schema).is_err(), "{malformed:?}");
        }
        let bad_bits = [0x28, 8, 6, 2, 0x2a, 3, 0x82, 2, 3, 0xa7];
        assert!(matches!(decode_external(&bad_bits, &schema), Err(ExternalError::Malformed(_))));
        let huge = ExternalValue { identification: id, descriptor: None,
            form: ExternalForm::SingleAsn1, payload: &vec![0; MAX_VALUE_BYTES + 1], unused_bits: 0,
            payload_status: ExternalPayloadStatus::Valid };
        assert!(matches!(encode_external(&huge, &schema), Err(ExternalError::Resource(_))));
    }

    #[test]
    fn oid_iri_selected_absolute_lexical_bytes_are_exact() {
        let root = encode_oid_iri_candidate("/ISO").unwrap();
        assert_eq!(root, [0x1f, 0x23, 4, b'/', b'I', b'S', b'O']);
        assert_eq!(decode_oid_iri_candidate(&root).unwrap().labels, ["ISO"]);
        let accented = encode_oid_iri_candidate("/ISO/é").unwrap();
        assert_eq!(accented, [0x1f, 0x23, 7, b'/', b'I', b'S', b'O', b'/', 0xc3, 0xa9]);
        assert_eq!(decode_oid_iri_candidate(&accented).unwrap().text, "/ISO/é");
        let marker = encode_oid_iri_candidate("/ISO/\u{feff}A").unwrap();
        assert_eq!(marker, [0x1f, 0x23, 9, b'/', b'I', b'S', b'O', b'/', 0xef, 0xbb, 0xbf, b'A']);
        assert_eq!(decode_oid_iri_candidate(&marker).unwrap().labels[1], "\u{feff}A");
        assert_eq!(decode_oid_iri_candidate(&encode_oid_iri_candidate("/2/40/./..").unwrap()).unwrap().labels,
            ["2", "40", ".", ".."]);
        assert_eq!(encode_oid_iri_candidate("/ISO/1D11E-𝄞").unwrap()[0..2], [0x1f, 0x23]);
    }

    #[test]
    fn oid_iri_refuses_noncanonical_paths_and_outer_der() {
        for bad in ["", "/", "ISO", "/ISO/", "/ISO//1", "/00", "/012", "/3", "/ISO/40",
            "/0/40", "/ITU-T/40", "/ISO/+1", "/ISO/a b", "/ISO/a\tb", "/ISO/a\u{a0}b",
            "/ISO/a%b", "/ISO/a:b", "/ISO/a\\b", "oid:/ISO", "/ISO/\u{e000}"] {
            assert!(encode_oid_iri_candidate(bad).is_err(), "accepted {bad:?}");
        }
        for bad in [
            &[0x23, 4, b'/', b'I', b'S', b'O'][..],
            &[0x3f, 0x23, 4, b'/', b'I', b'S', b'O'],
            &[0x1f, 0x80, 0x23, 4, b'/', b'I', b'S', b'O'],
            &[0x1f, 0x23, 0x81, 4, b'/', b'I', b'S', b'O'],
            &[0x1f, 0x23, 5, b'/', b'I', b'S', b'O'],
            &[0x1f, 0x23, 4, b'/', b'I', b'S', b'O', 0],
            &[0x1f, 0x23, 2, 0xc0, 0xaf],
            &[0x1f, 0x23, 2, b'/', 0xff],
        ] {
            assert!(decode_oid_iri_candidate(bad).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn oid_iri_unresolved_edition_and_resource_limits_stay_explicit() {
        assert!(matches!(encode_oid_iri_candidate("/ISO/😀"),
            Err(OidIriError::UnicodeEditionUnresolved('😀'))));
        assert!(matches!(encode_oid_iri_candidate("/ISO/e\u{301}"),
            Err(OidIriError::UnicodeEditionUnresolved('\u{301}'))));
        assert!(matches!(encode_oid_iri_candidate(&format!("/ISO/{}", "A".repeat(MAX_OID_IRI_LABEL_BYTES + 1))),
            Err(OidIriError::Resource(_))));
        let many = format!("/ISO{}", "/1".repeat(MAX_OID_IRI_LABELS));
        assert!(matches!(encode_oid_iri_candidate(&many), Err(OidIriError::Resource(_))));
        assert!(matches!(encode_oid_iri_candidate(&format!("/ISO/{}", "A".repeat(MAX_VALUE_BYTES))),
            Err(OidIriError::Resource(_))));
    }

    #[test]
    fn relative_oid_iri_has_exact_primitive_tag_and_no_implicit_base() {
        assert_eq!(encode_relative_oid_iri_candidate("1").unwrap(), [0x1f, 0x24, 0x01, b'1']);
        let path = decode_relative_oid_iri_candidate(&[0x1f, 0x24, 0x03, b'1', b'/', b'2']).unwrap();
        assert_eq!(path.labels, ["1", "2"]);
        assert_eq!(path.text, "1/2");
        assert_eq!(encode_relative_oid_iri_candidate("\u{feff}A").unwrap(),
            [0x1f, 0x24, 0x04, 0xef, 0xbb, 0xbf, b'A']);
        assert_eq!(encode_relative_oid_iri_candidate("é").unwrap(),
            [0x1f, 0x24, 0x02, 0xc3, 0xa9]);
        assert!(decode_oid_iri_candidate(&[0x1f, 0x24, 0x01, b'1']).is_err());
        assert!(decode_relative_oid_iri_candidate(&[0x1f, 0x23, 0x02, b'/', b'1']).is_err());
    }

    #[test]
    fn relative_oid_iri_refuses_wrong_path_and_noncanonical_transfer() {
        for bad in ["", "/1", "1/", "1//2", "00", "012", "+1", "1 2", "1\t2", "1\u{a0}2", "1%2", "1:2", "1\\2", "oid:/ISO"] {
            assert!(encode_relative_oid_iri_candidate(bad).is_err(), "accepted {bad:?}");
        }
        for bad in [
            &[0x1f, 0x24, 0x00][..], &[0x3f, 0x24, 0x01, b'1'],
            &[0x1f, 0x80, 0x24, 0x01, b'1'], &[0x1f, 0x24, 0x81, 0x01, b'1'],
            &[0x1f, 0x24, 0x01, 0xc0], &[0x1f, 0x24, 0x01, b'1', 0],
        ] {
            assert!(decode_relative_oid_iri_candidate(bad).is_err(), "accepted {bad:?}");
        }
        assert!(matches!(encode_relative_oid_iri_candidate("😀"),
            Err(OidIriError::UnicodeEditionUnresolved('😀'))));
        assert!(matches!(encode_relative_oid_iri_candidate(&"A".repeat(MAX_OID_IRI_LABEL_BYTES + 1)),
            Err(OidIriError::Resource(_))));
    }

    #[test]
    fn character_string_candidate_preserves_six_identification_modes_and_exact_bytes() {
        let oid = vec![vec![1], vec![2], vec![3]];
        let choices = [
            (EmbeddedIdentification::Syntaxes { abstract_oid: oid.clone(), transfer_oid: oid.clone() }, CharacterStringIdentificationKind::Syntaxes),
            (EmbeddedIdentification::Syntax(oid.clone()), CharacterStringIdentificationKind::Syntax),
            (EmbeddedIdentification::PresentationContextId(vec![7]), CharacterStringIdentificationKind::PresentationContextId),
            (EmbeddedIdentification::ContextNegotiation { context_id: vec![7], transfer_oid: oid.clone() }, CharacterStringIdentificationKind::ContextNegotiation),
            (EmbeddedIdentification::TransferSyntax(oid), CharacterStringIdentificationKind::TransferSyntax),
            (EmbeddedIdentification::Fixed, CharacterStringIdentificationKind::Fixed),
        ];
        for (identification, kind) in choices {
            let selected = encode_embedded_identification(&identification).unwrap();
            let wrapped = encode(EMBEDDED_IDENTIFICATION_TAG, &selected).unwrap();
            let value = encode(EMBEDDED_DATA_TAG, &[0, 0xff, b'\n']).unwrap();
            let outer = encode(CHARACTER_STRING_TAG, &[wrapped, value].concat()).unwrap();
            assert_eq!(outer[0], 0x3d);
            let candidate = decode_character_string_candidate(&outer).unwrap();
            assert_eq!(candidate.identification_kind, kind);
            assert_eq!(candidate.identification_der, selected);
            assert_eq!(candidate.string_value, [0, 0xff, b'\n']);
        }
    }

    #[test]
    fn character_string_candidate_refuses_wrong_envelope_and_descriptor() {
        let wrapped = encode(EMBEDDED_IDENTIFICATION_TAG,
            &encode_embedded_identification(&EmbeddedIdentification::Fixed).unwrap()).unwrap();
        assert_eq!(wrapped, [0xa0, 0x02, 0x85, 0x00]);
        let value = encode(EMBEDDED_DATA_TAG, &[0]).unwrap();
        let good = encode(CHARACTER_STRING_TAG, &[wrapped.clone(), value.clone()].concat()).unwrap();
        assert!(decode_character_string_candidate(&good).is_ok());
        for bad in [
            encode(EMBEDDED_PDV_TAG, &[wrapped.clone(), value.clone()].concat()).unwrap(),
            encode(CHARACTER_STRING_TAG, &wrapped).unwrap(),
            encode(CHARACTER_STRING_TAG, &[value.clone(), wrapped.clone()].concat()).unwrap(),
            encode(CHARACTER_STRING_TAG, &[wrapped.clone(), encode(embedded_tag(1, false), &[0]).unwrap(), value.clone()].concat()).unwrap(),
            encode(CHARACTER_STRING_TAG, &[wrapped.clone(), encode(embedded_tag(1, false), &[0]).unwrap()].concat()).unwrap(),
            encode(CHARACTER_STRING_TAG, &[wrapped.clone(), encode(embedded_tag(2, true), &[0]).unwrap()].concat()).unwrap(),
            encode(CHARACTER_STRING_TAG, &[wrapped.clone(), value.clone(), value.clone()].concat()).unwrap(),
            [good.as_slice(), &[0]].concat(),
        ] {
            assert!(decode_character_string_candidate(&bad).is_err(), "accepted {bad:?}");
        }
        assert!(decode_character_string_candidate(&[0x3d, 0x81, 0x00]).is_err());
    }

    #[test]
    fn time_datetime_candidate_preserves_date_accuracy_and_offset_identity() {
        for notation in [
            "2000-02-29T15:27:35.50Z", "1985-04-12T10:15:30",
            "1985-04-12T15:27:46+01", "1985-04-12T15:27:46+01:30",
            "1985-04-12T15:27:46+00", "1985-04-12T24:00:00.00Z",
        ] {
            let encoded = encode_time_datetime_candidate(notation).unwrap();
            assert_eq!(encoded[0], 0x0e);
            assert_eq!(decode_time_datetime_candidate(&encoded).unwrap().notation, notation);
        }
        assert_ne!(encode_time_datetime_candidate("1985-04-12T15:27:35.50Z").unwrap(),
                   encode_time_datetime_candidate("1985-04-12T15:27:35.5Z").unwrap());
    }

    #[test]
    fn time_datetime_candidate_refuses_noncanonical_or_out_of_subset() {
        for notation in [
            "1900-02-29T10:15:30Z", "2000-13-01T10:15:30Z",
            "1985-04-12T15:27:35,50Z", "1985-04-12T15:27:35+01:00",
            "1985-04-12T15:27:35-00", "1985-04-12T15:27:35+15:01",
            "1985-04-12T24:00:00.01Z", "1985-04-12T10:15:30.5.2Z",
            "19850412T101530Z", "1985-04T10:15:30Z", "1985-04-12",
            "R15/P1Y", "1985-04-12T10:15:30z", "1985-04-12T10:15:30 ",
        ] {
            assert!(encode_time_datetime_candidate(notation).is_err(), "accepted {notation}");
            let frame = encode(TIME_TAG, notation.as_bytes()).unwrap();
            assert!(decode_time_datetime_candidate(&frame).is_err(), "accepted {notation}");
        }
        let valid = encode_time_datetime_candidate("1985-04-12T10:15:30Z").unwrap();
        let mut wrong = valid.clone();
        wrong[0] = 0x17;
        assert!(decode_time_datetime_candidate(&wrong).is_err());
        let mut constructed = valid.clone();
        constructed[0] = 0x2e;
        assert!(decode_time_datetime_candidate(&constructed).is_err());
        assert!(decode_time_datetime_candidate(&[valid.as_slice(), &[0]].concat()).is_err());
        assert!(decode_time_datetime_candidate(&[0x0e, 0x81, 0x00]).is_err());
    }

    #[test]
    fn date_codec_preserves_exact_basic_gregorian_day_and_1582() {
        for date in [
            DerDate { year: 1582, month: 1, day: 1 },
            DerDate { year: 1582, month: 10, day: 4 },
            DerDate { year: 1582, month: 10, day: 15 },
            DerDate { year: 2000, month: 2, day: 29 },
            DerDate { year: 9999, month: 12, day: 31 },
        ] {
            let frame = encode_date(&date).unwrap();
            assert_eq!(&frame[..3], &[0x1f, 0x1f, 8]);
            assert_eq!(decode_date(&frame).unwrap(), date);
        }
        assert_eq!(encode_date(&DerDate { year: 1985, month: 4, day: 12 }).unwrap(),
                   b"\x1f\x1f\x0819850412");
        let early = DerDate { year: 1582, month: 1, day: 1 };
        assert_eq!(admit_date(&early, DateAdmission { year_1582_agreement: None }),
                   Err(TimeAdmissionError::ContextUnavailable));
        assert_eq!(admit_date(&early, DateAdmission { year_1582_agreement: Some(false) }),
                   Err(TimeAdmissionError::InapplicableOccurrence));
        assert_eq!(admit_date(&early, DateAdmission { year_1582_agreement: Some(true) }), Ok(()));
        assert_eq!(admit_date(&DerDate { year: 1583, month: 1, day: 1 },
                              DateAdmission { year_1582_agreement: None }), Ok(()));
    }

    #[test]
    fn date_codec_rejects_bad_calendar_and_noncanonical_transfer() {
        for date in [
            DerDate { year: 0, month: 1, day: 1 },
            DerDate { year: 1581, month: 12, day: 31 },
            DerDate { year: 1900, month: 2, day: 29 },
            DerDate { year: 2000, month: 2, day: 30 },
            DerDate { year: 2000, month: 13, day: 1 },
            DerDate { year: 2000, month: 4, day: 31 },
        ] {
            assert!(encode_date(&date).is_err(), "accepted {date:?}");
        }
        for content in [b"00000101".as_slice(), b"15811231", b"19000229", b"20000431",
                        b"1985-04-12", b"1985W155", b"2000011", b"200001011",
                        "٢٠٠٠٠١٠١".as_bytes()] {
            let frame = encode(DATE_TAG, content).unwrap();
            assert!(decode_date(&frame).is_err(), "accepted {content:?}");
        }
        let good = encode_date(&DerDate { year: 2000, month: 1, day: 1 }).unwrap();
        for frame in [
            [good.as_slice(), &[0]].concat(),
            [b"\x3f\x1f\x0820000101".as_slice()].concat(),
            b"\x1f\x80\x1f\x0820000101".to_vec(),
            b"\x1f\x1f\x81\x0820000101".to_vec(),
            b"\x1f\x1f\x8020000101".to_vec(),
        ] {
            assert!(decode_date(&frame).is_err(), "accepted {frame:?}");
        }
    }

    #[test]
    fn time_of_day_preserves_local_hms_and_distinct_midnights() {
        for value in [
            DerTimeOfDay { hour: 0, minute: 0, second: 0 },
            DerTimeOfDay { hour: 24, minute: 0, second: 0 },
            DerTimeOfDay { hour: 17, minute: 23, second: 45 },
            DerTimeOfDay { hour: 5, minute: 29, second: 60 },
        ] {
            let frame = encode_time_of_day(&value).unwrap();
            assert_eq!(&frame[..3], &[0x1f, 0x20, 6]);
            assert_eq!(decode_time_of_day(&frame).unwrap(), value);
        }
        assert_ne!(DerTimeOfDay { hour: 0, minute: 0, second: 0 },
                   DerTimeOfDay { hour: 24, minute: 0, second: 0 });
        assert_eq!(encode_time_of_day(&DerTimeOfDay { hour: 17, minute: 23, second: 45 }).unwrap(),
                   b"\x1f\x20\x06172345");
    }

    #[test]
    fn time_of_day_rejects_bad_fields_and_noncanonical_transfer() {
        for value in [
            DerTimeOfDay { hour: 24, minute: 0, second: 1 },
            DerTimeOfDay { hour: 24, minute: 1, second: 0 },
            DerTimeOfDay { hour: 25, minute: 0, second: 0 },
            DerTimeOfDay { hour: 10, minute: 60, second: 0 },
            DerTimeOfDay { hour: 10, minute: 0, second: 61 },
        ] {
            assert!(encode_time_of_day(&value).is_err());
        }
        for content in [b"240001".as_slice(), b"240100", b"250000", b"106000", b"100061",
                        b"1723", b"172345Z", b"17:2345", b"172345."] {
            assert!(decode_time_of_day(&encode(TIME_OF_DAY_TAG, content).unwrap()).is_err());
        }
        let good = b"\x1f\x20\x06172345";
        for frame in [
            [good.as_slice(), &[0]].concat(),
            b"\x3f\x20\x06172345".to_vec(),
            b"\x1f\x80\x20\x06172345".to_vec(),
            b"\x1f\x20\x81\x06172345".to_vec(),
            b"\x1f\x20\x80172345".to_vec(),
        ] {
            assert!(decode_time_of_day(&frame).is_err());
        }
    }

    #[test]
    fn time_of_day_leap_label_needs_matching_local_evidence() {
        let value = DerTimeOfDay { hour: 5, minute: 29, second: 60 };
        let ordinary = DerTimeOfDay { hour: 17, minute: 23, second: 45 };
        let date = DerDate { year: 2020, month: 1, day: 2 };
        let coverage = LocalLeapCoverage {
            date, local_scale: "consumer-local-scale", hour: 5, minute: 29, positive: true,
        };
        let mut context = TimeOfDayAdmission {
            date: None, local_scale: None, leap_coverage: None,
        };
        assert_eq!(admit_time_of_day(&ordinary, context), Ok(()));
        assert_eq!(admit_time_of_day(&value, context), Err(TimeAdmissionError::ContextUnavailable));
        context.date = Some(date);
        context.local_scale = Some("consumer-local-scale");
        context.leap_coverage = Some(coverage);
        assert_eq!(admit_time_of_day(&value, context), Ok(()));
        context.leap_coverage = Some(LocalLeapCoverage { positive: false, ..coverage });
        assert_eq!(admit_time_of_day(&value, context), Err(TimeAdmissionError::InapplicableOccurrence));
        context.leap_coverage = Some(LocalLeapCoverage { hour: 6, ..coverage });
        assert_eq!(admit_time_of_day(&value, context), Err(TimeAdmissionError::ContextUnavailable));
        context.leap_coverage = Some(LocalLeapCoverage { local_scale: "other", ..coverage });
        assert_eq!(admit_time_of_day(&value, context), Err(TimeAdmissionError::ContextUnavailable));
        context.date = Some(DerDate { year: 2020, month: 2, day: 30 });
        assert_eq!(admit_time_of_day(&value, context), Err(TimeAdmissionError::InapplicableOccurrence));
    }

    #[test]
    fn date_time_preserves_exact_local_fields_and_dated_midnights() {
        let date = DerDate { year: 2000, month: 2, day: 29 };
        let ordinary = DerDateTime {
            date, time: DerTimeOfDay { hour: 17, minute: 23, second: 45 },
        };
        assert_eq!(encode_date_time(&ordinary).unwrap(), b"\x1f\x21\x0e20000229172345");
        for value in [
            ordinary,
            DerDateTime { date, time: DerTimeOfDay { hour: 24, minute: 0, second: 0 } },
            DerDateTime { date: DerDate { year: 9999, month: 12, day: 31 },
                          time: DerTimeOfDay { hour: 24, minute: 0, second: 0 } },
            DerDateTime { date: DerDate { year: 1582, month: 10, day: 4 },
                          time: DerTimeOfDay { hour: 0, minute: 0, second: 0 } },
        ] {
            let frame = encode_date_time(&value).unwrap();
            assert_eq!(&frame[..3], &[0x1f, 0x21, 14]);
            assert_eq!(decode_date_time(&frame).unwrap(), value);
        }
        let end = DerDateTime { date, time: DerTimeOfDay { hour: 24, minute: 0, second: 0 } };
        let next = DerDateTime {
            date: DerDate { year: 2000, month: 3, day: 1 },
            time: DerTimeOfDay { hour: 0, minute: 0, second: 0 },
        };
        assert_ne!(end, next);
        assert_ne!(encode_date_time(&end).unwrap(), encode_date_time(&next).unwrap());
    }

    #[test]
    fn date_time_refuses_invalid_fields_and_wire_forms() {
        let date = DerDate { year: 2000, month: 2, day: 29 };
        for value in [
            DerDateTime { date: DerDate { year: 1900, month: 2, day: 29 },
                          time: DerTimeOfDay { hour: 17, minute: 23, second: 45 } },
            DerDateTime { date, time: DerTimeOfDay { hour: 24, minute: 0, second: 1 } },
            DerDateTime { date, time: DerTimeOfDay { hour: 25, minute: 0, second: 0 } },
        ] {
            assert!(encode_date_time(&value).is_err());
        }
        for content in [b"19000229172345".as_slice(), b"20000229240001",
                        b"20000229250000", b"2000022917234", b"200002291723450",
                        b"2000-02-29T17:23:45", b"20000229172345Z"] {
            assert!(decode_date_time(&encode(DATE_TIME_TAG, content).unwrap()).is_err());
        }
        let good = b"\x1f\x21\x0e20000229172345";
        for frame in [
            [good.as_slice(), &[0]].concat(),
            b"\x3f\x21\x0e20000229172345".to_vec(),
            b"\x1f\x80\x21\x0e20000229172345".to_vec(),
            b"\x1f\x21\x81\x0e20000229172345".to_vec(),
            b"\x1f\x21\x8020000229172345".to_vec(),
        ] {
            assert!(decode_date_time(&frame).is_err());
        }
    }

    #[test]
    fn date_time_admission_keeps_year_agreement_and_local_leap_separate() {
        let value = DerDateTime {
            date: DerDate { year: 1582, month: 10, day: 4 },
            time: DerTimeOfDay { hour: 5, minute: 29, second: 60 },
        };
        let coverage = LocalLeapCoverage {
            date: value.date, local_scale: "selected-local-scale",
            hour: 5, minute: 29, positive: true,
        };
        let mut context = DateTimeAdmission {
            year_1582_agreement: None, local_scale: Some("selected-local-scale"),
            leap_coverage: Some(coverage),
        };
        assert_eq!(admit_date_time(&value, context), Err(TimeAdmissionError::ContextUnavailable));
        context.year_1582_agreement = Some(false);
        assert_eq!(admit_date_time(&value, context), Err(TimeAdmissionError::InapplicableOccurrence));
        context.year_1582_agreement = Some(true);
        context.leap_coverage = None;
        assert_eq!(admit_date_time(&value, context), Err(TimeAdmissionError::ContextUnavailable));
        context.leap_coverage = Some(LocalLeapCoverage {
            date: DerDate { year: 1582, month: 10, day: 5 }, ..coverage
        });
        assert_eq!(admit_date_time(&value, context), Err(TimeAdmissionError::ContextUnavailable));
        context.leap_coverage = Some(LocalLeapCoverage { positive: false, ..coverage });
        assert_eq!(admit_date_time(&value, context), Err(TimeAdmissionError::InapplicableOccurrence));
        context.leap_coverage = Some(coverage);
        assert_eq!(admit_date_time(&value, context), Ok(()));
    }

    #[test]
    fn duration_keeps_units_accuracy_and_canonical_zero_omission() {
        for (notation, expected) in [
            ("P8M", b"\x1f\x22\x028M".as_slice()),
            ("PT8M", b"\x1f\x22\x03T8M"),
            ("P3Y0M0DT0H7.50S", b"\x1f\x22\x083YT7.50S"),
            ("P0Y0M", b"\x1f\x22\x020M"),
            ("PT0H0M", b"\x1f\x22\x03T0M"),
            ("P0.250W", b"\x1f\x22\x060.250W"),
            ("P1,20Y", b"\x1f\x22\x051.20Y"),
        ] {
            let encoded = encode_duration_notation(notation).unwrap();
            assert_eq!(encoded, expected, "{notation}");
            let decoded = decode_duration(&encoded).unwrap();
            assert_eq!(encode_duration(&decoded).unwrap(), expected);
        }
        for (left, right) in [("P1Y", "P1Y0M"), ("P2.0D", "P2.00D"),
                              ("P14M", "P1Y2M"), ("P8M", "PT8M")] {
            assert_ne!(encode_duration_notation(left).unwrap(),
                       encode_duration_notation(right).unwrap());
        }
    }

    #[test]
    fn duration_rejects_wrong_grammar_and_noncanonical_received_content() {
        for notation in ["P", "PT", "P1W2D", "P1W2S", "P1Y2Y", "P1D2M", "PT1M2H",
                         "P01Y", "P1.Y", "P.1Y", "P1.0Y2M", "P-1Y", "P+1Y",
                         "P1y", "P1YT", "P1D T2H", "P1D2H", "PT1D", "P1.0.2Y"] {
            assert!(encode_duration_notation(notation).is_err(), "accepted {notation}");
        }
        for content in [b"0Y0M".as_slice(), b"T0H0M", b"1,20Y",
                        b"01Y", b"1W2D", b"1.0Y2M", b"P1Y", b"1Y\0"] {
            let frame = encode(DURATION_TAG, content).unwrap();
            assert!(decode_duration(&frame).is_err(), "accepted {content:?}");
        }
        let valid = encode_duration_notation("P1Y").unwrap();
        for frame in [
            [valid.as_slice(), &[0]].concat(),
            b"\x0e\x021Y".to_vec(),
            b"\x30\x021Y".to_vec(),
            b"\x3f\x22\x021Y".to_vec(),
            b"\x1f\x80\x22\x021Y".to_vec(),
            b"\x1f\x22\x81\x021Y".to_vec(),
            b"\x1f\x22\x801Y".to_vec(),
        ] {
            assert!(decode_duration(&frame).is_err(), "accepted {frame:?}");
        }
    }

    #[test]
    fn duration_long_decimal_components_use_minimal_definite_length() {
        let notation = format!("P{}Y", "1".repeat(130));
        let frame = encode_duration_notation(&notation).unwrap();
        assert_eq!(&frame[..4], &[0x1f, 0x22, 0x81, 131]);
        assert_eq!(decode_duration(&frame).unwrap(), parse_duration_notation(&notation).unwrap());
        assert!(encode_duration_notation(&format!("P0{}Y", "1".repeat(130))).is_err());
    }
}
