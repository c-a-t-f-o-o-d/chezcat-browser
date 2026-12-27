//! What CSS.supports() answers, which is what style sheets go by too.
//! https://drafts.csswg.org/css-conditional-3/#dom-css-supports
use super::*;
use crate::css::{supports::{self, Feature}, syntax};

impl Bridge<'_> {
    pub(super) fn css_supports(&mut self, text: &str, value: Option<&str>) -> Result<bool, String> {
        self.state.work(1 + text.len().saturating_add(value.map_or(0, str::len)).saturating_mul(8))?;
        self.state.copies(text.len().saturating_add(value.map_or(0, str::len)).saturating_mul(3))?;
        match value {
            // A priority is no part of the value here.
            Some(value) => {
                let value = syntax::given(value);
                Ok(!syntax::priority(&value).1 && self.css_feature(Feature::Declaration(text, &value))?)
            }
            None => Ok(supports::holds(&syntax::given(text), &mut |feature| self.css_feature(feature))?
                || supports::holds(&syntax::given(&format!("({text})")), &mut |feature| self.css_feature(feature))?),
        }
    }

    fn css_feature(&mut self, feature: Feature<'_>) -> Result<bool, String> {
        let cost = feature.bytes().saturating_mul(128).saturating_add(4096);
        self.state.work(cost)?;
        self.state.copies(cost)?;
        Ok(feature.supported())
    }
}

#[cfg(test)]
#[path = "script_css_supports_tests.rs"]
mod tests;
