//! Browser-owned tab strip and pure main-window input/render routing. Native
//! HWNDs/clipboard/dialogs live elsewhere and receive owned typed outcomes only.
use super::{Session,TabId,WindowId,LinkDisposition};
use crate::app::anchor::{AnchorHit,AnchorContext,AnchorContextOrigin,AnchorDefault,OwnedLinkTarget};
use std::rc::Rc;
use crate::app::{PlatformAction,PlatformRequest};
use crate::paint::{Canvas,ClipRect,GLYPH_HEIGHT};
use crate::scripting::{KeyboardInput,AnchorMouseInput};
use crate::ui;

#[path = "app_session_ui_context.rs"]
mod context_menu;
pub(crate) use context_menu::{ContextCommand, ContextMenu};

pub const STRIP_HEIGHT:i32=40;
const TAB_TOP:i32=10;
const MAX_WINDOWS:usize=8;
const MIN_TAB:i32=72;
const MAX_TAB:i32=220;
const STRIP_PADDING:i32=8;
const TAB_GAP:i32=4;
/// With string lights and room to spare the tabs stand apart and begin
/// further right, so that a bulb hangs before the first tab and in every
/// space between two tabs. A crowded strip keeps the close spacing.
const LIT_LEAD:i32=30;
const LIT_TAB_GAP:i32=14;
const LIT_MIN_TAB:i32=96;
const TAB_TEXT_SCALE:i32=2;
const NEW_TAB_WIDTH:i32=28;
const NEW_TAB_GAP:i32=4;
#[derive(Default)]
pub struct Outcome {
    pub request:Option<RoutedRequest>,pub opened:Option<(WindowId,TabId)>,pub closed:Option<WindowId>,
    pub repaint:bool,pub suppress_text:bool,
}
pub struct RoutedRequest {pub window:WindowId,pub tab:TabId,pub request:PlatformRequest}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Hit {Select(TabId),Close(TabId),New}
#[derive(Clone,PartialEq,Eq)]
struct Token {window:WindowId,members:Vec<TabId>,active:Option<TabId>,width:i32,height:i32,first:usize,revision:u64,lit:bool}
struct Geometry {token:Token,controls:Vec<(Hit,ClipRect)>}
/// What the painted strand of a window depends on.
#[derive(PartialEq)]
struct ArtKey {width:i32,rows:i32,tabs:Vec<(i32,i32)>,free_from:i32,colors:&'static [u32],level:u8,backdrop:u32}
/// The strip behind the tabs with its strand, painted once. The strand is
/// static, so a frame copies these pixels until the key changes.
struct StripArt {key:ArtKey,pixels:Vec<u32>}
struct Press {target:Target,token:Token,x:i32,y:i32,moved:bool,button:u8,native:bool,anchor:Option<AnchorHit>}
/// Browser-owned one-shot menu target. No source reference survives native work.
pub(crate) struct LinkContext {window:WindowId,tab:TabId,token:Token,scope:Rc<()>,anchor:AnchorContext}
/// Pre-native menu origin stamp. Temporary pointer cancellation is harmless;
/// any intervening source, logical input, or geometry change refuses acquisition.
pub(crate) struct LinkContextOrigin {window:WindowId,tab:TabId,token:Token,scope:Rc<()>,anchor:AnchorContextOrigin}
#[derive(Clone,Copy)]
enum Target {Strip(Hit,ClipRect),Page(TabId)}
struct Window {
    id:WindowId,width:i32,height:i32,first:usize,revision:u64,
    members:Vec<TabId>,active:Option<TabId>,press:Option<Press>,hover:Option<Hit>,swallowed:u8,menu_scope:Rc<()>,
    art:std::cell::RefCell<Option<StripArt>>,
}
impl Window {
    fn preflight(&self)->Result<(),String>{self.revision.checked_add(2).ok_or("Tab strip interaction identity exhausted.")?;Ok(())}
    fn bump(&mut self)->Result<(),String>{let revision=self.revision.checked_add(1).ok_or("Tab strip interaction identity exhausted.")?;self.press=None;self.menu_scope=Rc::new(());self.revision=revision;Ok(())}
}
#[derive(Default)]
pub struct SessionUi {windows:Vec<Window>,logical_active:Option<WindowId>,pending_anchors:Vec<(Token,TabId,super::page_input::InputId,LinkDisposition)>}
impl SessionUi {
    pub fn new()->Self{Self::default()}
    fn index(&self,id:WindowId)->Result<usize,String>{self.windows.iter().position(|window|window.id==id).ok_or_else(||"This browser window has no UI binding.".into())}
    /// Bulb colors and dimmer level of the window's theme; no colors when
    /// the theme has no lights or its artwork is switched off.
    fn lights(session:&Session,id:WindowId)->(&'static [u32],u8){
        session.observe_active(id,|app|(if app.theme_decorations(){app.browser_theme().decoration.lights.colors()}else{&[]},app.theme_light_level()))
            .unwrap_or((crate::themes::get(crate::themes::DEFAULT_ID).decoration.lights.colors(),crate::themes::LIGHT_LEVEL_DEFAULT))
    }
    /// The strand for the strip as it is laid out, or none without lights.
    fn strand(geometry:&Geometry,colors:&[u32],level:u8)->Result<Option<ui::Strand>,String>{
        if colors.is_empty(){return Ok(None);}
        let(tabs,free_from)=Self::strip_tabs(geometry)?;
        ui::Strand::hang(geometry.token.width,&tabs,free_from,colors,level).map(Some)
    }
    /// Left and right edge of each visible tab, and where the free part of the strip begins.
    fn strip_tabs(geometry:&Geometry)->Result<(Vec<(i32,i32)>,i32),String>{
        let mut tabs=Vec::new();tabs.try_reserve_exact(geometry.controls.len()).map_err(|_|"Cannot reserve the strip decoration.")?;
        tabs.extend(geometry.controls.iter().filter_map(|(hit,rect)|matches!(hit,Hit::Select(_)).then_some((rect.left,rect.right))));
        Ok((tabs,geometry.controls.iter().find(|(hit,_)|*hit==Hit::New).map_or(0,|(_,rect)|rect.right)))
    }
    /// Puts the strip with its strand at the top of `canvas`. It is painted
    /// only when the strip, the theme or the dimmer changed since the last frame.
    fn copy_strand(window:&Window,geometry:&Geometry,strand:&ui::Strand,colors:&'static [u32],level:u8,backdrop:u32,canvas:&mut Canvas)->Result<(),String>{
        let(tabs,free_from)=Self::strip_tabs(geometry)?;
        let rows=STRIP_HEIGHT.min(window.height).max(1);
        let key=ArtKey{width:window.width,rows,tabs,free_from,colors,level,backdrop};
        let mut art=window.art.borrow_mut();
        if art.as_ref().is_none_or(|art|art.key!=key){
            let mut layer=Canvas::new(window.width as usize,rows as usize);
            if layer.width==0{return Err("Cannot allocate the strip decoration.".into());}
            let strip=ClipRect::new(0,0,window.width,rows);
            layer.fill_rect(0,0,window.width,rows,backdrop);
            strand.glow(&mut layer,strip,1.0);
            strand.backlight(&mut layer,ClipRect::new(0,0,window.width,TAB_TOP+1),TAB_TOP as f32+1.0,22.0,1.5);
            strand.wire(&mut layer,strip);strand.bulbs(&mut layer,strip);
            *art=Some(StripArt{key,pixels:layer.pixels});
        }
        let Some(art)=art.as_ref() else{return Ok(());};
        let width=window.width as usize;
        for row in 0..rows as usize{
            if let(Some(source),Some(target))=(art.pixels.get(row*width..(row+1)*width),canvas.pixels.get_mut(row*canvas.width..row*canvas.width+width)){
                target.copy_from_slice(source);
            }
        }
        Ok(())
    }
    fn tab_room(width:i32)->i32{(width-STRIP_PADDING*2-NEW_TAB_WIDTH-NEW_TAB_GAP).max(0)}
    fn visible(width:i32,total:usize)->usize{let room=Self::tab_room(width);if room==0{0}else{(((room+TAB_GAP)/(MIN_TAB+TAB_GAP)).max(1)as usize).min(total)}}
    fn first_with_active(first:usize,total:usize,visible:usize,position:Option<usize>)->usize{
        let mut first=first.min(total.saturating_sub(visible));
        if let Some(position)=position {
            if position<first{first=position;}else if visible!=0&&position>=first+visible{first=position+1-visible;}
        }
        first
    }
    fn geometry(&self,session:&Session,id:WindowId)->Result<Geometry,String>{
        let window=&self.windows[self.index(id)?];let members=session.window_tabs(id)?.to_vec();let active=session.active(id)?;
        let visible=Self::visible(window.width,members.len());let mut first=window.first.min(members.len().saturating_sub(visible));
        if active!=window.active||members!=window.members {
            first=Self::first_with_active(first,members.len(),visible,active.and_then(|tab|members.iter().position(|id|*id==tab)));
        }
        let lit=visible>0&&!Self::lights(session,id).0.is_empty()
            &&(window.width-LIT_LEAD-STRIP_PADDING-NEW_TAB_WIDTH-NEW_TAB_GAP-(visible as i32-1)*LIT_TAB_GAP)/visible as i32>=LIT_MIN_TAB;
        let(lead,gap)=if lit{(LIT_LEAD,LIT_TAB_GAP)}else{(STRIP_PADDING,TAB_GAP)};
        let token=Token{window:id,members,active,width:window.width,height:window.height,first,revision:window.revision,lit};
        let mut controls=Vec::new();controls.try_reserve_exact(visible.saturating_mul(2).saturating_add(1)).map_err(|_|"Cannot reserve tab strip controls.")?;
        // Reserve the new-tab control before sizing tabs, but place it beside
        // the visible group instead of leaving it at the far window edge.
        let plus_width=NEW_TAB_WIDTH.min(window.width).max(1);
        let plus_limit=(window.width-plus_width-STRIP_PADDING).max(0);
        let gaps=visible.saturating_sub(1)as i32*gap;
        let tab_width=if visible==0{0}else{((Self::tab_room(window.width)-(lead-STRIP_PADDING)-gaps)/visible as i32).clamp(1,MAX_TAB)};
        let tabs_right=lead+visible as i32*tab_width+gaps;
        let plus_x=if visible==0{STRIP_PADDING.min(plus_limit)}else{(tabs_right+NEW_TAB_GAP).min(plus_limit)};
        for(index,tab)in token.members.iter().skip(first).take(visible).enumerate(){
            let x=lead+index as i32*(tab_width+gap);let rect=ClipRect::new(x,TAB_TOP,tab_width,STRIP_HEIGHT-TAB_TOP-2).intersect(ClipRect::new(0,0,(plus_x-NEW_TAB_GAP).max(0),STRIP_HEIGHT.min(window.height)));
            if rect.right<=rect.left||rect.bottom<=rect.top{continue;}controls.push((Hit::Select(*tab),rect));
            if rect.right-rect.left>=28 {controls.push((Hit::Close(*tab),ClipRect::new(rect.right-24,TAB_TOP+(STRIP_HEIGHT-TAB_TOP-2-18)/2,18,18).intersect(rect)));}
        }
        let plus=ClipRect::new(plus_x,TAB_TOP+2,plus_width,24).intersect(ClipRect::new(0,0,window.width,window.height));
        if plus.right>plus.left&&plus.bottom>plus.top{controls.push((Hit::New,plus));}
        Ok(Geometry{token,controls})
    }
    fn hit(geometry:&Geometry,x:i32,y:i32)->Option<(Hit,ClipRect)>{
        geometry.controls.iter().rev().find(|(_,rect)|rect.contains(x,y)).copied()
    }
    fn refresh(&mut self,session:&Session,id:WindowId)->Result<(),String>{
        let geometry=self.geometry(session,id)?;let index=self.index(id)?;
        let window=&mut self.windows[index];if window.members!=geometry.token.members||window.active!=geometry.token.active||window.first!=geometry.token.first{
            window.bump()?;window.members=geometry.token.members;window.active=geometry.token.active;window.first=geometry.token.first;window.hover=None;
        }Ok(())
    }
    pub fn resize(&mut self,session:&mut Session,id:WindowId,width:i32,height:i32)->Result<(),String>{
        let members = session.window_tabs(id)?;
        let (width, height) = (width.clamp(1,8192), height.clamp(1,8192));
        let page_height = (height - STRIP_HEIGHT).max(1);
        let index=match self.windows.iter().position(|window|window.id==id){Some(index)=>index,None=>{
            if self.windows.len()==MAX_WINDOWS{return Err("Browser UI window limit was reached.".into());}
            self.windows.try_reserve(1).map_err(|_|"Cannot reserve browser window UI.")?;
            self.windows.push(Window{id,width,height,first:0,revision:0,members:Vec::new(),active:None,press:None,hover:None,swallowed:0,menu_scope:Rc::new(()),art:Default::default()});self.windows.len()-1
        }};
        let changed=self.windows[index].width!=width||self.windows[index].height!=height;
        self.windows[index].preflight()?;
        // WM_PAINT also checks the client size. A repaint of the same tab
        // needs no new strip geometry, scroll clamping or editor shaping.
        let window = &self.windows[index];
        if !changed && window.active.is_some() && window.active == session.active(id)?
            && window.members.as_slice() == members
            && session.observe_active(id, |app| (app.width, app.height) == (width, page_height))?
        {
            return Ok(());
        }
        if changed{self.pointer_cancel(session,id)?;self.windows[index].bump()?;}
        // Native always supplies full client bounds. Reserve strip space here
        // once; App keeps its complete original chrome/page coordinate grammar.
        session.resize_window(id,width,page_height)?;
        self.windows[index].width=width;self.windows[index].height=height;
        if changed {
            let members=session.window_tabs(id)?;let active=session.active(id)?;
            self.windows[index].first=Self::first_with_active(self.windows[index].first,members.len(),Self::visible(width,members.len()),active.and_then(|tab|members.iter().position(|id|*id==tab)));
        }
        self.refresh(session,id)
    }
    pub fn forget(&mut self,id:WindowId){self.pending_anchors.retain(|(token,_,_,_)|token.window!=id);self.windows.retain(|window|window.id!=id);if self.logical_active==Some(id){self.logical_active=None;}}
    pub fn activate_window(&mut self,session:&mut Session,id:WindowId)->Result<(),String>{
        session.window_tabs(id)?;
        if self.logical_active!=Some(id){
            if let Some(old)=self.logical_active {if let Ok(Some(tab))=session.active(old){let _=session.with_tab(tab,|app|{app.invalidate_platform_requests();app.hide_passwords();});}}
            if let Some(old)=self.logical_active{self.invalidate_link_context(old);}self.invalidate_link_context(id);
            self.logical_active=Some(id);
        }Ok(())
    }
    pub fn title(&self,session:&Session,id:WindowId)->Result<String,String>{session.observe_active(id,|app|app.title())}
    pub fn frame(&self,session:&Session,id:WindowId)->Result<Canvas,String>{
        let geometry=self.geometry(session,id)?;let window=&self.windows[self.index(id)?];
        let palette=session.observe_active(id,|app|app.browser_palette()).unwrap_or_else(|_|ui::Palette::new(false));
        let theme=session.observe_active(id,|app|app.browser_theme()).unwrap_or(crate::themes::get(crate::themes::DEFAULT_ID));
        let(colors,level)=Self::lights(session,id);
        // Preserve paint availability checks even for a strip-only window.
        let page = geometry.token.active.map(|_| session.observe_active(id, |app| app.draw())).transpose()?;
        let mut canvas = Self::window_canvas(window.width, window.height, page, palette.background)?;
        canvas.set_ui_font(session.observe_active(id,|app|app.ui_font_spec(2)).ok().flatten());
        // The strand hangs behind the tabs: everything of it is painted
        // before them, and a tab then covers what is behind it.
        let strand=Self::strand(&geometry,colors,level)?;
        match &strand{
            Some(strand)=>Self::copy_strand(window,&geometry,strand,colors,level,ui::strip_backdrop(palette),&mut canvas)?,
            None=>canvas.fill_rect(0,0,window.width,STRIP_HEIGHT,palette.chrome),
        }
        for(hit,rect)in &geometry.controls{match hit{
            Hit::Select(tab)=>{
                let active=geometry.token.active==Some(*tab);let hover=window.hover==Some(*hit)||window.hover==Some(Hit::Close(*tab));
                let pressed=window.press.as_ref().is_some_and(|press|
                    matches!(press.target,Target::Strip(Hit::Select(pressed),_)if pressed==*tab)&&!press.moved);
                let color=if pressed{palette.chrome_pressed}else if active||hover{palette.chrome_hover}else{palette.chrome};
                let bounds=(rect.left,rect.top,rect.right-rect.left,rect.bottom-rect.top);
                canvas.set_clip(Some(*rect));
                let border=if hover{palette.chrome_accent}else{palette.chrome_border};
                if theme.tab_style==crate::themes::TabStyle::RoundedSmoked {
                    ui::smoked_tab(&mut canvas,bounds,theme.tab_style.radius(),color,border,active);
                } else {
                    ui::rounded_rect(&mut canvas,bounds,theme.tab_style.radius(),color);
                    ui::rounded_border(&mut canvas,bounds,theme.tab_style.radius(),1.0,border);
                    if active{ui::rounded_rect(&mut canvas,(rect.left+8,rect.bottom-3,(rect.right-rect.left-16).max(0),2),1.0,palette.chrome_accent);}
                }
                if let Some(strand)=&strand{
                    // Light from the bulbs beside the tab falls on its face, and the
                    // bulbs behind it light its top edge. The label is painted after.
                    let corner=theme.tab_style.radius().ceil()as i32;
                    strand.glow(&mut canvas,*rect,0.55);
                    strand.backlight(&mut canvas,ClipRect::new(rect.left+corner,rect.top,(rect.right-rect.left-corner*2).max(0),3),rect.top as f32,20.0,1.3);
                }
                let title=session.observe_tab(*tab,|app|{let title=&app.document.title;if title.is_empty(){"New tab".into()}else{title.chars().take(80).collect::<String>()}})?;
                let clip=ClipRect::new(rect.left+10,rect.top,((rect.right-rect.left)-38).max(0),rect.bottom-rect.top).intersect(*rect);
                let title=canvas.fit_text(&title,(clip.right-clip.left).max(0),TAB_TEXT_SCALE);
                canvas.set_clip(Some(clip));canvas.text(rect.left+10,rect.top+((rect.bottom-rect.top)-GLYPH_HEIGHT*TAB_TEXT_SCALE)/2,&title,TAB_TEXT_SCALE,if active||hover{palette.chrome_text}else{palette.chrome_muted});canvas.set_clip(None);
            },
            Hit::Close(tab)=>{
                let hover=window.hover==Some(*hit);
                let pressed=window.press.as_ref().is_some_and(|press|
                    matches!(press.target,Target::Strip(Hit::Close(pressed),_)if pressed==*tab)&&!press.moved);
                let width=rect.right-rect.left;let height=rect.bottom-rect.top;
                canvas.set_clip(Some(*rect));
                if hover||pressed{ui::rounded_rect(&mut canvas,(rect.left,rect.top,width,height),5.0,if pressed{palette.chrome_pressed}else{palette.chrome_border});}
                let size=18.min(width).min(height);
                ui::icon(&mut canvas,ui::Icon::Close,rect.left+(width-size)/2,rect.top+(height-size)/2,size,
                    if hover{palette.chrome_text}else{palette.chrome_muted},palette.chrome_accent);
                canvas.set_clip(None);
            },
            Hit::New=>{
                let width=rect.right-rect.left;let height=rect.bottom-rect.top;
                let hover=window.hover==Some(*hit);
                let pressed=window.press.as_ref().is_some_and(|press|
                    matches!(press.target,Target::Strip(Hit::New,_))&&!press.moved);
                let background=if pressed{palette.chrome_pressed}else if hover{palette.chrome_hover}else{palette.chrome};
                ui::rounded_rect(&mut canvas,(rect.left,rect.top,width,height),6.0,background);
                ui::rounded_border(&mut canvas,(rect.left,rect.top,width,height),6.0,1.0,
                    if hover{palette.chrome_accent}else{palette.chrome_border});
                let size=24.min(width).min(height);
                canvas.set_clip(Some(*rect));
                ui::icon(&mut canvas,ui::Icon::Plus,rect.left+(width-size)/2,
                    rect.top+(height-size)/2,size,palette.chrome_text,palette.chrome_accent);
                canvas.set_clip(None);
            },
        }}Ok(canvas)
    }
    /// The tab strip is filled by the caller. A matching App draw can use
    /// the same allocation for the entire window, including those rows.
    fn window_canvas(width: i32, height: i32, page: Option<Canvas>, background: u32) -> Result<Canvas, String> {
        let body = (height - STRIP_HEIGHT).max(0);
        let page = match page {
            Some(page) if page.width == 0 => return Err("Cannot allocate active page canvas.".into()),
            Some(page) if (page.width, page.height) == (width as usize, body as usize) => {
                return page.prepend_rows(STRIP_HEIGHT as usize)
                    .ok_or_else(|| "Cannot allocate browser window canvas.".into());
            }
            page => page,
        };
        let mut canvas = Canvas::new(width as usize, height as usize);
        if canvas.width == 0 { return Err("Cannot allocate browser window canvas.".into()); }
        if let Some(page) = page {
            let rows = page.height.min(body as usize);
            let columns = page.width.min(canvas.width);
            if columns < canvas.width || rows < body as usize {
                canvas.fill_rect(0, STRIP_HEIGHT, width, body, background);
            }
            for y in 0..rows {
                let from = y * page.width;
                let to = (y + STRIP_HEIGHT as usize) * canvas.width;
                canvas.pixels[to..to + columns].copy_from_slice(&page.pixels[from..from + columns]);
            }
        } else {
            canvas.fill_rect(0, STRIP_HEIGHT, width, body, background);
        }
        Ok(canvas)
    }
    fn route(window:WindowId,tab:TabId,app:&mut crate::app::App,action:PlatformAction)->Option<RoutedRequest>{
        match action{PlatformAction::None=>None,action=>Some(RoutedRequest{window,tab,request:app.platform_request(action)})}
    }
    pub fn pointer_down(&mut self,session:&mut Session,id:WindowId,x:i32,y:i32,shift:bool)->Result<Outcome,String>{
        self.invalidate_link_context(id);self.activate_window(session,id)?;self.pointer_cancel(session,id)?;self.refresh(session,id)?;let geometry=self.geometry(session,id)?;let index=self.index(id)?;
        if y<STRIP_HEIGHT{
            if let Some((hit,rect))=Self::hit(&geometry,x,y){self.windows[index].press=Some(Press{target:Target::Strip(hit,rect),token:geometry.token,x,y,moved:false,button:0,native:false,anchor:None});}
            return Ok(Outcome{repaint:true,..Outcome::default()});
        }
        if x<0||x>=self.windows[index].width||y>=self.windows[index].height{return Ok(Outcome::default());}
        let tab=geometry.token.active.ok_or("This window has no active tab.")?;
        let request=session.with_tab(tab,|app|{let action=app.pointer_down(x,y-STRIP_HEIGHT,shift);Self::route(id,tab,app,action)})?;
        self.windows[index].press=Some(Press{target:Target::Page(tab),token:geometry.token,x,y,moved:false,button:0,native:false,anchor:None});
        Ok(Outcome{request,repaint:true,..Outcome::default()})
    }
    pub fn pointer_move(&mut self,session:&mut Session,id:WindowId,x:i32,y:i32,dragging:bool)->Result<bool,String>{
        if dragging{self.invalidate_link_context(id);}let geometry=self.geometry(session,id)?;let index=self.index(id)?;
        if self.windows[index].press.as_ref().is_some_and(|press|press.token!=geometry.token){self.pointer_cancel(session,id)?;return Ok(true);}
        if self.windows[index].press.as_ref().is_some_and(|press|press.native&&!dragging){self.pointer_cancel(session,id)?;return Ok(true);}
        if let Some(press)=&mut self.windows[index].press{press.moved|=(i64::from(x)-i64::from(press.x)).abs()>4||(i64::from(y)-i64::from(press.y)).abs()>4;}
        let page_dragging=match self.windows[index].press.as_ref(){Some(press)if press.native&&press.button==1=>false,Some(press)if press.native&&press.anchor.is_some()&&!press.moved=>false,_=>dragging};
        let hover=if y<STRIP_HEIGHT{Self::hit(&geometry,x,y).map(|(hit,_)|hit)}else{None};let changed=self.windows[index].hover!=hover;self.windows[index].hover=hover;
        let page=match self.windows[index].press.as_ref().map(|press|&press.target){Some(Target::Page(tab))=>Some(*tab),Some(Target::Strip(..))=>None,None if !dragging&&y>=STRIP_HEIGHT=>geometry.token.active,_=>None};
        if let Some(tab)=page{Ok(session.with_tab(tab,|app|app.pointer_move(x,y-STRIP_HEIGHT,page_dragging))?||changed)}else{Ok(changed)}
    }
    pub fn pointer_up(&mut self,session:&mut Session,id:WindowId,x:i32,y:i32)->Result<Outcome,String>{
        self.invalidate_link_context(id);let geometry=self.geometry(session,id)?;let index=self.index(id)?;let Some(press)=self.windows[index].press.take()else{return Ok(Outcome::default());};
        // A legacy wrapper cannot manufacture the native mouse payload.
        if press.native{if let Target::Page(tab)=press.target{let _=session.with_tab(tab,|app|app.pointer_cancel());}return Ok(Outcome{repaint:true,..Outcome::default()});}
        if press.token!=geometry.token{if let Target::Page(tab)=press.target{let _=session.with_tab(tab,|app|app.pointer_cancel());}return Ok(Outcome{repaint:true,..Outcome::default()});}
        match press.target{
            Target::Page(tab)=>{let request=session.with_tab(tab,|app|{let action=app.pointer_up(x,y-STRIP_HEIGHT);Self::route(id,tab,app,action)})?;Ok(Outcome{request,repaint:true,..Outcome::default()})},
            Target::Strip(hit,rect)=>{
                if press.moved||(x-press.x).abs()>4||(y-press.y).abs()>4||Self::hit(&geometry,x,y)!=Some((hit,rect)){return Ok(Outcome{repaint:true,..Outcome::default()});}
                match hit{Hit::Select(tab)=>{self.windows[index].preflight()?;session.switch_tab(id,tab)?;self.refresh(session,id)?;Ok(Outcome{repaint:true,..Outcome::default()})},Hit::Close(tab)=>self.close_tab(session,id,tab),Hit::New=>self.new_tab(session,id)}
            },
        }
    }
    pub fn pointer_cancel(&mut self,session:&mut Session,id:WindowId)->Result<(),String>{
        // Pointer/native focus cancellation retains consumed browser keyups.
        // A fresh down of that key clears stale suppression before dispatch.
        let index=self.index(id)?;let press=self.windows[index].press.take();
        let tab=match press.map(|press|press.target){Some(Target::Page(tab))=>Some(tab),_=>session.active(id)?};
        if let Some(tab)=tab{let _=session.with_tab(tab,|app|{app.pointer_cancel();app.pending_surrogate=None;});}Ok(())
    }
    pub fn pointer_leave(&mut self,session:&mut Session,id:WindowId)->Result<bool,String>{
        let index=self.index(id)?;let changed=self.windows[index].hover.take().is_some();
        let page=session.active(id)?;if let Some(tab)=page{Ok(session.with_tab(tab,|app|app.pointer_leave())?||changed)}else{Ok(changed)}
    }
    pub fn wants_hand(&self,session:&Session,id:WindowId,x:i32,y:i32)->Result<bool,String>{
        let geometry=self.geometry(session,id)?;if y<STRIP_HEIGHT{return Ok(Self::hit(&geometry,x,y).is_some());}
        if geometry.token.active.is_none(){return Ok(false);}session.observe_active(id,|app|app.wants_hand(x,y-STRIP_HEIGHT))
    }
    pub fn resize_cursor(&self,session:&Session,id:WindowId,x:i32,y:i32)->Result<bool,String>{
        if y<STRIP_HEIGHT{return Ok(false);}session.observe_active(id,|app|app.inspector_resize_cursor(x,y-STRIP_HEIGHT))
    }
    pub fn new_tab(&mut self,session:&mut Session,id:WindowId)->Result<Outcome,String>{
        self.invalidate_link_context(id);let index=self.index(id)?;self.windows[index].preflight()?;let tab=session.new_tab(id)?;session.with_tab(tab,|app|app.focus_address())?;self.refresh(session,id)?;Ok(Outcome{repaint:true,..Outcome::default()})
    }
    pub fn close_tab(&mut self,session:&mut Session,id:WindowId,tab:TabId)->Result<Outcome,String>{
        self.invalidate_link_context(id);let index=self.index(id)?;self.windows[index].preflight()?;if !session.window_tabs(id)?.contains(&tab){return Err("This tab is not in the requested browser window.".into());}
        session.request_close(id,Some(tab))?;
        let progress=session.poll_requested_close(id,false)?;
        self.finish_requested_close(session,id,progress)
    }
    pub fn close_window(&mut self,session:&mut Session,id:WindowId)->Result<Outcome,String>{
        self.invalidate_link_context(id);
        session.request_close(id,None)?;
        let progress=session.poll_requested_close(id,false)?;
        self.finish_requested_close(session,id,progress)
    }
    pub(crate) fn finish_requested_close(&mut self,session:&mut Session,id:WindowId,
        progress:super::session::CloseProgress)->Result<Outcome,String>{
        use super::session::CloseProgress;
        match progress {
            CloseProgress::ClosedTab => self.refresh(session,id)?,
            CloseProgress::ClosedWindow => {
                self.forget(id);
                return Ok(Outcome{closed:Some(id),repaint:true,..Outcome::default()});
            }
            _ => {}
        }
        Ok(Outcome{repaint:true,..Outcome::default()})
    }
    pub fn key_event(&mut self,session:&mut Session,id:WindowId,input:KeyboardInput)->Result<Outcome,String>{
        self.invalidate_link_context(id);self.activate_window(session,id)?;let index=self.index(id)?;let bit=match input.key_code{0x54=>1,0x57=>2,0x09=>4,0x4e=>8,_=>0};
        if !input.down&&bit!=0&&self.windows[index].swallowed&bit!=0{self.windows[index].swallowed&=!bit;return Ok(Outcome{suppress_text:true,..Outcome::default()});}
        if input.down&&bit!=0{self.windows[index].swallowed&=!bit;}
        if input.down&&input.ctrl&&!input.alt&&!input.meta&&bit!=0{
            self.pointer_cancel(session,id)?;self.windows[index].swallowed|=bit;
            let mut result=match input.key_code{
                0x54=>self.new_tab(session,id)?,
                0x57=>{let tab=session.active(id)?.ok_or("This window has no active tab.")?;self.close_tab(session,id,tab)?},
                0x09=>{let tabs=session.window_tabs(id)?.to_vec();let current=session.active(id)?.ok_or("This window has no active tab.")?;let position=tabs.iter().position(|tab|*tab==current).ok_or("Active tab routing is unavailable.")?;
                    let next=if input.shift{(position+tabs.len()-1)%tabs.len()}else{(position+1)%tabs.len()};self.windows[index].preflight()?;session.switch_tab(id,tabs[next])?;self.refresh(session,id)?;Outcome{repaint:true,..Outcome::default()}},
                0x4e=>{let(width,height)=(self.windows[index].width,self.windows[index].height);if self.windows.len()==MAX_WINDOWS{return Err("Browser UI window limit was reached.".into());}self.windows.try_reserve(1).map_err(|_|"Cannot reserve browser window UI.")?;let(window,tab)=session.new_window(width,(height-STRIP_HEIGHT).max(1))?;if let Err(error)=self.resize(session,window,width,height){let _=session.discard_window(window);self.forget(window);return Err(error);}self.activate_window(session,window)?;session.with_tab(tab,|app|app.focus_address())?;Outcome{opened:Some((window,tab)),repaint:true,..Outcome::default()}},
                _=>unreachable!(),
            };result.suppress_text=true;return Ok(result);
        }
        let tab=session.active(id)?.ok_or("This window has no active tab.")?;
        let mouse=AnchorMouseInput{ctrl:input.ctrl,shift:input.shift,..Default::default()};
        let(request,suppress_text,link)=session.with_tab(tab,|app|{
            let previous=app.native_anchor_ticket();
            let(action,suppress)=app.key_event(input);
            (Self::route(id,tab,app,action),suppress,app.native_anchor_ticket().filter(|next|Some(*next)!=previous))
        })?;
        if let Some(ticket)=link {
            // Enter opens the focused link like a click does.
            let token=self.geometry(session,id)?.token;
            let focus=session.profile.snapshot()?.data().settings.new_tab_focus;
            self.queue_anchor_admission(token,tab,ticket,Self::link_disposition(mouse,focus))?;
        }
        Ok(Outcome{request,suppress_text,repaint:true,..Outcome::default()})
    }
    pub fn utf16_input(&mut self,session:&mut Session,id:WindowId,unit:u16)->Result<(),String>{self.invalidate_link_context(id);session.with_active(id,|app|app.utf16_input(unit))?;Ok(())}
    pub fn wheel_at(&mut self,session:&mut Session,id:WindowId,x:i32,y:i32,delta:i32,ctrl:bool,shift:bool)->Result<(),String>{
        self.invalidate_link_context(id);if y<STRIP_HEIGHT{
            self.pointer_cancel(session,id)?;let geometry=self.geometry(session,id)?;let index=self.index(id)?;let visible=Self::visible(self.windows[index].width,geometry.token.members.len());
            let maximum=geometry.token.members.len().saturating_sub(visible);let next=(geometry.token.first as i64-i64::from(delta.signum())).clamp(0,maximum as i64)as usize;
            if next!=self.windows[index].first{self.windows[index].bump()?;self.windows[index].first=next;self.windows[index].members=geometry.token.members;self.windows[index].active=geometry.token.active;}return Ok(());
        }
        session.with_active(id,|app|app.wheel_at(x,y-STRIP_HEIGHT,delta,ctrl,shift))?;Ok(())
    }
    pub fn download_at(&mut self,session:&mut Session,id:WindowId,x:i32,y:i32)->Result<bool,String>{self.invalidate_link_context(id);if y<STRIP_HEIGHT{return Ok(false);}session.with_active(id,|app|app.download_at(x,y-STRIP_HEIGHT))}
    pub fn mouse_navigation(&mut self,session:&mut Session,id:WindowId,forward:bool)->Result<(),String>{self.invalidate_link_context(id);self.pointer_cancel(session,id)?;session.with_active(id,|app|{app.invalidate_platform_requests();app.mouse_navigation(forward);})?;Ok(())}
}

#[cfg(test)]
#[path="app_session_ui_tests.rs"]
mod tests;

impl SessionUi {
    /// Menu-only lifetime identity. Temporary native focus/capture loss does not
    /// call this; real input and logical changes do, even when author-cancelled.
    pub(crate) fn invalidate_link_context(&mut self,id:WindowId){
        if let Some(window)=self.windows.iter_mut().find(|window|window.id==id){window.menu_scope=Rc::new(());}
    }
    /// Native capture leases observe the exact original pure press without
    /// inferring an owner from a replacement active page or allocating geometry.
    pub(crate) fn has_link_pointer(&self,session:&Session,id:WindowId,tab:TabId,button:u8)->bool{
        let Some(window)=self.windows.iter().find(|window|window.id==id)else{return false;};
        let Some(press)=window.press.as_ref()else{return false;};
        let original=match press.target{Target::Page(owner)=>press.native&&owner==tab,Target::Strip(..)=>button==0&&!press.native};
        self.logical_active==Some(id)&&original&&press.button==button&&press.token.window==id&&press.token.active==Some(tab)&&press.token.revision==window.revision
            &&(press.token.width,press.token.height)==(window.width,window.height)
            &&session.active(id).ok().flatten()==Some(tab)
            &&session.window_tabs(id).is_ok_and(|tabs|tabs==press.token.members.as_slice())
    }
    /// A missing/stale native release cancels only its retained originating
    /// press. With no press it must not mutate the current replacement page.
    pub(crate) fn cancel_link_pointer(&mut self,session:&mut Session,id:WindowId,expected:Option<TabId>)->Result<bool,String>{
        let Ok(index)=self.index(id)else{return Ok(false);};
        if let Some(expected)=expected{
            if !self.windows[index].press.as_ref().is_some_and(|press|press.token.window==id&&match press.target{Target::Page(tab)=>tab==expected,Target::Strip(..)=>press.token.active==Some(expected)}){return Ok(false);}
        }
        let Some(press)=self.windows[index].press.take()else{return Ok(false);};
        if let Target::Page(tab)=press.target{
            if session.window_tabs(id).is_ok_and(|tabs|tabs.contains(&tab)){
                let _=session.with_tab(tab,|app|{app.pointer_cancel();app.pending_surrogate=None;});
            }
        }Ok(true)
    }
    #[cfg(test)]
    pub(crate) fn link_pointer_down(&mut self,session:&mut Session,id:WindowId,x:i32,y:i32,button:u8,shift:bool)->Result<Outcome,String>{
        self.page_pointer_down(session,id,x,y,AnchorMouseInput{button,shift,..AnchorMouseInput::default()})
    }
    pub(crate) fn page_pointer_down(&mut self,session:&mut Session,id:WindowId,x:i32,y:i32,input:AnchorMouseInput)->Result<Outcome,String>{
        let(button,shift)=(input.button,input.shift);
        self.invalidate_link_context(id);self.activate_window(session,id)?;self.pointer_cancel(session,id)?;self.refresh(session,id)?;
        if !matches!(button,0|1){return Ok(Outcome::default());}
        let geometry=self.geometry(session,id)?;let index=self.index(id)?;
        if y<STRIP_HEIGHT{return if button==0{self.pointer_down(session,id,x,y,shift)}else{Ok(Outcome::default())};}
        if x<0||x>=self.windows[index].width||y>=self.windows[index].height{return Ok(Outcome::default());}
        let tab=geometry.token.active.ok_or("This window has no active tab.")?;
        let(request,anchor)=session.with_tab(tab,|app|{
            app.set_press_mouse(input);
            if button==0{let(action,anchor)=app.primary_anchor_down(x,y-STRIP_HEIGHT,shift);(Self::route(id,tab,app,action),anchor)}
            else{(None,app.middle_anchor_down(x,y-STRIP_HEIGHT))}
        })?;
        self.windows[index].press=Some(Press{target:Target::Page(tab),token:geometry.token,x,y,moved:false,button,native:true,anchor});
        Ok(Outcome{request,repaint:true,..Outcome::default()})
    }
    pub(crate) fn link_pointer_up(&mut self,session:&mut Session,id:WindowId,x:i32,y:i32,input:AnchorMouseInput)->Result<Outcome,String>{
        self.invalidate_link_context(id);let geometry=self.geometry(session,id)?;let index=self.index(id)?;
        // Tab strip presses retain their existing browser-only release grammar.
        if self.windows[index].press.as_ref().is_some_and(|press|!press.native&&matches!(press.target,Target::Strip(..))){
            return if input.button==0{self.pointer_up(session,id,x,y)}else{self.pointer_cancel(session,id)?;Ok(Outcome{repaint:true,..Outcome::default()})};
        }
        let Some(press)=self.windows[index].press.take()else{return Ok(Outcome::default());};
        let Target::Page(tab)=press.target else{return Ok(Outcome::default());};
        if !press.native||press.button!=input.button||press.token!=geometry.token||!matches!(input.button,0|1)
            ||!input.screen_x.is_finite()||!input.screen_y.is_finite(){
            let _=session.with_tab(tab,|app|app.pointer_cancel());return Ok(Outcome{repaint:true,..Outcome::default()});
        }
        let moved=press.moved||(i64::from(x)-i64::from(press.x)).abs()>4||(i64::from(y)-i64::from(press.y)).abs()>4;
        let mut request=None;
        let (default,worker_ticket)=session.with_tab(tab,|app|{
            let previous=app.native_anchor_ticket();
            let(action,default)=app.release_anchor_pointer(press.anchor,x,y-STRIP_HEIGHT,moved,input);
            request=Self::route(id,tab,app,action);
            (default,app.native_anchor_ticket().filter(|next|Some(*next)!=previous))
        })?;
        let focus=session.profile.snapshot()?.data().settings.new_tab_focus;
        let disposition=Self::link_disposition(input,focus);
        if let Some(ticket)=worker_ticket {
            self.queue_anchor_admission(geometry.token,tab,ticket,disposition)?;
        }
        if let Some(AnchorDefault::Link(target,_))=default{return self.admit_link(session,id,tab,target,disposition);}
        Ok(Outcome{request,repaint:true,..Outcome::default()})
    }
    fn link_disposition(input:AnchorMouseInput,focus:crate::profile::NewTabFocus)->LinkDisposition{
        // Alt/Meta remain honest event data; only the approved button/Ctrl/Shift
        // combinations select a disposition. The native Alt-only shortcut runs
        // before this path and retains its existing download behavior.
        if input.button==1||input.ctrl{
            let foreground=(focus==crate::profile::NewTabFocus::Foreground)!=input.shift;
            return if foreground{LinkDisposition::ForegroundTab}else{LinkDisposition::BackgroundTab};
        }
        if input.shift{LinkDisposition::NewWindow}else{LinkDisposition::Current}
    }
    fn queue_anchor_admission(&mut self,token:Token,tab:TabId,ticket:super::page_input::InputId,disposition:LinkDisposition)->Result<(),String>{
        self.pending_anchors.retain(|(_,source,_,_)|*source!=tab);
        self.pending_anchors.try_reserve(1).map_err(|_|"Cannot reserve native anchor admission.")?;
        self.pending_anchors.push((token,tab,ticket,disposition));
        Ok(())
    }
    pub(crate) fn has_pending_native_anchor(&self,window:WindowId)->bool{self.pending_anchors.iter().any(|(token,_,_,_)|token.window==window)}
    pub(crate) fn poll_native_anchor(&mut self,session:&mut Session,window:WindowId)->Result<Outcome,String>{
        let Some(index)=self.pending_anchors.iter().position(|(token,_,_,_)|token.window==window) else { return Ok(Outcome::default()) };
        let (token,tab,ticket,disposition)=&self.pending_anchors[index];
        if self.geometry(session,window)?.token!=*token { self.pending_anchors.remove(index); return Ok(Outcome::default()); }
        let (tab,ticket,disposition)=(*tab,*ticket,*disposition);
        let Some(default)=session.with_tab(tab,|a|a.take_native_anchor_default(ticket))? else { return Ok(Outcome::default()) };
        self.pending_anchors.remove(index);
        if let Some(AnchorDefault::Link(target,_))=default {
            self.admit_link(session,window,tab,target,disposition)
        } else { Ok(Outcome{repaint:true,..Outcome::default()}) }
    }
    fn admit_link(&mut self,session:&mut Session,window:WindowId,tab:TabId,target:OwnedLinkTarget,disposition:LinkDisposition)->Result<Outcome,String>{
        self.refresh(session,window)?;let index=self.index(window)?;self.windows[index].preflight()?;
        let(width,height)=(self.windows[index].width,self.windows[index].height);
        if matches!(disposition,LinkDisposition::ForegroundTab|LinkDisposition::BackgroundTab){
            self.windows[index].members.try_reserve(1).map_err(|_|"Cannot reserve browser tab UI.")?;
        }
        let mut new_members=Vec::new();let mut new_scope=None;
        if disposition==LinkDisposition::NewWindow{
            if self.windows.len()==MAX_WINDOWS{return Err("Browser UI window limit was reached.".into());}
            self.windows.try_reserve(1).map_err(|_|"Cannot reserve browser window UI.")?;
            new_members.try_reserve_exact(1).map_err(|_|"Cannot reserve new browser tab UI.")?;new_scope=Some(Rc::new(()));
        }
        let admission=session.open_link(window,tab,target,disposition)?;
        if admission.disposition==LinkDisposition::NewWindow{
            // The factory already supplied source content bounds. Publish the
            // preallocated one-tab UI directly; create_main binds actual client
            // dimensions later. No recoverable UI allocation follows admission.
            new_members.push(admission.tab);self.windows.push(Window{id:admission.window,width,height,first:0,revision:0,
                members:new_members,active:Some(admission.tab),press:None,hover:None,swallowed:0,menu_scope:new_scope.unwrap(),art:Default::default()});
            self.activate_window(session,admission.window)?;
            Ok(Outcome{opened:Some((admission.window,admission.tab)),repaint:true,..Outcome::default()})
        }else{
            // All recoverable UI preflights precede Session publication. Avoid a
            // post-admission geometry allocation for this one known new member.
            if matches!(disposition,LinkDisposition::ForegroundTab|LinkDisposition::BackgroundTab){
                let ui=&mut self.windows[index];ui.bump()?;ui.members.push(admission.tab);
                if disposition==LinkDisposition::ForegroundTab{ui.active=Some(admission.tab);}
                ui.first=Self::first_with_active(ui.first,ui.members.len(),Self::visible(ui.width,ui.members.len()),ui.active.and_then(|active|ui.members.iter().position(|tab|*tab==active)));
                ui.hover=None;
            }
            Ok(Outcome{repaint:true,..Outcome::default()})
        }
    }
    pub(crate) fn link_context_origin(&mut self,session:&mut Session,id:WindowId)->Result<Option<LinkContextOrigin>,String>{
        self.invalidate_link_context(id);self.activate_window(session,id)?;self.refresh(session,id)?;
        let geometry=self.geometry(session,id)?;let index=self.index(id)?;let Some(tab)=geometry.token.active else{return Ok(None);};
        let anchor=session.observe_tab(tab,|app|app.anchor_context_origin())?;
        Ok(Some(LinkContextOrigin{window:id,tab,token:geometry.token,scope:self.windows[index].menu_scope.clone(),anchor}))
    }
    pub(crate) fn link_context_from_origin(&mut self,session:&mut Session,origin:LinkContextOrigin,x:i32,y:i32)->Result<Option<LinkContext>,String>{
        let LinkContextOrigin{window,tab,token,scope,anchor}=origin;
        let Ok(index)=self.index(window)else{return Ok(None);};let Ok(geometry)=self.geometry(session,window)else{return Ok(None);};
        if token!=geometry.token||!Rc::ptr_eq(&scope,&self.windows[index].menu_scope)||session.active(window).ok().flatten()!=Some(tab)
            ||x<0||x>=self.windows[index].width||y<STRIP_HEIGHT||y>=self.windows[index].height{return Ok(None);}
        let Some(anchor)=session.observe_tab(tab,|app|app.anchor_context_from_origin(anchor,x,y-STRIP_HEIGHT))?else{return Ok(None);};
        Ok(Some(LinkContext{window,tab,token,scope,anchor}))
    }
    pub(crate) fn link_context(&mut self,session:&mut Session,id:WindowId,x:i32,y:i32)->Result<Option<LinkContext>,String>{
        self.pointer_cancel(session,id)?;let Some(origin)=self.link_context_origin(session,id)?else{return Ok(None);};
        self.link_context_from_origin(session,origin,x,y)
    }
    pub(crate) fn open_link_context(&mut self,session:&mut Session,context:LinkContext,disposition:LinkDisposition)->Result<Outcome,String>{
        let LinkContext{window,tab,token,scope,anchor}=context;
        let Ok(index)=self.index(window)else{return Ok(Outcome::default());};
        let Ok(geometry)=self.geometry(session,window)else{return Ok(Outcome::default());};
        if token!=geometry.token||!Rc::ptr_eq(&scope,&self.windows[index].menu_scope)
            ||session.active(window).ok().flatten()!=Some(tab){return Ok(Outcome::default());}
        self.invalidate_link_context(window);
        if session.observe_tab(tab,|app|app.native_page_active())? {
            if let Some(ticket)=session.with_tab(tab,|app|app.enqueue_worker_anchor_context(anchor))?{
                self.queue_anchor_admission(token,tab,ticket,disposition)?;
            }
            return Ok(Outcome{repaint:true,..Outcome::default()});
        }
        let default=session.with_tab(tab,|app|{
            if !app.anchor_context_valid(&anchor){return None;}
            match app.open_anchor_context(anchor){Ok(default)=>Some(default),Err(error)=>{app.anchor_default_error(error);None}}
        })?;
        if let Some(AnchorDefault::Link(target,_))=default{return self.admit_link(session,window,tab,target,disposition);}
        Ok(Outcome{repaint:true,..Outcome::default()})
    }
}

#[cfg(test)]
#[path="app_session_ui_link_tests.rs"]
mod link_tests;
