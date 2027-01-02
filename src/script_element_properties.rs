//! Ordinary element properties and reserved native interface names.
//! Custom keys use VM descriptors; native interfaces keep host routing.
//! Absent shadow-tree and markup APIs leave room for author descriptors.
//! https://dom.spec.whatwg.org/#interface-element
//! https://html.spec.whatwg.org/multipage/dom.html#htmlelement
use super::*;
fn common_property(name: &str) -> bool {
    matches!(name,
        "constructor" | "__proto__" | "toString" | "toLocaleString" | "valueOf" | "prototype"
        | "setCapture" | "releaseCapture" | "nodeType" | "nodeName" | "baseURI" | "isConnected"
        | "ownerDocument" | "parentNode" | "parentElement" | "childNodes" | "firstChild"
        | "lastChild" | "previousSibling" | "nextSibling" | "nodeValue" | "textContent"
        | "getRootNode" | "hasChildNodes" | "normalize" | "cloneNode" | "isEqualNode" | "isSameNode"
        | "compareDocumentPosition" | "contains" | "lookupPrefix" | "lookupNamespaceURI"
        | "isDefaultNamespace" | "insertBefore" | "appendChild" | "replaceChild" | "removeChild"
        | "addEventListener" | "removeEventListener" | "dispatchEvent" | "namespaceURI" | "prefix"
        | "localName" | "tagName" | "id" | "className" | "classList" | "assignedSlot"
        | "attributes" | "setAttributeNode" | "setAttributeNodeNS" | "removeAttributeNode"
        | "innerHTML" | "outerHTML" | "matches" | "webkitMatchesSelector" | "closest"
        | "getElementsByTagName" | "getElementsByTagNameNS" | "getElementsByClassName"
        | "querySelector" | "querySelectorAll" | "children" | "firstElementChild"
        | "lastElementChild" | "childElementCount" | "previousElementSibling" | "nextElementSibling"
        | "before" | "after" | "replaceWith" | "remove" | "prepend" | "append" | "replaceChildren"
        | "insertAdjacentHTML" | "insertAdjacentText" | "insertAdjacentElement"
        | "getBoundingClientRect" | "getClientRects" | "getBoxQuads" | "getAnimations" | "animate"
        | "checkVisibility" | "scrollTop" | "scrollLeft" | "scrollWidth" | "scrollHeight"
        | "clientTop" | "clientLeft" | "clientWidth" | "clientHeight" | "scroll" | "scrollTo"
        | "scrollBy" | "scrollIntoView" | "offsetParent" | "offsetTop" | "offsetLeft"
        | "offsetWidth" | "offsetHeight" | "setPointerCapture" | "releasePointerCapture"
        | "hasPointerCapture" | "requestPointerLock" | "title" | "lang" | "translate" | "dir"
        | "hidden" | "inert" | "accessKey" | "accessKeyLabel" | "autocapitalize" | "autocorrect"
        | "autofocus" | "tabIndex" | "contentEditable" | "isContentEditable" | "enterKeyHint"
        | "inputMode" | "draggable" | "spellcheck" | "writingSuggestions" | "nonce" | "style"
        | "attributeStyleMap" | "computedStyleMap" | "dataset" | "click"
        | "focus" | "blur" | "popover" | "showPopover" | "hidePopover" | "togglePopover"
        | "headingOffset" | "headingReset" | "part"
    ) || script_interface_tables::describes("Element", name)
}

/// Common names that belong to `HTMLElement`, so that elements of other
/// namespaces do not have them.
/// https://html.spec.whatwg.org/multipage/dom.html#htmlelement
fn html_member(name: &str) -> bool {
    matches!(name,
        "offsetParent" | "offsetTop" | "offsetLeft" | "offsetWidth" | "offsetHeight" | "title" | "lang" | "translate" | "dir"
        | "hidden" | "inert" | "accessKey" | "accessKeyLabel" | "autocapitalize" | "autocorrect" | "contentEditable"
        | "isContentEditable" | "enterKeyHint" | "inputMode" | "draggable" | "spellcheck" | "writingSuggestions" | "click"
        | "popover" | "showPopover" | "hidePopover" | "togglePopover" | "headingOffset" | "headingReset"
    )
}

/// Common names that HTML, SVG and MathML elements have and others do not.
/// https://html.spec.whatwg.org/multipage/dom.html#htmlorsvgelement
fn drawn_member(name: &str) -> bool {
    matches!(name, "style" | "attributeStyleMap" | "dataset" | "nonce" | "autofocus" | "tabIndex" | "focus" | "blur") || handlers_property(name)
}

fn handlers_property(name: &str) -> bool {
    matches!(name,
        "onabort" | "onauxclick" | "onbeforeinput" | "onbeforematch" | "onbeforetoggle" | "onblur"
        | "oncancel" | "oncanplay" | "oncanplaythrough" | "onchange" | "onclick" | "onclose"
        | "oncommand" | "oncontextlost" | "oncontextmenu" | "oncontextrestored" | "oncopy"
        | "oncuechange" | "oncut" | "ondblclick" | "ondrag" | "ondragend" | "ondragenter"
        | "ondragleave" | "ondragover" | "ondragstart" | "ondrop" | "ondurationchange" | "onemptied"
        | "onended" | "onerror" | "onfocus" | "onformdata" | "oninput" | "oninvalid" | "onkeydown"
        | "onkeypress" | "onkeyup" | "onload" | "onloadeddata" | "onloadedmetadata" | "onloadstart"
        | "onmousedown" | "onmouseenter" | "onmouseleave" | "onmousemove" | "onmouseout"
        | "onmouseover" | "onmouseup" | "onpaste" | "onpause" | "onplay" | "onplaying"
        | "onprogress" | "onratechange" | "onreset" | "onresize" | "onscroll" | "onscrollend"
        | "onsecuritypolicyviolation" | "onseeked" | "onseeking" | "onselect" | "onselectionchange"
        | "onselectstart" | "onslotchange" | "onstalled" | "onsubmit" | "onsuspend" | "ontimeupdate"
        | "ontoggle" | "onvolumechange" | "onwaiting" | "onwheel" | "onanimationcancel"
        | "onanimationend" | "onanimationiteration" | "onanimationstart" | "ontransitioncancel"
        | "ontransitionend" | "ontransitionrun" | "ontransitionstart" | "ongotpointercapture"
        | "onlostpointercapture" | "onpointercancel" | "onpointerdown" | "onpointerenter"
        | "onpointerleave" | "onpointermove" | "onpointerout" | "onpointerover"
        | "onpointerrawupdate" | "onpointerup" | "ontouchcancel" | "ontouchend" | "ontouchmove"
        | "ontouchstart" | "onfullscreenchange" | "onfullscreenerror" | "onwebkitanimationend"
        | "onwebkitanimationiteration" | "onwebkitanimationstart" | "onwebkittransitionend"
    )
}

fn aria_property(name: &str) -> bool {
    matches!(name,
        "role" | "ariaAtomic" | "ariaAutoComplete" | "ariaBrailleLabel"
        | "ariaBrailleRoleDescription" | "ariaBusy" | "ariaChecked" | "ariaColCount"
        | "ariaColIndex" | "ariaColIndexText" | "ariaColSpan" | "ariaControlsElements"
        | "ariaCurrent" | "ariaDescribedByElements" | "ariaDescription" | "ariaDetailsElements"
        | "ariaDisabled" | "ariaErrorMessageElements" | "ariaExpanded" | "ariaFlowToElements"
        | "ariaHasPopup" | "ariaHidden" | "ariaInvalid" | "ariaKeyShortcuts" | "ariaLabel"
        | "ariaLabelledByElements" | "ariaLevel" | "ariaLive" | "ariaModal" | "ariaMultiLine"
        | "ariaMultiSelectable" | "ariaOrientation" | "ariaOwnsElements" | "ariaPlaceholder"
        | "ariaPosInSet" | "ariaPressed" | "ariaReadOnly" | "ariaRelevant" | "ariaRequired"
        | "ariaRoleDescription" | "ariaRowCount" | "ariaRowIndex" | "ariaRowIndexText"
        | "ariaRowSpan" | "ariaSelected" | "ariaSetSize" | "ariaSort" | "ariaValueMax"
        | "ariaValueMin" | "ariaValueNow" | "ariaValueText" | "ariaActiveDescendantElement"
        | "ariaNotify"
    )
}

const URL: &str = "href origin protocol username password host hostname port pathname search hash target download ping rel relList hreflang type referrerPolicy";
const VALIDATION: &str = "form name type value disabled willValidate validity validationMessage labels checkValidity reportValidity setCustomValidity";
const EDITING: &str = "defaultValue value selectionDirection selectionEnd selectionStart select setRangeText setSelectionRange maxLength minLength placeholder readOnly required autocomplete dirName";
pub(super) fn ordinary_interface_member(name: &str) -> bool {
    matches!(name, "toString" | "constructor" | "__proto__")
}

fn contains(names: &str, name: &str) -> bool {
    names
        .split_ascii_whitespace()
        .any(|candidate| candidate == name)
}
fn specific(tag: &str) -> &'static str {
    match tag {
        "html" => "version",
        "head" => "profile",
        "body" => "text link vLink aLink bgColor background onafterprint onbeforeprint onbeforeunload onhashchange onlanguagechange onmessage onmessageerror onoffline ononline onpagehide onpagereveal onpageshow onpageswap onpopstate onrejectionhandled onstorage onunhandledrejection onunload",
        "iframe" => "src srcdoc sandbox contentWindow contentDocument referrerPolicy allow allowFullscreen credentialless loading name width height align frameBorder longDesc marginHeight marginWidth scrolling csp browsingTopics privateToken featurePolicy getSVGDocument",
        "img" => "alt src srcset sizes crossOrigin useMap isMap width height naturalWidth naturalHeight complete currentSrc referrerPolicy decoding loading fetchPriority decode name lowsrc longDesc align hspace vspace border",
        "canvas" => "width height getContext toDataURL toBlob transferControlToOffscreen",
        "a" => "text coords charset name rev shape",
        "area" => "alt coords shape noHref",
        "input" => "accept alt capture checked defaultChecked files height width src indeterminate list max min multiple pattern size step valueAsDate valueAsNumber useMap webkitdirectory webkitEntries stepDown stepUp showPicker formAction formEnctype formMethod formNoValidate formTarget popoverTargetElement popoverTargetAction alpha colorSpace align",
        "button" => "formAction formEnctype formMethod formNoValidate formTarget popoverTargetElement popoverTargetAction command commandForElement",
        "form" => "acceptCharset action autocomplete enctype encoding method name noValidate target rel relList elements length submit requestSubmit reset checkValidity reportValidity",
        "label" => "control form htmlFor",
        "textarea" => "cols rows wrap textLength",
        "script" => "src type noModule async defer crossOrigin text integrity referrerPolicy blocking fetchPriority charset event htmlFor readyState",
        "link" => "disabled href crossOrigin rel relList media hreflang type as referrerPolicy sizes imageSrcset imageSizes integrity blocking fetchPriority color charset rev target sheet",
        "style" => "disabled media type sheet blocking",
        "meta" => "name httpEquiv content media charset scheme",
        "title" => "text",
        "base" => "href target",
        "ol" => "reversed start type compact",
        "ul" => "type compact",
        "li" => "value type",
        "dl" => "compact",
        "blockquote" => "cite",
        "p"|"div"|"h1"|"h2"|"h3"|"h4"|"h5"|"h6" => "align",
        "br" => "clear",
        "hr" => "align color noShade size width",
        "pre"|"listing"|"xmp" => "width",
        _=>"",
    }
}
impl Bridge<'_> {
    // Live element names are native data, unlike nodeName on Node.prototype.
    // Forms and adopted nodes continue through their dedicated lookup paths.
    pub(super) fn direct_element_name(&self, object: u32, name: &str) -> bool {
        matches!(name, "localName" | "namespaceURI" | "prefix" | "tagName")
            && self.element_expando_receiver(object)
            && self.inert_interface(object).is_none()
    }

    pub(super) fn concrete_html_interface(&self, object: u32) -> Option<&'static str> {
        if let Some(name) = self.frame_concrete_html_interface(object) {
            return Some(name);
        }
        let node = node_index(object)?;
        if !self.class_list_element_receiver(object) || !self.html_class_element(node) {
            return None;
        }
        crate::javascript::ordinary_html_interface(tag(self.doc, node))
    }

    pub(super) fn element_expando_receiver(&self, object: u32) -> bool {
        self.html_element_expando_receiver(object)
            || self.attr_element_receiver(object) && node_index(object).is_some_and(|node|
                matches!(self.doc.nodes[node].namespace, crate::html::Namespace::Svg | crate::html::Namespace::Other))
    }

    pub(super) fn html_element_expando_receiver(&self, object: u32) -> bool {
        // Form named properties have their own lookup semantics. An iframe
        // element belongs to this document independently of its child context.
        self.class_list_element_receiver(object) && !self.form_receiver(object)
    }

    pub(super) fn style_interface_receiver(&self,object:u32,svg:bool)->bool {
        if svg {
            self.attr_element_receiver(object)&&node_index(object).is_some_and(|node|self.doc.nodes[node].namespace==crate::html::Namespace::Svg)
                ||self.inert_interface(object)==Some("SVGElement")
        }else{self.html_reflection_receiver(object)&&self.inert_node_type(object).is_none()}
    }
    pub(super) fn html_element_receiver(&self, object: u32) -> bool {
        self.class_list_element_receiver(object)
            || self.frame_concrete_html_interface(object).is_some() || self.frame_node_interface(object)==Some("HTMLElement")
    }

    /// Whether an element lacks a member because of its namespace.
    pub(super) fn foreign_to_element(&self, object: u32, name: &str) -> bool {
        node_index(object).filter(|&node| self.attr_element_receiver(object) && self.doc.nodes[node].namespace.is_known()).is_some_and(|node| {
            let node = &self.doc.nodes[node];
            node.namespace != crate::html::Namespace::Html && (html_member(name)
                || node.namespace == crate::html::Namespace::Other && !crate::html::is_mathml(node) && drawn_member(name))
        })
    }

    pub(super) fn element_native_property(&self, object: u32, name: &str) -> bool {
        if self.foreign_to_element(object, name) { return false; }
        if common_property(name) || handlers_property(name) || aria_property(name)
            || dom_tree::node_constant(name).is_some()
            || self.method(object, name).is_some()
        {
            return true;
        }
        node_index(object).is_some_and(|node| {
            let tag = tag(self.doc, node);
            contains(specific(crate::html::html_name(&self.doc.nodes[node])), name)
                || matches!(name, "value" | "form" | "disabled") && self.forms.controls.contains_key(&node)
                || tag == "select" && (name == "selectedIndex" || collection_index(name).is_some())
                || matches!(tag, "option" | "optgroup" | "fieldset") && name == "disabled"
                || self.html_text_reflection(node,name).is_some()
                || name == "border" && self.html_border_property(node)
                || self.html_spacing_property(node, name)
                || matches!(tag, "a" | "area") && contains(URL, name)
                || matches!(tag, "input" | "button" | "textarea") && contains(VALIDATION, name)
                || matches!(tag, "input" | "textarea") && contains(EDITING, name)
        })
    }
}

// Exact native handler names share the interface catalogue. Ordinary attributes
// whose spelling merely begins with "on" do not acquire event semantics.
pub(super) fn event_handler_content_attribute(tag:&str,name:&crate::html::AttributeName)->bool {
    name.namespace.is_empty()&&(handlers_property(&name.qualified)
        || matches!(tag,"body"|"frameset")&&name.qualified.starts_with("on")&&contains(specific("body"),&name.qualified))
}
