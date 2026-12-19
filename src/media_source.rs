//! Original, bounded MediaSource interface foundation. No source-buffer
//! format is admitted until its demux and decoder are implemented in ChezCat.
use super::*;
use super::function_reachability::Edge;

#[derive(Clone, Copy)]
pub(super) enum Data { Closed, Open }

#[derive(Default)]
pub(super) struct Roots {
    prototype: Option<usize>,
    urls: std::collections::BTreeMap<String,usize>,
    attached: Option<usize>,
}
impl Roots {
    pub(super) fn reachability_edges(&self, add:&mut impl FnMut(Edge)) {
        if let Some(id)=self.prototype { add(Edge::Object(id)); }
        for &id in self.urls.values() { add(Edge::Object(id)); }
        if let Some(id)=self.attached { add(Edge::Object(id)); }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Op { Constructor, ReadyState, IsTypeSupported, AddSourceBuffer, EndOfStream }
impl Op {
    pub(super) fn arity(self)->usize {
        usize::from(matches!(self,Self::IsTypeSupported|Self::AddSourceBuffer))
    }
}

impl Runtime {
    pub(crate) fn attach_media_source_url(&mut self,url:&str)->bool {
        let Some(&id)=self.media_source_roots.urls.get(url) else {return false};
        self.detach_media_source();
        self.media_source_roots.attached=Some(id);
        self.objects[id].media_source=Some(Data::Open);
        true
    }

    pub(crate) fn detach_media_source(&mut self) {
        if let Some(id)=self.media_source_roots.attached.take() {
            if let Some(object)=self.objects.get_mut(id) {object.media_source=Some(Data::Closed)}
        }
    }

    pub(super) fn media_source_object_url(&mut self,args:&[Value],host:&mut dyn Host)->Result<Value,Fault> {
        let Some(Value::Object(id))=args.first() else {
            return Err(Fault::exception("TypeError","URL.createObjectURL requires a MediaSource."));
        };
        if self.object(*id)?.media_source.is_none() || self.objects[*id].realm!=self.active_realm {
            return Err(Fault::exception("TypeError","URL.createObjectURL requires a same-realm MediaSource."));
        }
        if self.media_source_roots.urls.len()>=64 {
            return Err(Fault::exception("QuotaExceededError","Too many live MediaSource object URLs."));
        }
        let origin=host.media_source_origin().unwrap_or_else(||"null".into());
        let mut token=[0u8;16];
        crate::random::fill(&mut token).map_err(Fault::new)?;
        let mut url=String::new();
        url.try_reserve(origin.len()+43).map_err(|_|Fault::new("Cannot reserve MediaSource object URL."))?;
        url.push_str("blob:");url.push_str(&origin);url.push('/');
        for (index,byte) in token.into_iter().enumerate() {
            if matches!(index,4|6|8|10) {url.push('-')}
            use std::fmt::Write;
            write!(&mut url,"{byte:02x}").map_err(|_|Fault::new("Cannot encode MediaSource object URL."))?;
        }
        if self.media_source_roots.urls.contains_key(&url) {
            return Err(Fault::new("MediaSource object URL entropy collision."));
        }
        self.media_source_roots.urls.insert(url.clone(),*id);
        Ok(Value::String(url))
    }

    pub(super) fn revoke_media_source_object_url(&mut self,args:&[Value],host:&mut dyn Host)->Result<Value,Fault> {
        let input=args.first().cloned().unwrap_or(Value::Undefined);
        let url=self.blob_string(input,host)?;
        self.media_source_roots.urls.remove(&url);
        Ok(Value::Undefined)
    }

    pub(super) fn initialize_media_source(&mut self)->Result<(),Fault> {
        let prototype=self.new_object(None)?;
        self.store_symbol_property(prototype,self.symbol_to_string_tag.unwrap(),
            Value::String("MediaSource".into()),Some((false,false,true)))?;
        let Value::Function(getter)=self.native_function(Builtin::MediaSource(Op::ReadyState),"get readyState")? else {unreachable!()};
        self.store_accessor_property(prototype,"readyState".into(),
            Accessors{get:Some(getter),set:None},(true,true))?;
        for (name,op) in [("addSourceBuffer",Op::AddSourceBuffer),("endOfStream",Op::EndOfStream)] {
            let method=self.native_function(Builtin::MediaSource(op),name)?;
            self.store_property(prototype,name.into(),method,Some((true,true,true)))?;
        }
        let constructor=self.native_function(Builtin::MediaSource(Op::Constructor),"MediaSource")?;
        let Value::Function(id)=constructor else {unreachable!()};
        let probe=self.native_function(Builtin::MediaSource(Op::IsTypeSupported),"isTypeSupported")?;
        self.store_property(self.function_properties[id],"isTypeSupported".into(),probe,Some((true,true,true)))?;
        self.put_binding(self.global_environment,"MediaSource".into(),Some(constructor),Declaration::Var,false)?;
        self.constructor_prototype("MediaSource",Value::Object(prototype))?;
        self.media_source_roots.prototype=Some(prototype);
        Ok(())
    }

    pub(super) fn construct_media_source(&mut self,new_target:Option<usize>,host:&mut dyn Host)->Result<Value,Fault> {
        let prototype=self.deferred_instance_prototype(new_target,"MediaSource",|runtime|
            runtime.media_source_roots.prototype.map(Ordinary::Object),host)?;
        let object=self.new_object(None)?;
        self.objects[object].prototype=prototype;
        self.objects[object].media_source=Some(Data::Closed);
        Ok(Value::Object(object))
    }

    pub(super) fn media_source_builtin(&mut self,operation:Op,args:&[Value],this:Value,host:&mut dyn Host)->Result<Value,Fault> {
        if matches!(operation,Op::Constructor) {
            return Err(Fault::exception("TypeError","MediaSource constructor requires new."));
        }
        if matches!(operation,Op::IsTypeSupported) {
            // Web IDL string conversion still runs even though no codec has an
            // admitted SourceBuffer path yet.
            let input=args.first().cloned().unwrap_or(Value::Undefined);
            let _=self.blob_string(input,host)?;
            return Ok(Value::Bool(false));
        }
        let Value::Object(id)=this else {return Err(Fault::exception("TypeError","MediaSource method has an incompatible receiver."))};
        if self.object(id)?.media_source.is_none() {
            return Err(Fault::exception("TypeError","MediaSource method has an incompatible receiver."));
        }
        match operation {
            Op::ReadyState=>Ok(Value::String(match self.objects[id].media_source.unwrap() {
                Data::Closed=>"closed",Data::Open=>"open",
            }.into())),
            Op::AddSourceBuffer=>{
                let input=args.first().cloned().unwrap_or(Value::Undefined);
                let _=self.blob_string(input,host)?;
                Err(Fault::exception("NotSupportedError","No in-house MediaSource demux and decoder pair is available."))
            }
            Op::EndOfStream=>Err(Fault::exception("InvalidStateError","A closed MediaSource cannot end its stream.")),
            _=>unreachable!(),
        }
    }
}

#[cfg(test)]
#[path="media_source_tests.rs"]
mod tests;
