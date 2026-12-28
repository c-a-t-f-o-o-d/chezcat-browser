//! Borrowed attribute comparisons with bounded, linear substring matching.
use super::{AttributeOperator, AttributeSelector, MatchContext};

/// The selector's existing byte limit bounds this one table, which folds ASCII
/// letters. All other selectors retain an empty, allocation-free Vec.
pub(super) fn prefix_table(value: &str) -> Option<Vec<usize>> {
    let bytes = value.as_bytes();
    let mut prefix = Vec::new();
    prefix.try_reserve_exact(bytes.len()).ok()?;
    prefix.resize(bytes.len(), 0);
    for i in 1..bytes.len() {
        let mut matched = prefix[i - 1];
        while matched > 0 && !bytes[i].eq_ignore_ascii_case(&bytes[matched]) {
            matched = prefix[matched - 1];
        }
        if bytes[i].eq_ignore_ascii_case(&bytes[matched]) { matched += 1; }
        prefix[i] = matched;
    }
    Some(prefix)
}

pub(super) fn matches(
    selector: &AttributeSelector,
    actual: &str,
    expected: &str,
    insensitive: bool,
    context: &MatchContext<'_>,
    budget: &mut usize,
) -> bool {
    let (text, wanted) = (actual, expected);
    let (actual, expected) = (actual.as_bytes(), expected.as_bytes());
    let equals = |a: &[u8], b: &[u8]| {
        if insensitive { a.eq_ignore_ascii_case(b) } else { a == b }
    };
    match selector.operator {
        AttributeOperator::Dash => {
            if actual.len() < expected.len() {
                context.text_work(1, budget);
                return false;
            }
            context.text_work(expected.len().saturating_add(1), budget)
                && (actual.len() == expected.len() || actual[expected.len()] == b'-')
                && equals(&actual[..expected.len()], expected)
        }
        AttributeOperator::Prefix | AttributeOperator::Suffix => {
            // Unlike |=, the three substring operators never match an empty
            // operand, including when the actual attribute is also empty.
            if expected.is_empty() || actual.len() < expected.len() {
                context.text_work(1, budget);
                return false;
            }
            if !context.text_work(expected.len(), budget) { return false; }
            let slice = if matches!(selector.operator, AttributeOperator::Prefix) {
                &actual[..expected.len()]
            } else {
                &actual[actual.len() - expected.len()..]
            };
            equals(slice, expected)
        }
        AttributeOperator::Substring => {
            if expected.is_empty() || actual.len() < expected.len() {
                context.text_work(1, budget);
                return false;
            }
            // Prefix fallback visits at most twice as many input bytes. Charge
            // before the scan; repeated prefixes do not trigger N*M windows or
            // allocate/lowercase the actual DOM attribute.
            let cost = actual.len().saturating_mul(2).saturating_add(expected.len());
            if !context.text_work(cost, budget) { return false; }
            // The search of the standard library is linear too.
            if !insensitive { return text.contains(wanted); }
            let mut matched = 0;
            for &byte in actual {
                while matched > 0 && !byte.eq_ignore_ascii_case(&expected[matched]) {
                    matched = selector.substring_prefix[matched - 1];
                }
                if byte.eq_ignore_ascii_case(&expected[matched]) { matched += 1; }
                if matched == expected.len() { return true; }
            }
            false
        }
        AttributeOperator::Exact | AttributeOperator::Token => unreachable!(),
    }
}

// Native unpaired units must never compare as their display replacements.
// The existing scalar fast paths remain unchanged. Raw comparisons precharge
// their linear comparison bound; substring scratch is bounded by the parsed
// selector operand, never by the native attribute length.
pub(super) fn matches_units(selector:&AttributeSelector,actual:&[u16],expected:&str,insensitive:bool,context:&MatchContext<'_>,budget:&mut usize)->bool{
    let count=expected.encode_utf16().count();
    let cost=actual.len().saturating_mul(2).saturating_add(expected.len().saturating_mul(4)).saturating_add(1);
    if !context.text_work(cost,budget){return false;}
    let fold=|u:u16|if insensitive&&(65..=90).contains(&u){u+32}else{u};
    let equal=|units:&[u16]|units.iter().copied().map(fold).eq(expected.encode_utf16().map(fold));
    match selector.operator {
        AttributeOperator::Exact=>equal(actual),
        AttributeOperator::Token=>count!=0&&!expected.bytes().any(|b|matches!(b,b' '|b'\t'|b'\n'|b'\r'|0x0c))
            &&actual.split(|u|matches!(*u,0x20|0x09|0x0a|0x0d|0x0c)).any(equal),
        AttributeOperator::Dash=>actual.len()>=count&&(actual.len()==count||actual[count]==0x2d)&&equal(&actual[..count]),
        AttributeOperator::Prefix=>count!=0&&actual.len()>=count&&equal(&actual[..count]),
        AttributeOperator::Suffix=>count!=0&&actual.len()>=count&&equal(&actual[actual.len()-count..]),
        AttributeOperator::Substring=>{
            if count==0||actual.len()<count{return false;}
            let mut pattern=Vec::new();if pattern.try_reserve_exact(count).is_err(){*budget=0;return false;}
            pattern.extend(expected.encode_utf16().map(fold));
            let mut prefix=Vec::new();if prefix.try_reserve_exact(count).is_err(){*budget=0;return false;}prefix.resize(count,0);
            for i in 1..count {
                let mut matched=prefix[i-1];
                while matched>0&&pattern[i]!=pattern[matched]{matched=prefix[matched-1];}
                if pattern[i]==pattern[matched]{matched+=1;}prefix[i]=matched;
            }
            let mut matched=0;
            for unit in actual.iter().copied().map(fold) {
                while matched>0&&unit!=pattern[matched]{matched=prefix[matched-1];}
                if unit==pattern[matched]{matched+=1;}
                if matched==count{return true;}
            }
            false
        },
    }
}
