//! A native edit remains on the page worker until the original clipboard operation succeeds.
use super::*;
use crate::app::{platform_continuation::NativeEditorStamp,PlatformCompletion,PlatformRequest};
use std::rc::Rc;

#[derive(Clone,Copy,PartialEq,Eq)]
enum Operation{Cut,Paste}
pub(super) struct Editor{
    id:InputId,node:usize,generation:Option<u64>,stamp:NativeEditorStamp,operation:Operation,
}
pub(crate) struct Acknowledgement{id:InputId,value:Option<String>}
/// All that a page can ask of the clipboard. The window has more actions.
#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) enum Take{Copy(String),Cut(String),Paste}
impl From<Take> for PlatformAction{
    fn from(take:Take)->Self{match take{Take::Copy(text)=>Self::Copy(text),Take::Cut(text)=>Self::Cut(text),Take::Paste=>Self::Paste}}
}
pub(crate) struct Offer{node:Option<usize>,action:Option<Take>}
impl std::fmt::Debug for Offer{
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{f.write_str("Clipboard offer")}
}
#[cfg(test)]
mod bytes{
    use super::*;
    use crate::wire::wire;
    wire!(enum Take{Copy(text),Cut(text),Paste});
    wire!(struct Offer{node,action});
    wire!(struct Acknowledgement{id,value});
}
pub(super) struct Pending{id:InputId,scope:Rc<()>,ready:Option<Offer>}
impl Pending{
    pub(super) fn new(id:InputId,scope:Rc<()>)->Self{Self{id,scope,ready:None}}
}
impl InputState{
    pub(super) fn begin_clipboard(&mut self,doc:&PageDocument,id:InputId,key:u32)->Option<Offer>{
        self.clipboard=None;
        // Any other focused element leaves the selected text of the page.
        let Some(node)=doc.document.native_focus.get().filter(|node|doc.forms.controls.contains_key(node)) else{
            return matches!(key,0x43|0x58).then_some(Offer{node:None,action:None})
        };
        let control=doc.forms.controls.get(&node).filter(|c|matches!(c.kind,Kind::Text|Kind::TextArea)&&c.focusable())?;
        let (action,op)=match key{
            0x43|0x58 if !control.password=>{
                let text=control.value.selected();
                if text.is_empty(){return None;}
                if key==0x58 && control.editable(){(Take::Cut(text),Some(Operation::Cut))}
                else{(Take::Copy(text),None)}
            }
            0x56 if control.editable()=>(Take::Paste,Some(Operation::Paste)),
            _=>return None,
        };
        if let Some(operation)=op{
            self.clipboard=Some(Editor{id,node,generation:doc.scripting.as_ref().and_then(|p|p.dom_commit_generation()),
                stamp:NativeEditorStamp::capture(control),operation});
        }
        Some(Offer{node:Some(node),action:Some(action)})
    }
    pub(super) fn finish_clipboard(&mut self,doc:&mut PageDocument,ack:Acknowledgement)->Outcome{
        if self.clipboard.as_ref().is_none_or(|editor|editor.id!=ack.id){return Outcome::default();}
        let Some(editor)=self.clipboard.take() else{return Outcome::default()};
        if doc.document.native_focus.get()!=Some(editor.node) || doc.scripting.as_ref().is_some_and(|p|
            editor.generation.is_none()||p.dom_commit_generation()!=editor.generation)
            || !doc.forms.controls.get(&editor.node).is_some_and(|c|c.editable() && editor.stamp.matches(c)){
            return Outcome::default();
        }
        match (editor.operation,ack.value){
            (Operation::Cut,None)=>edited(doc,editor.node,|c|{c.value.delete_selection();}),
            (Operation::Paste,Some(text))=>edited(doc,editor.node,|c|c.insert(&text)),
            _=>Outcome::default(),
        }
    }
}
impl App{
    pub(super) fn accept_worker_clipboard(&mut self,id:Option<InputId>,offer:Offer){
        if let Some(p)=self.native_input.clipboard.as_mut().filter(|p|Some(p.id)==id){p.ready=Some(offer);}
    }
    pub(crate) fn take_worker_clipboard_request(&mut self)->Option<PlatformRequest>{
        let p=self.native_input.clipboard.as_ref()?;
        p.ready.as_ref()?;
        let p=self.native_input.clipboard.take()?;
        if self.native_page_key()!=Some(p.id.page_key)||!Rc::ptr_eq(&p.scope,&self.platform_request_scope)||!self.native_input_focused(){return None;}
        let offer=p.ready?;
        let frame=self.native_page_frame()?;
        if let Some(node)=offer.node{
            if frame.input_control!=Some(node){return None;}
        }else if frame.input_control.is_some(){return None;}
        let action=if let Some(action)=offer.action{action.into()}else{
            let selected=self.selected_text();
            if selected.is_empty(){return None;}
            PlatformAction::Copy(selected)
        };
        Some(self.worker_clipboard_request(p.id,action))
    }
    pub(in crate::app) fn complete_worker_clipboard(&mut self,id:InputId,result:PlatformCompletion)->bool{
        if self.native_page_key()!=Some(id.page_key)||!self.native_input_focused(){return false;}
        let value=match result{PlatformCompletion::CutWritten=>None,PlatformCompletion::Paste(text)=>Some(text),_=>return false};
        self.enqueue_input(id.page_key,PageInput::Clipboard(Acknowledgement{id,value})).is_some()
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn worker_clipboard_cut_and_paste_recheck_exact_editor_and_never_copy_passwords(){
        let mut doc=PageDocument::new(crate::html::parse("<input value='before'><input type='password' value='secret'>"));
        let field=*doc.forms.controls.iter().find(|(_,c)|!c.password).unwrap().0;
        let password=*doc.forms.controls.iter().find(|(_,c)|c.password).unwrap().0;
        let page_key=super::super::tests::owner();
        let id=|sequence|InputId{page_key,sequence};
        let mut input=InputState::default();
        doc.document.native_focus.set(Some(field));
        doc.forms.controls.get_mut(&field).unwrap().value.select_all();
        let first=input.begin_clipboard(&doc,id(1),0x58).unwrap();
        assert!(matches!(first.action,Some(Take::Cut(text)) if text=="before"));
        assert_eq!(doc.forms.controls[&field].value.text(),"before");
        doc.forms.controls.get_mut(&field).unwrap().value.move_to(0,false);
        input.finish_clipboard(&mut doc,Acknowledgement{id:id(1),value:None});
        assert_eq!(doc.forms.controls[&field].value.text(),"before");
        doc.forms.controls.get_mut(&field).unwrap().value.select_all();
        input.begin_clipboard(&doc,id(2),0x58).unwrap();
        input.finish_clipboard(&mut doc,Acknowledgement{id:id(2),value:None});
        assert_eq!(doc.forms.controls[&field].value.text(),"");
        assert!(matches!(input.begin_clipboard(&doc,id(3),0x56).unwrap().action,Some(Take::Paste)));
        input.finish_clipboard(&mut doc,Acknowledgement{id:id(3),value:Some("after".into())});
        assert_eq!(doc.forms.controls[&field].value.text(),"after");
        doc.document.native_focus.set(Some(password));
        doc.forms.controls.get_mut(&password).unwrap().value.select_all();
        assert!(input.begin_clipboard(&doc,id(4),0x43).is_none());
        assert!(input.begin_clipboard(&doc,id(5),0x58).is_none());
    }
}
