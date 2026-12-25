//! Guarded App anchor activation. Session/native owners retain their full typed
//! IDs and the original opaque gesture/context across native reentry.
use super::*;
use crate::scripting::AnchorMouseInput;
use std::rc::Rc;

/// An opaque, one-shot snapshot of an actual rendered anchor before author code.
pub(crate) struct AnchorHit {
    worker:Option<(super::page_worker::PageKey,u64,Option<u64>)>,
    scope:Rc<()>,geometry:Rc<()>,document:u64,source:Location,base:Location,
    node:usize,href:String,download:Option<String>,x:i32,y:i32,
    width:i32,height:i32,scroll:i32,zoom:u32,button:Option<u8>,
}
/// Native menus keep the original snapshot; command selection never re-hits or
/// invokes a fake author click. Logical input/navigation invalidates its scope.
pub(crate) struct AnchorContext(AnchorHit);
/// Source/geometry identity before native menu preparation can reenter. No hit
/// is acquired after a changed source merely because its full owner IDs survive.
#[derive(Clone)]
pub(crate) struct AnchorContextOrigin {scope:Rc<()>,geometry:Rc<()>}
/// Only an accepted source anchor can construct this capability. The destination
/// keeps its exact content root, source top URL and download restriction;
/// no POST or destination-document policy authority.
pub(crate) struct OwnedLinkTarget {
    location:Location,initiator:Option<crate::url::HttpUrl>,fragment_navigation:bool,
    download_policy:crate::csp::PolicySet,
}
pub(crate) enum AnchorTrigger { Pointer(AnchorMouseInput), Context }
pub(crate) enum AnchorDefault {
    Cancelled,
    /// The source App attempted its existing bounded download path.
    Download,
    Link(OwnedLinkTarget,AnchorTrigger),
}
impl App {
    fn anchor_connected(&self,node:usize)->bool{
        connected_anchor(&self.document,node)
    }
}
/// The address of an HTML or SVG link. SVG prefers `href` to the older `xlink:href`.
pub(super) fn address(document:&crate::html::Document,node:usize)->Option<&str> {
    use crate::html::{Namespace,NodeKind};
    let entry=document.nodes.get(node)?;
    let plain=document.attr(node,"href");
    if entry.namespace!=Namespace::Svg{return plain;}
    let NodeKind::Element{attrs,..}=&entry.kind else{return None;};
    plain.or_else(||attrs.iter().find(|attr|attr.name.matches(Some("http://www.w3.org/1999/xlink"),"href")).map(|attr|attr.value.as_str()))
}
pub(super) fn connected_anchor(document:&crate::html::Document,node:usize)->bool {
        if !document.nodes.get(node).is_some_and(|entry|matches!(entry.namespace,crate::html::Namespace::Html|crate::html::Namespace::Svg)
            &&matches!(&entry.kind,crate::html::NodeKind::Element{tag,..}if tag=="a")){return false;}
        // Main Document node identities are retained in the arena. Reachability,
        // rather than an index's continued presence, rejects detached old nodes.
        let mut seen=vec![false;document.nodes.len()];let mut todo=vec![0usize];
        while let Some(current)=todo.pop(){let Some(visited)=seen.get_mut(current)else{return false;};
            if *visited{continue;}*visited=true;if current==node{return true;}
            let Some(entry)=document.nodes.get(current)else{return false;};todo.extend(entry.children.iter().copied());
        }false
}
impl App {
    fn anchor_surface(&self,x:i32,y:i32)->bool{
        self.view==View::Page&&!self.menu&&self.browser_panel.is_none()
            &&!self.downloads_open()&&!self.bookmark_popup_open()&&self.select_popup.is_none()
            &&x>=0&&x<self.width&&y>=self.content_top()&&y<self.content_bottom()
            &&(x<self.width-12||self.max_scroll()==0)
            &&self.input_viewport().is_some_and(|view|view.control_at(x,y-self.content_top()+self.scroll).is_none())
            &&self.media_hit(x,y).is_none()
            &&!self.scripting.as_ref().is_some_and(|page|page.has_navigation_request())
    }
    fn anchor_snapshot(&self,x:i32,y:i32,button:Option<u8>)->Option<AnchorHit>{
        if !self.anchor_surface(x,y){return None;}
        let page_y=y-self.content_top()+self.scroll;
        if self.native_page_active(){
            if button.is_some(){return None;}
            let frame=self.native_input_frame()?;
            let node=frame.viewport.link_node_at(x,page_y)?;
            let href=frame.viewport.link_at(x,page_y)?.to_owned();
            return Some(AnchorHit{worker:Some((self.native_page_key()?,frame.revision,frame.dom_generation)),
                scope:self.platform_request_scope.clone(),geometry:self.anchor_geometry_scope.clone(),document:self.script_epoch,
                source:self.location.clone(),base:self.base_location.clone(),node,href,download:None,x,y,width:self.width,height:self.height,
                scroll:self.scroll,zoom:self.zoom.to_bits(),button});
        }
        let node=self.page.link_node_at(x,page_y)?;
        if !self.anchor_connected(node){return None;}
        let href=address(&self.document,node)?.to_owned();
        if self.page.link_at(x,page_y)!=Some(href.as_str()){return None;}
        Some(AnchorHit{worker:None,scope:self.platform_request_scope.clone(),geometry:self.anchor_geometry_scope.clone(),
            document:self.script_epoch,source:self.location.clone(),base:self.base_location.clone(),node,href,
            download:self.document.attr(node,"download").map(str::to_owned),x,y,
            width:self.width,height:self.height,scroll:self.scroll,zoom:self.zoom.to_bits(),button})
    }
    pub(crate) fn anchor_hit(&self,x:i32,y:i32,button:u8)->Option<AnchorHit>{if !matches!(button,0|1){return None;}self.anchor_snapshot(x,y,Some(button))}
    pub(crate) fn anchor_context(&self,x:i32,y:i32)->Option<AnchorContext>{self.anchor_snapshot(x,y,None).map(AnchorContext)}
    /// Preserve the actual primary down grammar before arming a link. A down
    /// which merely closes an overlay cannot capture a newly exposed anchor.
    pub(crate) fn primary_anchor_down(&mut self,x:i32,y:i32,shift:bool)->(PlatformAction,Option<AnchorHit>){
        self.pointer_cancel();let action=self.pointer_down(x,y,shift);
        let text=matches!(&self.drag,Drag::Text{x:start_x,y:start_y,href:Some(_),..}if *start_x==x&&*start_y==y);
        let hit=if text{self.anchor_hit(x,y,0)}else{None};(action,hit)
    }
    /// Middle input is anchor-only; it never enters primary controls/media/text.
    pub(crate) fn middle_anchor_down(&mut self,x:i32,y:i32)->Option<AnchorHit>{
        self.pointer_cancel();self.invalidate_platform_requests();
        if self.native_page_active() { self.native_middle_press(x,y); return None; }
        self.hover_point=Some((x,y));self.refresh_native_hover();
        self.anchor_hit(x,y,1)
    }
    pub(crate) fn anchor_hit_valid(&self,hit:&AnchorHit,x:i32,y:i32,dragged:bool,button:u8)->bool{
        !dragged&&(i64::from(x)-i64::from(hit.x)).abs()<=4&&(i64::from(y)-i64::from(hit.y)).abs()<=4
            &&hit.button==Some(button)&&matches!(button,0|1)&&self.anchor_before(hit,x,y)
    }
    pub(crate) fn anchor_context_valid(&self,context:&AnchorContext)->bool{
        let hit=&context.0;
        if let Some((page_key,revision,generation))=hit.worker{
            return self.native_page_key()==Some(page_key) && self.anchor_source_unchanged(hit,&hit.scope)
                && Rc::ptr_eq(&hit.geometry,&self.anchor_geometry_scope) && self.base_location==hit.base
                && (self.width,self.height,self.scroll,self.zoom.to_bits())==(hit.width,hit.height,hit.scroll,hit.zoom)
                && self.anchor_surface(hit.x,hit.y) && self.native_input_frame().is_some_and(|f|{
                    let y=hit.y-self.content_top()+self.scroll;
                    f.revision==revision && f.dom_generation==generation && f.viewport.link_node_at(hit.x,y)==Some(hit.node)
                        && f.viewport.link_at(hit.x,y)==Some(hit.href.as_str())
                });
        }
        self.anchor_before(hit,hit.x,hit.y)
    }
    pub(super) fn enqueue_worker_anchor_context(&mut self,context:AnchorContext)->Option<super::page_input::InputId>{
        if !self.anchor_context_valid(&context){return None;}
        let hit=context.0;
        let (page_key,_,generation)=hit.worker?;
        self.invalidate_platform_requests();
        self.queue_native_context_link(page_key,generation,hit.node,hit.href)
    }
    pub(crate) fn anchor_context_origin(&self)->AnchorContextOrigin{
        AnchorContextOrigin{scope:self.platform_request_scope.clone(),geometry:self.anchor_geometry_scope.clone()}
    }
    pub(super) fn anchor_context_origin_valid(&self,origin:&AnchorContextOrigin)->bool{
        Rc::ptr_eq(&origin.scope,&self.platform_request_scope)&&Rc::ptr_eq(&origin.geometry,&self.anchor_geometry_scope)
    }
    pub(crate) fn anchor_context_from_origin(&self,origin:AnchorContextOrigin,x:i32,y:i32)->Option<AnchorContext>{
        if !self.anchor_context_origin_valid(&origin){return None;}
        self.anchor_context(x,y)
    }
    /// Copy is URL reflection only: it neither opens local files nor runs an
    /// anchor's download or script default. Unsupported URL schemes retain the
    /// authored address, as they do in href reflection.
    pub(crate) fn anchor_context_address(&self,context:&AnchorContext)->Option<String>{
        if !self.anchor_context_valid(context){return None;}
        let hit=&context.0;
        Some(navigation::selection_url(&hit.href,&hit.base).unwrap_or_else(|_|hit.href.clone()))
    }
    /// Use the same page status failure surface as the existing follow resolver.
    pub(crate) fn anchor_default_error(&mut self,error:String){self.error(error);}
    fn anchor_source_unchanged(&self,hit:&AnchorHit,scope:&Rc<()>)->bool{
        Rc::ptr_eq(scope,&self.platform_request_scope)&&self.script_epoch==hit.document
            &&self.location==hit.source&&self.view==View::Page
            &&!self.scripting.as_ref().is_some_and(|page|page.has_navigation_request())
    }
    fn anchor_before(&self,hit:&AnchorHit,x:i32,y:i32)->bool{
        self.anchor_source_unchanged(hit,&hit.scope)&&self.base_location==hit.base&&Rc::ptr_eq(&hit.geometry,&self.anchor_geometry_scope)
            &&(self.width,self.height,self.scroll,self.zoom.to_bits())==(hit.width,hit.height,hit.scroll,hit.zoom)
            &&self.anchor_surface(x,y)&&self.anchor_connected(hit.node)
            &&address(&self.document,hit.node)==Some(hit.href.as_str())
            &&self.document.attr(hit.node,"download")==hit.download.as_deref()
            &&self.page.link_node_at(x,y-self.content_top()+self.scroll)==Some(hit.node)
            &&self.page.link_at(x,y-self.content_top()+self.scroll)==Some(hit.href.as_str())
    }
    fn anchor_default_target(&mut self,node:usize,trigger:AnchorTrigger)->Result<AnchorDefault,String>{
        if !self.anchor_connected(node){return Ok(AnchorDefault::Cancelled);}
        let Some(href)=address(&self.document,node).map(str::to_owned)else{return Ok(AnchorDefault::Cancelled);};
        let download=self.document.attr(node,"download").map(str::to_owned);
        self.anchor_default_href(href,download,trigger)
    }
    pub(super) fn anchor_default_href(&mut self,href:String,download:Option<String>,trigger:AnchorTrigger)->Result<AnchorDefault,String>{
        // The built-in home can open a native chooser, but a page URL can never
        // apply a theme or acquire profile-write authority.
        if href == "about:themes" && download.is_none() && self.home_search_authorized() {
            self.show_theme_catalog();
            return Ok(AnchorDefault::Cancelled);
        }
        // Resolve only after author callbacks/microtasks. This existing resolver
        // enforces local roots and web/file boundaries; explicit is never used.
        let location=navigation::resolve(&href,&self.base_location)?;
        if let Some(name)=download{
            self.document_policy.allows_link_download()?;
            self.download_location(location,(!name.is_empty()).then_some(name));return Ok(AnchorDefault::Download);
        }
        Ok(AnchorDefault::Link(OwnedLinkTarget{location,initiator:self.location.url.clone(),fragment_navigation:href.contains('#'),download_policy:self.document_policy.clone()},trigger))
    }
    /// Caller supplies the original physical button and whether the gesture ever
    /// dragged. Client coordinates are computed from the App page viewport here;
    /// native screen coordinates and modifiers remain the actual supplied input.
    pub(crate) fn activate_anchor(&mut self,hit:AnchorHit,x:i32,y:i32,dragged:bool,mut input:AnchorMouseInput)->Result<AnchorDefault,String>{
        if !self.anchor_hit_valid(&hit,x,y,dragged,input.button)||!input.screen_x.is_finite()||!input.screen_y.is_finite()
            {return Err("The original anchor gesture is stale or cancelled.".into());}
        self.invalidate_platform_requests();let scope=self.platform_request_scope.clone();
        self.update_script_geometry();self.script_begin_job();input.client_x=f64::from(x)/f64::from(self.zoom);
        input.client_y=f64::from(y-self.content_top())/f64::from(self.zoom);
        let outcome=if let Some(page)=&mut self.scripting{page.anchor_mouse(&mut self.document,&mut self.forms,hit.node,input)}else{crate::scripting::Outcome::default()};
        // No take_navigation peek: the source's queued author request remains
        // available to normal App polling, including when default is cancelled.
        self.apply_history_replacement();if outcome.layout_changed{self.reflow();}
        self.apply_script_scroll();
        self.validate_control_focus();self.sync_editors();
        if outcome.errors!=0{self.status=format!("JavaScript subset: {} error(s). Ctrl+I shows details.",outcome.errors);self.failed=false;}
        if outcome.prevented||!self.anchor_source_unchanged(&hit,&scope){return Ok(AnchorDefault::Cancelled);}
        // The callback may move the anchor or change its href/download. Default
        // follows the same original live node, never a replacement coordinate hit.
        self.anchor_default_target(hit.node,AnchorTrigger::Pointer(input))
    }
    /// Complete one captured native/software release. SessionUi retains its
    /// outer window/tab token checks; the single-App driver uses this same
    /// source-owned gesture/dispatch seam, never the legacy direct-follow path.
    pub(crate) fn release_anchor_pointer(&mut self,hit:Option<AnchorHit>,x:i32,y:i32,
        moved:bool,input:AnchorMouseInput)->(PlatformAction,Option<AnchorDefault>) {
        if self.native_anchor_release(x,y,moved,input) { return (PlatformAction::None,None); }
        if let Some(hit)=hit {
            if self.anchor_hit_valid(&hit,x,y,moved,input.button) {
                let page_y=y-self.content_top()+self.scroll;
                self.observe_link_hit(x,y,page_y,Some(hit.node),true);
                // A completed press ends its drag but retains the pointer's
                // hover. Cancellation would remove :hover, rebuild layout and
                // invalidate this already-checked geometry before dispatch.
                self.cancel_bookmark_pointer();self.drag=Drag::None;
                let default=match self.activate_anchor(hit,x,y,false,input) {
                    Ok(default)=>Some(default),
                    Err(error)=>{self.anchor_default_error(error);None},
                };
                return (PlatformAction::None,default);
            }
            if !moved {self.pointer_cancel();return (PlatformAction::None,None);}
        }
        // A missing/stale capture cannot acquire a new link on release.
        if input.button==0 {(self.pointer_up_mode(x,y,false,Some(input),moved),None)}
        else if self.native_content_release(x,y,Some(input),moved) {(PlatformAction::None,None)}
        else {self.pointer_cancel();(PlatformAction::None,None)}
    }
    /// Browser-owned Open commands revalidate their exact original menu target.
    /// Authored download retains source ownership; no DOM click is fabricated.
    pub(crate) fn open_anchor_context(&mut self,context:AnchorContext)->Result<AnchorDefault,String>{
        let AnchorContext(hit)=context;if !self.anchor_before(&hit,hit.x,hit.y){return Err("The original anchor menu target is stale.".into());}
        self.invalidate_platform_requests();self.anchor_default_target(hit.node,AnchorTrigger::Context)
    }
    /// Internal destination execution of an already-authorized, one-shot target.
    /// Browser owners still preflight caps and source routes before consuming it.
    pub(crate) fn open_link_target(&mut self,target:OwnedLinkTarget){
        self.navigate_location_mode_with_link_origin(target.location,target.fragment_navigation,false,Some(target.initiator),Some(target.download_policy));
    }
}

#[cfg(test)]
#[path="app_anchor_tests.rs"]
mod tests;

#[cfg(test)]
#[path="app_native_link_tests.rs"]
mod native_link_tests;
