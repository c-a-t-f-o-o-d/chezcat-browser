//! One immutable generation of fully admitted stylesheet syntax. Node matches,
//! inline declarations, variables, form state and computed styles remain live.
use super::*;
use super::rule_candidates::RuleCandidates;
use std::borrow::Cow;
use std::rc::Rc;
#[cfg(test)]
#[path = "css_stylesheet_cache_tests.rs"]
mod tests;

struct SourceKey {
    owner: usize,
    bytes: String,
}

pub(crate) struct PreparedStylesheetCache {
    sources: Vec<SourceKey>,
    limits: StylesheetLimits,
    scripting: bool,
    environment: Option<MediaEnvironment>,
    rules: Vec<Rule>,
    candidates: RuleCandidates,
    has_transform: bool,
    has_hover:bool,
    faces: std::cell::OnceCell<SheetFaces>,
    counters: std::cell::OnceCell<std::sync::Arc<CounterStyles>>,
}

/// The font faces of all sheets in use, each with the element of its sheet and
/// the place of its cascade layer. Those outside of layers have the last place.
pub(crate) type SheetFaces = std::sync::Arc<Vec<(usize, usize, std::sync::Arc<FontFace>)>>;

/// Rules for fonts follow the order of cascade layers like all others.
/// https://www.w3.org/TR/css-cascade-5/#layer-ordering
pub(crate) fn faces_of<'a>(
    sources: impl Iterator<Item = (usize, &'a str)> + Clone, limits: StylesheetLimits, environment: Option<MediaEnvironment>,
) -> SheetFaces {
    let read = |every_layer: bool| {
        let (mut faces, mut displays, mut layers) = (Vec::new(), Vec::new(), media::Layers::default());
        let mut others = false;
        for (owner, source) in sources.clone() {
            let names = |rule: &[u8]| font_displays::names_rule(source, rule);
            if !names(b"@font-face") && !names(b"@font-feature-values") {
                if !names(b"@layer") { continue; }
                others = true;
                if !every_layer { continue; }
            }
            if limits.accept(source, StylesheetUsage::default()).is_err() { continue; }
            let _ = media::walk_layered(source, limits.rules, environment, Some(&mut layers), |prelude, body, active, layer, _| {
                if active && is_font_face(prelude) {
                    if faces.len() < MAX_FACES { faces.push((owner, layer, font_face(body))); }
                } else if active {
                    font_displays::read(prelude, body, layer, &mut displays);
                }
                true
            });
        }
        (faces, displays, layers, others)
    };
    let (mut faces, mut displays, mut layers, others) = read(false);
    // A sheet without fonts can still give the order of the layers.
    if others && (faces.iter().any(|face| face.1 != 0) || displays.iter().any(|rule| rule.layer != 0)) {
        (faces, displays, layers, _) = read(true);
    }
    let ranks = layers.ranks();
    let rank = |layer: usize| if layer == 0 { usize::MAX } else { ranks[layer] };
    for rule in &mut displays { rule.layer = rank(rule.layer); }
    for face in &mut faces { face.1 = rank(face.1); }
    // Layers without fonts leave no gap, so that a new one changes nothing.
    let mut used: Vec<usize> = faces.iter().map(|face| face.1).filter(|&layer| layer != usize::MAX).collect();
    used.sort_unstable();
    used.dedup();
    for face in &mut faces { face.1 = used.binary_search(&face.1).unwrap_or(usize::MAX); }
    font_displays::apply(faces.iter_mut().map(|face| &mut face.2), &displays);
    std::sync::Arc::new(faces.into_iter().map(|(owner, layer, face)| (owner, layer, std::sync::Arc::new(face))).collect())
}

/// The font faces that the page has now. `cache` holds the sheets of the last
/// layout, if all of them could be kept.
pub(crate) fn sheet_faces(doc: &Document, external: &HashMap<usize, String>, cache: Option<&StylesheetCache>) -> SheetFaces {
    match cache {
        Some(StylesheetCache(cache)) => cache.faces.get_or_init(|| {
            faces_of(cache.sources.iter().map(|key| (key.owner, key.bytes.as_str())), cache.limits, cache.environment)
        }).clone(),
        None => faces_of(accepted_stylesheets(doc, external).0.iter().map(|(owner, source)| (*owner, source.as_ref())),
            doc.stylesheet_limits, doc.media_environment),
    }
}

/// The counter styles that these sheets define.
fn counters_of<'a>(sources: impl Iterator<Item = &'a str> + Clone, limits: StylesheetLimits, environment: Option<MediaEnvironment>) -> std::sync::Arc<CounterStyles> {
    if !sources.clone().any(|source| font_displays::names_rule(source, b"@counter-style")) { return std::sync::Arc::default(); }
    let (mut rules, mut layers) = (counter_style_rules::Rules::default(), media::Layers::default());
    for source in sources {
        if limits.accept(source, StylesheetUsage::default()).is_err() { continue; }
        let _ = media::walk_layered(source, limits.rules, environment, Some(&mut layers), |prelude, body, active, layer, _| {
            if active { rules.read(prelude, body, layer); }
            true
        });
    }
    let ranks = layers.ranks();
    std::sync::Arc::new(rules.styles(|layer| if layer == 0 { usize::MAX } else { ranks[layer] }))
}

/// The counter styles of the page. `cache` holds the sheets that it has now, if
/// all of them could be kept.
#[inline(never)]
pub(super) fn counter_styles(doc: &Document, external: &HashMap<usize, String>, cache: Option<&StylesheetCache>) -> std::sync::Arc<CounterStyles> {
    match cache {
        Some(StylesheetCache(cache)) => cache.counters.get_or_init(|| counters_of(cache.sources.iter().map(|key| key.bytes.as_str()), cache.limits, cache.environment)).clone(),
        None => counters_of(accepted_stylesheets(doc, external).0.iter().map(|(_, source)| source.as_ref()), doc.stylesheet_limits, doc.media_environment),
    }
}

#[derive(Clone)]
pub(crate) struct StylesheetCache(Rc<PreparedStylesheetCache>);

pub(super) struct ParsedSheets<C = StylesheetCache> {
    pub cache: Option<C>,
    fresh: Vec<Rule>,
    fresh_candidates: Option<RuleCandidates>,
    pub has_transform: bool,
    pub has_hover:bool,
}

impl ParsedSheets {
    pub(super) fn rule_candidates(&self) -> Option<&RuleCandidates> {
        self.cache.as_ref().map(|cache| &cache.0.candidates).or(self.fresh_candidates.as_ref())
    }

    pub fn rules(&self) -> &[Rule] {
        self.cache
            .as_ref()
            .map_or(self.fresh.as_slice(), |cache| cache.0.rules.as_slice())
    }
}

impl PreparedStylesheetCache {
    /// Transfer sole ownership. Structural selectors keep thread-local match
    /// scratch, so the consumer creates its own Rc after delivery.
    pub(crate) fn for_loaded_document(
        doc: &Document, external: &HashMap<usize, String>,
    ) -> Option<Box<Self>> {
        let sources = stylesheet_sources_with(doc, external, None, doc.media_environment, None).ok()?;
        parse_sources(doc, sources, doc.media_environment, true, None, None, Box::new).ok()?.cache
    }

    pub(crate) fn into_cache(self: Box<Self>) -> StylesheetCache {
        StylesheetCache(Rc::from(self))
    }
}

impl StylesheetCache {
    /// A completed loader layout has released every other reference to its selector scratch.
    pub(crate) fn into_prepared(self) -> Option<Box<PreparedStylesheetCache>> {
        Rc::try_unwrap(self.0).ok().map(Box::new)
    }

    fn matches(
        &self,
        doc: &Document,
        sources: &[SheetCandidate<'_>],
        environment: Option<MediaEnvironment>,
        mut meter: Option<&mut CssBudget<'_>>,
    ) -> Result<bool, String> {
        if self.0.limits != doc.stylesheet_limits
            || self.0.scripting != doc.scripting_enabled
            || self.0.environment != environment
            || self.0.sources.len() != sources.len()
        {
            return Ok(false);
        }
        for (key, source) in self.0.sources.iter().zip(sources) {
            if let Some(meter) = meter.as_deref_mut() {
                meter.work(1)?;
            }
            let SheetCandidate::Source(owner, source) = source else {
                return Ok(false);
            };
            if key.owner != *owner || key.bytes.len() != source.len() {
                return Ok(false);
            }
            // Equality inspects at most this many bytes, charged before it.
            if let Some(meter) = meter.as_deref_mut() {
                meter.work(source.len().max(1).div_ceil(64))?;
            }
            if key.bytes.as_bytes() != source.as_bytes() {
                return Ok(false);
            }
        }
        Ok(true)
    }

    #[cfg(test)]
    pub(crate) fn shares_rules(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn prepare(
    doc: &Document,
    external: &HashMap<usize, String>,
    environment: Option<MediaEnvironment>,
    previous: Option<&StylesheetCache>,
    retain: bool,
    mut meter: Option<&mut CssBudget<'_>>,
    mut transform_meter: Option<&mut CssBudget<'_>>,
) -> Result<ParsedSheets, String> {
    let sources = if let Some(budget) = meter.as_deref_mut() {
        stylesheet_sources_with(doc, external, None, environment, Some(budget))?
    } else if previous.is_some() {
        stylesheet_sources_with(doc, external, None, environment, transform_meter.as_deref_mut())?
    } else {
        stylesheet_sources_with(doc, external, None, environment, None)?
    };
    if let Some(previous) = previous {
        let matched = if let Some(budget) = meter.as_deref_mut() {
            previous.matches(doc, &sources, environment, Some(budget))?
        } else {
            previous.matches(doc, &sources, environment, transform_meter.as_deref_mut())?
        };
        if matched {
            // Cloning the cache copies no source, rule, selector or declaration.
            if let Some(budget) = meter.as_deref_mut() {
                budget.work(1)?;
                budget.copies(std::mem::size_of::<StylesheetCache>())?;
            } else if let Some(budget) = transform_meter.as_deref_mut() {
                budget.work(1)?;
                budget.copies(std::mem::size_of::<StylesheetCache>())?;
            }
            return Ok(ParsedSheets {
                cache: Some(previous.clone()),
                fresh: Vec::new(),
                fresh_candidates: None,
                has_transform: previous.0.has_transform,
                has_hover:previous.0.has_hover,
            });
        }
    }
    let unmetered = meter.is_none() && transform_meter.is_none();
    let mut parsed = parse_sources(doc, sources, environment, retain, meter, transform_meter, |prepared| {
        StylesheetCache(Rc::new(prepared))
    })?;
    // Font discovery is a one-shot cascade. A refused sibling sheet also
    // prevents cache publication. Neither should force a scan of every
    // admitted rule for every element. Keep this optional index local to
    // the pass and leave metered script paths on their existing allowances.
    if unmetered && parsed.fresh.len() >= 64 {
        parsed.fresh_candidates = RuleCandidates::build(&parsed.fresh, None).ok();
    }
    Ok(parsed)
}

fn parse_sources<C>(
    doc: &Document, sources: Vec<SheetCandidate<'_>>, environment: Option<MediaEnvironment>,
    retain: bool, mut meter: Option<&mut CssBudget<'_>>, mut transform_meter: Option<&mut CssBudget<'_>>,
    store: impl FnOnce(PreparedStylesheetCache) -> C,
) -> Result<ParsedSheets<C>, String> {
    // Collection already charged its traversal and any inline copies. Reserve
    // admission and parsing only for sheets supplied to this cascade.
    if let Some(budget) = meter.as_deref_mut() {
        for candidate in &sources {
            if let SheetCandidate::Source(_, source) = candidate {
                budget.source(source.len())?;
            }
        }
    }
    let deadline = meter.as_deref().and_then(CssBudget::deadline)
        .or_else(|| transform_meter.as_deref().and_then(CssBudget::deadline));
    let (sources, errors, _) = admit_stylesheets(doc, sources, deadline)?;
    let mut rules = Vec::new();
    let mut layers = media::Layers::default();
    let mut complete = errors.is_empty();
    let mut has_transform = false;
    let mut has_hover=false;
    for (owner, source) in &sources {
        let first = rules.len();
        match parse_sheet_with_media_inner(
            source,
            &mut rules,
            environment,
            doc.stylesheet_limits.rules,
            meter.as_deref_mut(),
            transform_meter.as_deref_mut(),
            deadline,
            &mut layers,
        ) {
            Err(SheetParseFailure::Budget(error)) => return Err(error),
            Err(_) => complete = false,
            Ok(()) => {}
        }
        for rule in &mut rules[first..] {
            has_hover|=rule.selectors.iter().any(Selector::depends_on_hover);
            for declaration in &mut rule.declarations {
                declaration.stylesheet = Some(*owner);
                has_transform |= matches!(declaration.name.as_str(), "transform" | "translate");
            }
            rule.typed = rule.declarations.iter().map(typed_values::prepare).collect();
            rule.resets = rule.declarations.iter().any(defaulting::concerns);
        }
    }
    layers.finish(&mut rules);
    // Refused or partially parsed source sets never become reusable syntax.
    if !retain || !complete || sources.is_empty() {
        return Ok(ParsedSheets {
            cache: None,
            fresh: rules,
            fresh_candidates: None,
            has_transform,
            has_hover,
        });
    }
    let copied = sources.iter().fold(0usize, |sum, (_, source)| {
        sum.saturating_add(if matches!(source, Cow::Borrowed(_)) {
            source.len()
        } else {
            0
        })
    });
    let storage = sources
        .len()
        .saturating_mul(std::mem::size_of::<SourceKey>())
        .saturating_add(std::mem::size_of::<PreparedStylesheetCache>() + 2 * std::mem::size_of::<usize>())
        .saturating_add(copied);
    if let Some(budget) = meter.as_deref_mut() {
        budget.work(copied.max(1).div_ceil(64))?;
        budget.copies(storage)?;
    } else if let Some(budget) = transform_meter.as_deref_mut() {
        budget.work(copied.max(1).div_ceil(64))?;
        budget.copies(storage)?;
    }
    let mut keys = Vec::new();
    if keys.try_reserve_exact(sources.len()).is_err() {
        return Ok(ParsedSheets {
            cache: None,
            fresh: rules,
            fresh_candidates: None,
            has_transform,
            has_hover,
        });
    }
    for (owner, source) in sources {
        let bytes = match source {
            Cow::Owned(source) => source,
            Cow::Borrowed(source) => {
                let mut copy = String::new();
                if copy.try_reserve_exact(source.len()).is_err() {
                    return Ok(ParsedSheets {
                        cache: None,
                        fresh: rules,
                        fresh_candidates: None,
                        has_transform,
                        has_hover,
                    });
                }
                copy.push_str(source);
                copy
            }
        };
        keys.push(SourceKey { owner, bytes });
    }
    let candidates = if let Some(budget) = meter.as_deref_mut() {
        RuleCandidates::build(&rules, Some(budget))?
    } else {
        RuleCandidates::build(&rules, transform_meter.as_deref_mut())?
    };
    let cache = store(PreparedStylesheetCache {
        sources: keys,
        limits: doc.stylesheet_limits,
        scripting: doc.scripting_enabled,
        environment,
        rules,
        candidates,
        has_transform,
        has_hover,
        faces: Default::default(), counters: std::cell::OnceCell::new(),
    });
    Ok(ParsedSheets {
        cache: Some(cache),
        fresh: Vec::new(),
        fresh_candidates: None,
        has_transform,
        has_hover,
    })
}
