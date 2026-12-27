//! Permissions Policy decisions over caller-owned document origins.
//! Feature support and permission grants remain separate from policy.
#![allow(dead_code)]

#[path = "permissions_policy_fields.rs"]
mod fields;
#[path = "permissions_policy_origin.rs"]
pub mod origin;

use fields::Item;
use origin::{Allowlist, Origin};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Size, Depth, Work, Cancelled, Registry, Syntax,
}

pub type Result<T> = std::result::Result<T, Error>;

pub struct Budget<'a> {
    pub bytes: usize,
    pub depth: usize,
    pub work: usize,
    pub stop: &'a mut dyn FnMut() -> bool,
}

impl Budget<'_> {
    fn spend(&mut self, amount: usize) -> Result<()> {
        if (self.stop)() { return Err(Error::Cancelled); }
        self.work = self.work.checked_sub(amount).ok_or(Error::Work)?;
        Ok(())
    }

    fn input(&mut self, amount: usize) -> Result<()> {
        self.bytes = self.bytes.checked_sub(amount).ok_or(Error::Size)?;
        self.spend(amount.saturating_add(1))
    }

    fn depth(&self, amount: usize) -> Result<()> {
        if amount > self.depth { Err(Error::Depth) } else { Ok(()) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefaultList { All, SameOrigin }

pub struct Features {
    order: Vec<String>,
    defaults: HashMap<String, DefaultList>,
}

impl Features {
    pub fn new(entries: &[(&str, DefaultList)], budget: &mut Budget<'_>) -> Result<Self> {
        let mut order = Vec::new();
        let mut defaults = HashMap::new();
        budget.spend(1)?;
        for &(name, default) in entries {
            budget.input(name.len())?;
            if !name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                || !name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()
                    || b"-_.*".contains(&b))
                || defaults.insert(name.to_owned(), default).is_some()
            {
                return Err(Error::Registry);
            }
            order.push(name.to_owned());
        }
        Ok(Self { order, defaults })
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.order.iter().map(|s| s.as_str())
    }
}

#[derive(Default, Debug)]
pub struct Declared {
    entries: Vec<(String, Allowlist)>,
    endpoints: Vec<(String, String)>,
}

impl Declared {
    pub fn get(&self, name: &str, budget: &mut Budget<'_>) -> Result<Option<&Allowlist>> {
        budget.spend(1)?;
        for (key, list) in &self.entries {
            budget.spend(1 + key.len().min(name.len()))?;
            if key == name { return Ok(Some(list)); }
        }
        Ok(None)
    }

    pub fn endpoint(&self, name: &str, budget: &mut Budget<'_>) -> Result<Option<&str>> {
        budget.spend(1)?;
        for (key, value) in &self.endpoints {
            budget.spend(1 + key.len().min(name.len()))?;
            if key == name { return Ok(Some(value)); }
        }
        Ok(None)
    }

    /// Supply each field value separately, in response order.
    pub fn header(features: &Features, lines: &[&[u8]], origin: &Origin,
        budget: &mut Budget<'_>) -> Result<Self>
    {
        budget.input(origin.bytes())?;
        let mut result = Self::default();
        for (key, member) in fields::parse(lines, budget)? {
            budget.spend(1 + key.len())?;
            if !features.defaults.contains_key(&key) { continue; }
            let mut list = Allowlist::default();
            let mut accepted = member.list;
            for item in member.items {
                budget.spend(1)?;
                match item {
                    Item::Token(token) if token == "*" => {
                        list = Allowlist::all();
                        accepted = true;
                        break;
                    }
                    Item::Token(token) if token == "self" => {
                        budget.spend(origin.bytes())?;
                        list.own = Some(origin.clone());
                        accepted = true;
                    }
                    Item::Text(s) => accepted |= list.append(&s, budget)?,
                    _ => {}
                }
            }
            if accepted {
                if let Some(endpoint) = member.endpoint {
                    result.endpoints.push((key.clone(), endpoint));
                }
                result.entries.push((key, list));
            }
        }
        Ok(result)
    }

    pub fn attributes(features: &Features, owner: &Origin, frame: &Frame<'_>,
        budget: &mut Budget<'_>) -> Result<Self>
    {
        let mut result = Self::default();
        budget.spend(1)?;
        if !frame.iframe { return Ok(result); }
        let value = frame.allow.unwrap_or("");
        budget.input(value.len())?;
        budget.input(owner.bytes())?;
        if let Some(src) = frame.declared { budget.input(src.bytes())?; }
        let mut seen = HashSet::new();
        for part in value.split(';') {
            budget.spend(1)?;
            let mut fields = part.split_ascii_whitespace();
            let Some(name) = fields.next() else { continue };
            if !features.defaults.contains_key(name) || !seen.insert(name) { continue; }
            budget.depth(1)?;
            let mut list = Allowlist::default();
            let mut empty = true;
            for field in fields {
                budget.depth(2)?;
                budget.spend(1 + field.len())?;
                empty = false;
                if field == "*" {
                    list = Allowlist::all();
                    break;
                } else if field.eq_ignore_ascii_case("'self'") {
                    budget.spend(owner.bytes())?;
                    list.own = Some(owner.clone());
                } else if field.eq_ignore_ascii_case("'src'") {
                    budget.spend(frame.declared.map_or(0, Origin::bytes))?;
                    list.src = frame.declared.cloned();
                } else if let Some(text) = Origin::network(field).and_then(|o| o.serialize()) {
                    list.append(&text, budget)?;
                }
            }
            if empty {
                budget.spend(frame.declared.map_or(0, Origin::bytes))?;
                list.src = frame.declared.cloned();
            }
            result.entries.push((name.to_owned(), list));
        }
        if frame.allow_fullscreen && features.defaults.contains_key("fullscreen")
            && !seen.contains("fullscreen")
        {
            result.entries.push(("fullscreen".into(), Allowlist::all()));
        }
        Ok(result)
    }
}

pub struct Frame<'a> {
    pub iframe: bool,
    pub allow: Option<&'a str>,
    pub allow_fullscreen: bool,
    /// Captured before redirects, after sandbox and srcdoc processing.
    pub declared: Option<&'a Origin>,
}

#[derive(Default)]
pub struct Response<'a> {
    pub enforcement: &'a [&'a [u8]],
    pub report_only: &'a [&'a [u8]],
}

#[derive(Debug)]
pub struct Policy {
    inherited: HashMap<String, bool>,
    pub declared: Declared,
}

impl Policy {
    fn construct(mut declared: Declared, inherited: HashMap<String, bool>) -> Self {
        declared.entries.retain(|(key, _)| inherited.get(key) == Some(&true));
        Self { inherited, declared }
    }

    /// The inheritance query lets an absent declaration pass. The document
    /// check instead supplies the registered default for that same absence.
    fn permits(&self, name: &str, requested: &Origin, fallback: bool, budget: &mut Budget<'_>)
        -> Result<bool>
    {
        budget.spend(1 + name.len())?;
        if self.inherited.get(name) != Some(&true) { return Ok(false); }
        match self.declared.get(name, budget)? {
            Some(list) => list.matches(requested, budget),
            None => Ok(fallback),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disposition { Enforce, Report }

#[derive(Debug, PartialEq, Eq)]
pub struct Decision<'a> {
    pub enabled: bool,
    pub violation: Option<(Disposition, Option<&'a str>)>,
}

pub struct Document<'a> {
    features: &'a Features,
    origin: Origin,
    enforcement: Policy,
    report_only: Policy,
}

impl<'a> Document<'a> {
    pub fn top(features: &'a Features, origin: Origin, response: Response<'_>,
        budget: &mut Budget<'_>) -> Result<Self>
    {
        budget.input(origin.bytes())?;
        let mut inherited = HashMap::new();
        for key in features.names() {
            budget.spend(1 + key.len())?;
            inherited.insert(key.to_owned(), true);
        }
        Self::create(features, origin, inherited, response, budget)
    }

    fn create(features: &'a Features, origin: Origin, inherited: HashMap<String, bool>,
        response: Response<'_>, budget: &mut Budget<'_>) -> Result<Self>
    {
        let enforce = Declared::header(features, response.enforcement, &origin, budget)?;
        let report = Declared::header(features, response.report_only, &origin, budget)?;
        // Both response policies start from the same enforcement inheritance.
        let enforcement = Policy::construct(enforce, inherited.clone());
        let report_only = Policy::construct(report, inherited);
        Ok(Self { features, origin, enforcement, report_only })
    }

    pub fn policy(&self, report_only: bool) -> &Policy {
        if report_only { &self.report_only } else { &self.enforcement }
    }

    fn default_for(&self, name: &str, origin: &Origin) -> bool {
        match self.features.defaults.get(name) {
            Some(DefaultList::All) => true,
            Some(DefaultList::SameOrigin) => origin.same(&self.origin),
            None => false,
        }
    }

    pub fn inherited_for(&self, name: &str, container: &Declared, child: &Origin,
        report_only: bool, budget: &mut Budget<'_>) -> Result<bool>
    {
        let policy = self.policy(report_only);
        budget.spend(child.bytes() + self.origin.bytes())?;
        if !policy.permits(name, &self.origin, true, budget)?
            || !policy.permits(name, child, true, budget)?
        {
            return Ok(false);
        }
        match container.get(name, budget)? {
            Some(list) => list.matches(child, budget),
            None => Ok(self.default_for(name, child)),
        }
    }

    fn inheritance(&self, frame: &Frame<'_>, child: &Origin, budget: &mut Budget<'_>)
        -> Result<HashMap<String, bool>>
    {
        let container = Declared::attributes(self.features, &self.origin, frame, budget)?;
        let mut inherited = HashMap::new();
        for key in self.features.names() {
            let enabled = self.inherited_for(key, &container, child, false, budget)?;
            inherited.insert(key.into(), enabled);
        }
        Ok(inherited)
    }

    /// Inspect only the embedding document and its element attributes.
    pub fn frame_policy(&self, frame: &Frame<'_>, budget: &mut Budget<'_>) -> Result<Policy> {
        let child = frame.declared.unwrap_or(&self.origin);
        Ok(Policy::construct(Declared::default(), self.inheritance(frame, child, budget)?))
    }

    pub fn child(&self, frame: &Frame<'_>, origin: Origin, response: Response<'_>,
        budget: &mut Budget<'_>) -> Result<Self>
    {
        budget.input(origin.bytes())?;
        let inherited = self.inheritance(frame, &origin, budget)?;
        Self::create(self.features, origin, inherited, response, budget)
    }

    pub fn decide(&self, feature: &str, requested: &Origin, report: bool,
        budget: &mut Budget<'_>) -> Result<Decision<'_>>
    {
        budget.input(feature.len())?;
        budget.input(requested.bytes())?;
        if !self.features.defaults.contains_key(feature) {
            return Ok(Decision { enabled: false, violation: None });
        }
        let fallback = self.default_for(feature, requested);
        let enabled = self.enforcement.permits(feature, requested, fallback, budget)?;
        let observing = self.report_only.permits(feature, requested, fallback, budget)?;
        let violation = if !report {
            None
        } else if !enabled {
            Some((Disposition::Enforce, self.enforcement.declared.endpoint(feature, budget)?))
        } else if !observing {
            Some((Disposition::Report, self.report_only.declared.endpoint(feature, budget)?))
        } else {
            None
        };
        Ok(Decision { enabled, violation })
    }

    pub fn enabled(&self, feature: &str, requested: &Origin, budget: &mut Budget<'_>) -> Result<bool> {
        Ok(self.decide(feature, requested, false, budget)?.enabled)
    }
}

/// A native reporting input. The document owner retains the settings and
/// decides how to queue a report. A missing attribute differs from an empty one.
pub enum Violation<'a> {
    Actual,
    Potential { allow: Option<&'a str>, src: Option<&'a str> },
}

pub struct Report<'a> {
    pub feature: &'a str,
    pub disposition: Disposition,
    pub endpoint: Option<&'a str>,
    pub violation: Violation<'a>,
}

impl Report<'_> {
    pub fn kind(&self) -> &'static str {
        match self.violation {
            Violation::Actual => "permissions-policy-violation",
            Violation::Potential { .. } => "potential-permissions-policy-violation",
        }
    }

    pub fn disposition_name(&self) -> &'static str {
        match self.disposition {
            Disposition::Enforce => "enforce",
            Disposition::Report => "report",
        }
    }
}

impl Document<'_> {
    pub fn potential<'a>(&'a self, frame: &Frame<'a>, src: Option<&'a str>, budget: &mut Budget<'_>)
        -> Result<Vec<Report<'a>>>
    {
        budget.input(src.map_or(0, str::len))?;
        let mut reports = Vec::new();
        if !frame.iframe { return Ok(reports); }
        let target = frame.declared.unwrap_or(&self.origin);
        let container = Declared::attributes(self.features, &self.origin, frame, budget)?;
        for feature in self.features.names() {
            for report_only in [false, true] {
                if !self.inherited_for(feature, &container, target, report_only, budget)? {
                    let disposition = if report_only { Disposition::Report } else { Disposition::Enforce };
                    reports.push(Report {
                        feature, disposition,
                        endpoint: self.policy(report_only).declared.endpoint(feature, budget)?,
                        violation: Violation::Potential { allow: frame.allow, src },
                    });
                    break;
                }
            }
        }
        Ok(reports)
    }
}

/// Pass a client document only for a Window. Unknown and non-Window
/// clients cannot use a policy-controlled request feature.
pub fn request<'a>(window: Option<&'a Document<'_>>, name: &'a str, origin: &Origin,
    budget: &mut Budget<'_>) -> Result<(bool, Option<Report<'a>>)>
{
    budget.spend(1)?;
    let Some(document) = window else { return Ok((false, None)) };
    let decision = document.decide(name, origin, true, budget)?;
    Ok((decision.enabled, decision.violation.map(|(disposition, endpoint)| Report {
        feature: name, disposition, endpoint, violation: Violation::Actual,
    })))
}

#[cfg(test)]
#[path = "permissions_policy_tests.rs"]
mod tests;
