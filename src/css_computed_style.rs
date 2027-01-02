//! Shared, immutable computed-property readback from the rendering cascade.
use super::*;
use std::sync::Arc;

// Preserve availability before inheritance freezes font-relative lengths.
pub(super) fn spacing_source_known(value:&Length,font_known:bool,root_known:bool,font:f32,root:f32,units:glyph_units::Units<'_>)->bool {
    let fonts=match *value {
        Length::Em(number)=>number==0.0||font_known,
        Length::Rem(number)=>number==0.0||root_known,
        Length::Calc(value)=>(value.coefficients[2]==0.0||font_known)&&(value.coefficients[3]==0.0||root_known),
        Length::Math(ref value)=>value.fonts().iter().zip([font_known,root_known]).all(|(used,known)|!used||known),
        _=>true,
    };
    fonts&&sizing_math::resolve_viewport(value.clone(),units).resolve(0.0,font,root).is_some_and(f32::is_finite)
}
pub(super) fn spacing_value(value:&Length,known:bool,style:&Style,environment:Option<MediaEnvironment>)->Option<f32> {
    if !known{return None;}
    sizing_math::resolve_viewport(value.clone(),environment).resolve(0.0,style.font_size,style.root_font_size).filter(|number|number.is_finite())
}



// Retain the computed percentage independently of the eventual image/box size.
pub(super) fn object_position_value(axis:ObjectPosition)->Option<(f32,f32)> {
    let (pixels,percent)=match axis.offset {
        Length::Px(px)=>(px,0.0),
        Length::Percent(percent)=>(0.0,percent),
        Length::Calc(value)=>{
            let c=value.coefficients;
            if c[2..].iter().any(|number|*number!=0.0){return None;}
            (c[0],c[1])
        },
        _=>return None,
    };
    // The renderer stores percent/100 in f32. Convert its shortest decimal
    // representation before scaling so 1.2 does not become 120.00001%.
    // Stack-only formatting keeps snapshot allocation fully budgeted.
    struct Decimal { bytes:[u8;64],length:usize }
    impl std::fmt::Write for Decimal {
        fn write_str(&mut self,value:&str)->std::fmt::Result {
            let end=self.length.checked_add(value.len()).ok_or(std::fmt::Error)?;
            if end>self.bytes.len(){return Err(std::fmt::Error);}
            self.bytes[self.length..end].copy_from_slice(value.as_bytes());self.length=end;Ok(())
        }
    }
    let mut fraction=Decimal{bytes:[0;64],length:0};
    std::fmt::write(&mut fraction,format_args!("{}",axis.fraction)).ok()?;
    let fraction=std::str::from_utf8(&fraction.bytes[..fraction.length]).ok()?.parse::<f64>().ok()?;
    let percent=fraction*100.0+percent as f64;
    if !pixels.is_finite()||!percent.is_finite()||percent.abs()>f32::MAX as f64{return None;}
    Some((pixels,percent as f32))
}

// CSSOM preserves normal; every other resolved line-height is a used px
// value. Inherited lengths retain availability at their defining font, while
// inherited numbers multiply this element's font size.
pub(super) fn line_height_value(style:&Style,font_known:bool)->Option<LineHeight> {
    let value=match style.line_height {
        LineHeight::Normal=>return Some(LineHeight::Normal),
        LineHeight::Factor(number) if number==0.0||font_known=>number*style.font_size,
        LineHeight::Length(Length::Px(value)) if style.line_height_known=>value,
        _=>return None,
    };
    (value.is_finite()&&value>=0.0).then_some(LineHeight::Length(Length::Px(if value==0.0{0.0}else{value})))
}

// Computed indentation retains percentages for its eventual block width.
// Font availability was saved before inherited lengths lost their source.
pub(super) fn text_indent_value(style:&Style,environment:Option<MediaEnvironment>)->Option<TextIndent> {
    if !style.text_indent_known { return None; }
    let length=custom_properties::inherited_layout_length(sizing_math::resolve_viewport(style.text_indent.length.clone(),environment),style);
    let finite=match length {
        Length::Px(value)|Length::Percent(value)=>value.is_finite(),
        Length::Calc(value)=>value.coefficients.iter().all(|number|number.is_finite())&&value.coefficients[2..].iter().all(|number|*number==0.0),
        _=>false,
    };
    finite.then_some(TextIndent{length,..style.text_indent})
}

impl ComputedPresentation {
    /// The computed value of properties with few values, by their CSS name.
    pub(crate) fn text(&self,name:&str)->Option<String> {
        Some(match name {
            "direction"=>if self.rtl{"rtl"}else{"ltr"},
            name if writing_mode::property(name)=>self.writing.text(name),
            "unicode-bidi"=>self.scope.text(),
            "white-space"=>return Some(text_values::whitespace_text(self.white_space,self.white_space_trim)),
            "white-space-trim"=>return Some(self.white_space_trim.text()),
            name if vertical_align::property(name)=>return vertical_align::text(name,(self.baseline.0,self.baseline.1,&self.baseline.2,self.baseline.3)),
            TEXT_TRANSFORM=>return Some(if self.math.auto{"math-auto".into()}else{self.math.transform.text()}),
            name if ruby::property(name)=>self.ruby.text(name),
            name if initial_letter::property(name)=>return self.initial.text(name),
            name if text_decoration::property(name)=>return text_decoration::text(name,(self.decoration.0.as_deref(),&self.decoration.1),self.color),
            name if text_emphasis::property(name)=>return Some(text_emphasis::text(name,self.emphasis.as_deref(),self.color)),
            text_shadow::NAME=>return text_shadow::text(self.shadows.as_deref(),self.color),
            text_overflow::NAME=>return text_overflow::text(self.line_ends.as_deref()),
            "content"=>return Some(generated_content::content_text(self.content.as_deref())),
            "list-style-type"=>return Some(self.list_style.text()),
            name if list_style::property(name)=>return Some(list_style::text(&self.list_marks,name)),
            name if counters::property(name)=>return Some(counters::text(self.counters.as_deref(),name)),
            "quotes"=>return Some(generated_content::quotes_text(&self.quotes)),
            HANGING_PUNCTUATION=>return Some(self.hanging.text()),
            name if text_align::property(name)=>text_align::text(name,(self.align,self.align_end),self.align_last,self.text_justify),
            name if font_settings::property(name)=>return self.font_settings.as_deref().unwrap_or(&FontSettings::default()).text(name),
            _=>return self.font_choice.text(self.italic,name),
        }.into())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ComputedStyleUnavailable;

#[derive(Clone)]
pub(crate) struct ComputedPresentation {pub(super) content:generated_content::Own,pub(super) counters:counters::Own,pub(super) list_style:ListStyle,pub(super) list_marks:list_style::Marks,pub(super) quotes:generated_content::Quotes,pub(super) font_choice:FontChoice,pub(super) font_settings:Option<Arc<FontSettings>>,pub(super) italic:bool,pub rtl:bool,pub(super) writing:Writing,pub(super) scope:DirectionScope,pub(super) align:Align,pub(super) align_end:Option<bool>,pub(super) align_last:LastAlign,pub(super) text_justify:TextJustify,pub(super) hanging:HangingPunctuation,pub(super) ruby:ruby::Ruby,pub(super) decoration:(Option<Arc<text_decoration::TextDecoration>>,text_decoration::Underlining),pub(super) emphasis:Option<Arc<text_emphasis::TextEmphasis>>,pub(super) shadows:text_shadow::Shadows,pub(super) line_ends:text_overflow::TextOverflow,pub(super) initial:initial_letter::InitialLetter,pub(super) math:MathStyle,pub font_weight:u16,pub image_rendering:ImageRendering,pub text_indent:Option<TextIndent>,pub line_height:Option<LineHeight>,pub object_fit:ObjectFit,pub object_position:[Option<(f32,f32)>;2],pub display:&'static str,pub color:u32,pub visible:bool,pub skip_contents:bool,pub pointer_events:PointerEvents,pub float:FloatSide,pub clear:FloatSide,pub z_index:Option<Arc<z_index::Value>>,pub order:order::Value,pub white_space:WhiteSpace,pub(super) white_space_trim:SpaceTrim,pub(super) baseline:(vertical_align::BaselineSource,vertical_align::AlignmentBaseline,vertical_align::BaselineShift,vertical_align::AlignmentBaseline),pub overflow_wrap:OverflowWrap,pub word_break:WordBreak,pub line_break:LineBreak,pub hyphens:Hyphens,pub tab_size:Option<TabSize>,pub word_spacing:Option<f32>,pub letter_spacing:Option<f32>,pub justify_items:Justify,pub justify_self:Justify,pub scroll_margin:[Option<f32>;4],pub scroll_padding:[Option<(f32,f32)>;4]}
pub(super) fn style_display(style: &Style) -> &'static str {
    match (style.display, style.display_alias) {
        (Display::Block | Display::Inline | Display::InlineBlock | Display::Table | Display::TableRowGroup, Some(alias)) if alias != "table-caption" => alias,
        _ => style.display.text(),
    }
}

#[derive(Clone)]
pub(crate) struct ComputedProperties(Arc<Snapshot>, Option<Arc<Made>>);

/// What a layout adds for the boxes of parts of elements.
struct Made {
    opacities: Vec<Option<f64>>,
    /// The styles of the generated boxes, which stand before all others, with
    /// their numbers in lists, and nothing for their texts.
    generated: Vec<Option<(Arc<Style>, i32)>>,
    /// The lines that a layout of a part of the document makes itself.
    lines: Arc<first_line::FirstLines>,
}
struct Snapshot {
    variables: Vec<custom_properties::Variables>,
    eligible: Vec<bool>,
    complete: bool,
    overflows: Vec<Option<Overflow>>,
    positions: Vec<Option<Position>>,
    transforms: Vec<Option<Transform>>,
    individual_translates: HashMap<usize, Option<Transform>>,
    has_transform_geometry: bool,
    canvas_foregrounds: HashMap<usize, u32>,
    opacities: HashMap<usize, Option<f64>>,
    touch_actions: HashMap<usize, Option<TouchAction>>,
    font_sizes: HashMap<usize, Option<f32>>,
    /// One entry per distinct result, and the entry of each element.
    presentation:Vec<ComputedPresentation>,
    slots:Vec<usize>,
    svg_geometry:HashMap<usize,Option<crate::image::SvgStyle>>,
    /// Whether a style has a size from a font.
    sized_by_fonts: bool,
    first_letters: Vec<pseudo_elements::FirstLetter>,
    generated: Vec<generated_content::Generated>,
    replaced: Vec<generated_content::Replaced>,
    /// The numbers of the list items that show one.
    ordinals: HashMap<usize, i32>,
    /// The styles of the page for these numbers.
    counter_styles: Arc<CounterStyles>,
    first_lines: first_line::FirstLines,
}
impl ComputedProperties {
    #[cfg(test)]
    pub(crate) fn shares_snapshot(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        variables: Vec<custom_properties::Variables>,
        eligible: Vec<bool>,
        complete: bool,
        overflows: Vec<Option<Overflow>>,
        positions: Vec<Option<Position>>,
        transforms: Vec<Option<Transform>>,
        has_transform_geometry: bool,
        canvas_foregrounds: HashMap<usize, u32>,
        opacities: HashMap<usize, Option<f64>>,
        touch_actions: HashMap<usize, Option<TouchAction>>,
        font_sizes: HashMap<usize, Option<f32>>,
        presentation:Vec<ComputedPresentation>,
        slots:Vec<usize>,
        svg_geometry:HashMap<usize,Option<crate::image::SvgStyle>>,
    ) -> Self {
        Self(Arc::new(Snapshot {
            variables,
            eligible,
            complete,
            overflows,
            positions,
            transforms,
            individual_translates: HashMap::new(),
            has_transform_geometry,
            canvas_foregrounds,
            opacities,
            touch_actions,
            font_sizes,
            presentation,
            slots,
            svg_geometry,
            sized_by_fonts: false,
            first_letters: Vec::new(),
            generated: Vec::new(),
            replaced: Vec::new(),
            ordinals: HashMap::new(),
            counter_styles: Arc::default(),
            first_lines: first_line::FirstLines::default(),
        }), None)
    }
    pub(crate) fn read(
        &self,
        node: usize,
        name: &str,
    ) -> Result<Option<&str>, ComputedStyleUnavailable> {
        let eligible = self.0.eligible.get(node).ok_or(ComputedStyleUnavailable)?;
        if !eligible {
            return Ok(None);
        }
        if !self.0.complete {
            return Err(ComputedStyleUnavailable);
        }
        self.0
            .variables
            .get(node)
            .ok_or(ComputedStyleUnavailable)?
            .read(name)
    }
    pub(crate) fn read_overflow(
        &self,
        node: usize,
    ) -> Result<Option<Overflow>, ComputedStyleUnavailable> {
        if let Some(opacity) = self.made(node) { return Ok(opacity.map(|_| self.own(node).map_or_else(Overflow::default, |style| style.overflow))); }
        let eligible = self.0.eligible.get(node).ok_or(ComputedStyleUnavailable)?;
        if !eligible {
            return Ok(None);
        }
        if !self.0.complete {
            return Err(ComputedStyleUnavailable);
        }
        self.0
            .overflows
            .get(node)
            .copied()
            .flatten()
            .map(Some)
            .ok_or(ComputedStyleUnavailable)
    }
    pub(crate) fn read_position(
        &self,
        node: usize,
    ) -> Result<Option<Position>, ComputedStyleUnavailable> {
        if let Some(opacity) = self.made(node) { return Ok(opacity.map(|_| self.own(node).map_or(Position::Static, |style| style.position))); }
        let eligible = self.0.eligible.get(node).ok_or(ComputedStyleUnavailable)?;
        if !eligible {
            return Ok(None);
        }
        if !self.0.complete {
            return Err(ComputedStyleUnavailable);
        }
        self.0
            .positions
            .get(node)
            .copied()
            .flatten()
            .map(Some)
            .ok_or(ComputedStyleUnavailable)
    }
    pub(super) fn with_individual_translates(mut self, values: HashMap<usize, Option<Transform>>) -> Self {
        // The cascade has just constructed this unique snapshot; no readback
        // handle exists yet. Move the already funded sparse backing into it.
        Arc::get_mut(&mut self.0).expect("new cascade snapshot is unique").individual_translates = values;
        self
    }
    pub(crate) fn read_translate(&self, node: usize) -> Result<Option<Transform>, ComputedStyleUnavailable> {
        if let Some(opacity) = self.made(node) { return Ok(opacity.map(|_| self.own(node).map_or(Transform::None, |style| style.translate.clone()))); }
        if !*self.0.eligible.get(node).ok_or(ComputedStyleUnavailable)? { return Ok(None); }
        if !self.0.complete { return Err(ComputedStyleUnavailable); }
        self.0.individual_translates.get(&node).cloned().unwrap_or(Some(Transform::None)).map(Some).ok_or(ComputedStyleUnavailable)
    }
    pub(crate) fn read_transform(
        &self,
        node: usize,
    ) -> Result<Option<Transform>, ComputedStyleUnavailable> {
        if let Some(opacity) = self.made(node) { return Ok(opacity.map(|_| self.own(node).map_or(Transform::None, |style| style.transform.clone()))); }
        let eligible = self.0.eligible.get(node).ok_or(ComputedStyleUnavailable)?;
        if !eligible {
            return Ok(None);
        }
        if !self.0.complete {
            return Err(ComputedStyleUnavailable);
        }
        if self.0.transforms.is_empty() {
            return Ok(Some(Transform::None));
        }
        self.0.transforms.get(node).cloned().flatten()
            .map(Some).ok_or(ComputedStyleUnavailable)
    }
    pub(crate) fn read_svg_geometry(&self,node:usize)->Result<Option<&crate::image::SvgStyle>,ComputedStyleUnavailable> {
        if !*self.0.eligible.get(node).ok_or(ComputedStyleUnavailable)? {return Ok(None);}
        if !self.0.complete {return Err(ComputedStyleUnavailable);}
        match self.0.svg_geometry.get(&node) {
            Some(Some(value))=>Ok(Some(value)),Some(None)=>Err(ComputedStyleUnavailable),None=>Ok(None),
        }
    }
    pub(crate) fn has_transform_geometry(&self) -> bool {
        self.0.has_transform_geometry
    }
    pub(crate) fn has_presentation(&self)->bool{self.0.slots.len()==self.0.eligible.len()}
    pub(crate) fn read_presentation(&self,node:usize)->Result<Option<ComputedPresentation>,ComputedStyleUnavailable>{
        if !*self.0.eligible.get(node).ok_or(ComputedStyleUnavailable)?{return Ok(None);}
        if !self.0.complete{return Err(ComputedStyleUnavailable);}
        self.0.slots.get(node).and_then(|&slot|self.0.presentation.get(slot)).cloned().map(Some).ok_or(ComputedStyleUnavailable)
    }
    pub(crate) fn canvas_foreground(&self, node: usize) -> Result<Option<u32>, ComputedStyleUnavailable> {
        if !self.0.complete { return Err(ComputedStyleUnavailable); }
        Ok(self.0.canvas_foregrounds.get(&node).copied())
    }
    pub(crate) fn read_opacity(&self, node: usize) -> Result<Option<f64>, ComputedStyleUnavailable> {
        if let Some(opacity) = self.made(node) { return Ok(opacity); }
        let eligible = self.0.eligible.get(node).ok_or(ComputedStyleUnavailable)?;
        if !eligible { return Ok(None); }
        if !self.0.complete { return Err(ComputedStyleUnavailable); }
        self.0.opacities.get(&node).copied().unwrap_or(Some(1.0))
            .map(Some).ok_or(ComputedStyleUnavailable)
    }
    pub(crate) fn read_font_size(&self,node:usize)->Result<Option<f32>,ComputedStyleUnavailable> {
        if !*self.0.eligible.get(node).ok_or(ComputedStyleUnavailable)? {return Ok(None);}
        if !self.0.complete {return Err(ComputedStyleUnavailable);}
        self.0.font_sizes.get(&node).copied().unwrap_or(Some(INITIAL_FONT_SIZE)).map(Some).ok_or(ComputedStyleUnavailable)
    }
    pub(crate) fn read_touch_action(&self,node:usize)->Result<Option<TouchAction>,ComputedStyleUnavailable> {
        let eligible=*self.0.eligible.get(node).ok_or(ComputedStyleUnavailable)?;
        if !eligible {return Ok(None);}
        if !self.0.complete {return Err(ComputedStyleUnavailable);}
        self.0.touch_actions.get(&node).copied().unwrap_or(Some(TouchAction::AUTO)).map(Some).ok_or(ComputedStyleUnavailable)
    }
    pub(crate) fn is_complete(&self) -> bool { self.0.complete }

    /// Whether other fonts can change these styles.
    pub(crate) fn sized_by_fonts(&self) -> bool { self.0.sized_by_fonts }
    pub(super) fn with_sizes_of_fonts(mut self, sized: bool) -> Self {
        Arc::get_mut(&mut self.0).expect("new computed snapshot is unique").sized_by_fonts = sized;
        self
    }

    /// The first letters that rules style.
    pub(crate) fn first_letters(&self) -> &[pseudo_elements::FirstLetter] { if self.1.is_some() { &[] } else { &self.0.first_letters } }
    /// The boxes before and behind the content of elements. A layout that has
    /// them in its tree already finds none.
    pub(crate) fn generated(&self) -> &[generated_content::Generated] { if self.1.is_some() { &[] } else { &self.0.generated } }
    /// The elements that are pictures of a style sheet.
    pub(crate) fn replaced(&self) -> &[generated_content::Replaced] { if self.1.is_some() { &[] } else { &self.0.replaced } }
    pub(super) fn with_generated(mut self, generated: Vec<generated_content::Generated>, replaced: Vec<generated_content::Replaced>, ordinals: HashMap<usize, i32>, counter_styles: Arc<CounterStyles>) -> Self {
        let own = Arc::get_mut(&mut self.0).expect("new computed snapshot is unique");
        (own.generated, own.replaced, own.ordinals, own.counter_styles) = (generated, replaced, ordinals, counter_styles);
        self
    }
    /// The first lines that rules style.
    pub(crate) fn first_lines(&self) -> Option<&first_line::FirstLines> {
        Some(self.1.as_ref().map_or(&self.0.first_lines, |made| &made.lines)).filter(|found| !found.lines.is_empty())
    }
    pub(super) fn with_first_lines(mut self, lines: first_line::FirstLines) -> Self {
        Arc::get_mut(&mut self.0).expect("new computed snapshot is unique").first_lines = lines;
        self
    }

    /// The same with boxes behind all nodes of the document, which a layout
    /// makes for parts of elements: the opacity of each, and nothing for a text.
    /// `lines` are those that are left for the layouts of parts of the document.
    pub(crate) fn with_boxes(&self, mut opacities: Vec<Option<f64>>, lines: Arc<first_line::FirstLines>) -> Self {
        if let Some(made) = &self.1 { opacities.splice(0..0, made.opacities.iter().copied()); }
        let generated = self.0.generated.iter().flat_map(|made| std::iter::once(Some((made.style.clone(), made.ordinal))).chain(made.parts.iter().map(|_| None))).collect();
        Self(self.0.clone(), Some(Arc::new(Made { opacities, generated, lines })))
    }
    fn own(&self, node: usize) -> Option<&Style> { self.1.as_ref()?.generated.get(node.checked_sub(self.0.eligible.len())?)?.as_ref().map(|own| &*own.0) }
    pub(crate) fn counter_styles(&self) -> &CounterStyles { &self.0.counter_styles }
    /// The number of a list item, or of a box that is one.
    pub(crate) fn ordinal(&self, node: usize) -> i32 {
        let boxed = || self.1.as_ref()?.generated.get(node.checked_sub(self.0.eligible.len())?)?.as_ref().map(|own| own.1);
        self.0.ordinals.get(&node).copied().or_else(boxed).unwrap_or(1)
    }
    fn made(&self, node: usize) -> Option<Option<f64>> { self.1.as_ref()?.opacities.get(node.checked_sub(self.0.eligible.len())?).copied() }
    pub(super) fn with_first_letters(mut self, letters: Vec<pseudo_elements::FirstLetter>) -> Self {
        Arc::get_mut(&mut self.0).expect("new computed snapshot is unique").first_letters = letters;
        self
    }

    pub(crate) fn has_opacity_paint(&self) -> bool {
        !self.0.opacities.is_empty() || self.1.iter().flat_map(|made| made.opacities.iter()).any(|opacity| opacity.is_some_and(|value| value != 1.))
    }
    #[cfg(test)]
    pub(super) fn transform_storage_len(&self) -> usize { self.0.transforms.len() }
}

pub(crate) struct CascadeOutput {
    pub has_hover:bool,
    /// Elements with the same result share one style.
    pub styles: Vec<Arc<Style>>,
    pub computed_properties: ComputedProperties,
    pub stylesheet_cache: Option<StylesheetCache>,
}

/// Borrow the current script job counters, including on an unsuccessful read.
pub(crate) struct CssBudget<'a> {
    host_work: &'a mut usize,
    copy_work: &'a mut usize,
    deadline: Option<Instant>,
    interrupt: Option<crate::javascript::ExecutionInterrupt>,
    next_clock_check: usize,
}

pub(super) fn check_css_deadline(deadline: Option<Instant>) -> Result<(), String> {
    if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
        Err("CSS computation time limit reached.".into())
    } else {
        Ok(())
    }
}

impl<'a> CssBudget<'a> {
    pub(super) fn presentation(&mut self,count:usize)->Result<(),String>{self.work(count)?;self.copies(count.checked_mul(std::mem::size_of::<ComputedPresentation>()).ok_or("Computed presentation backing overflow.")?)}
    pub(super) fn font_size(&mut self,first:bool)->Result<(),String> {
        self.work(1)?;self.copies((if first {6} else {3})*std::mem::size_of::<(usize,Option<f32>)>())
    }
    pub(super) fn touch_action(&mut self,first:bool)->Result<(),String> {
        self.work(1)?;
        self.copies((if first {6} else {3})*std::mem::size_of::<(usize,Option<TouchAction>)>())
    }
    pub(super) fn opacity(&mut self, first: bool) -> Result<(), String> {
        // Sparse hash buckets/control bytes, including the first allocation.
        let entries = if first { 6 } else { 3 };
        self.work(1)?;
        self.copies(entries * std::mem::size_of::<(usize, Option<f64>)>())
    }
    pub(super) fn canvas_foreground(&mut self, first: bool) -> Result<(), String> {
        // Include sparse hash buckets, their control bytes, and initial capacity.
        let entries = if first { 6 } else { 3 };
        self.work(1)?;
        self.copies(entries * std::mem::size_of::<(usize, u32)>())
    }

    pub(crate) fn new(host_work: &'a mut usize, copy_work: &'a mut usize) -> Self {
        let next_clock_check = *host_work;
        Self {
            host_work,
            copy_work,
            deadline: None,
            interrupt: None,
            next_clock_check,
        }
    }

    pub(crate) fn with_deadline(mut self, deadline: Option<Instant>) -> Self {
        self.deadline = deadline;
        self
    }

    pub(crate) fn with_interrupt(mut self, interrupt: Option<crate::javascript::ExecutionInterrupt>) -> Self {
        self.interrupt = interrupt;
        self
    }

    pub(crate) fn interrupt(&self) -> Option<&crate::javascript::ExecutionInterrupt> {
        self.interrupt.as_ref()
    }

    pub(super) fn check_execution(&self) -> Result<(), String> {
        if self.interrupt().is_some_and(|signal| signal.is_cancelled()) {
            return Err("Script execution cancelled.".into());
        }
        check_css_deadline(self.deadline)
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    pub(crate) fn work(&mut self, amount: usize) -> Result<(), String> {
        match self.host_work.checked_sub(amount) {
            Some(left) => {
                *self.host_work = left;
                if (self.deadline.is_some() || self.interrupt.is_some()) && left <= self.next_clock_check {
                    self.check_execution()?;
                    self.next_clock_check = left.saturating_sub(4096);
                }
                Ok(())
            }
            None => {
                *self.host_work = 0;
                Err("CSS computation work limit reached.".into())
            }
        }
    }
    pub(crate) fn copies(&mut self, amount: usize) -> Result<(), String> {
        match self.copy_work.checked_sub(amount) {
            Some(left) => {
                *self.copy_work = left;
                Ok(())
            }
            None => {
                *self.copy_work = 0;
                Err("CSS computation copy limit reached.".into())
            }
        }
    }
    pub(crate) fn remaining_work(&self) -> usize {
        *self.host_work
    }

    pub(crate) fn remaining_copies(&self) -> usize {
        *self.copy_work
    }

    // Parsing is finite: selectors have at most 16 alternatives / 12 parts,
    // custom syntax has at most 32 nested fallback levels, and the length of a
    // declaration is bounded. One parsing work unit covers at most 64 inspected
    // bytes; reserve 512 such passes plus 64 copied/allocated bytes per input
    // byte before admission and parsing. This
    // covers both admission and parse passes, token validation and their Vec /
    // String storage; selector matching and variable expansion are charged
    // separately below. Refused complete sources pay for inspection too.
    pub(crate) fn source(&mut self, bytes: usize) -> Result<(), String> {
        self.work(bytes.max(1).div_ceil(SOURCE_WORK_CHUNK).saturating_mul(SOURCE_WORK_PER_CHUNK))?;
        self.copies(bytes.saturating_mul(64))
    }
    pub(super) fn document_structure(&mut self, doc: &Document) -> Result<(), String> {
        self.work(doc.nodes.len().saturating_mul(12))?;
        self.copies(doc.nodes.len().saturating_mul(
            std::mem::size_of::<Style>()
                + 128
                + std::mem::size_of::<Option<Position>>()
                + std::mem::size_of::<bool>(),
        ))?;
        for node in &doc.nodes {
            self.work(node.children.len())?;
            if let NodeKind::Element { attrs, .. } = &node.kind {
                self.work(attrs.len())?;
                for attr in attrs {
                    self.work(
                        attr.name
                            .bytes()
                            .saturating_add(attr.value.len())
                            .max(1)
                            .div_ceil(64),
                    )?;
                }
            }
        }
        Ok(())
    }
    pub(super) fn parent(&mut self, parent: &Style) -> Result<(), String> {
        let bytes = parent
            .font_families
            .iter()
            .fold(0usize, |n, family| {
                n.saturating_add(family.bytes())
            })
            .saturating_add(
                parent
                    .background_image
                    .as_ref()
                    .map_or(0, |image| image.url.len()),
            );
        self.work(bytes.max(1).div_ceil(64))?;
        self.copies(bytes.saturating_mul(3))
    }
    pub(super) fn variables<T>(
        &mut self,
        budget: &mut custom_properties::Budget,
        run: impl FnOnce(&mut custom_properties::Budget) -> T,
    ) -> Result<T, String> {
        let old = budget.remaining();
        let job_work = *self.host_work;
        let job_copies = *self.copy_work;
        let mut operation = budget.operation(job_work, job_copies);
        let result = run(&mut operation);
        let (work, copies, failed_work, failed_copies) = operation.usage();
        self.work(work)?;
        self.copies(copies)?;
        budget.commit_operation(&operation);
        // Preserve the renderer's independent finite allowance. Failed work
        // does not fabricate copy usage, and a successful exact debit is valid.
        if failed_work && job_work <= old.0 || failed_copies && job_copies <= old.1 {
            return Err("CSS computation job limit reached.".into());
        }
        Ok(result)
    }
}
