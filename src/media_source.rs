//! Original, bounded MediaSource interface and IVF test format. Web codecs
//! remain unavailable until their demux and decoders are implemented here.
use super::*;
use super::function_reachability::Edge;

#[derive(Clone, Copy)]
pub(super) enum Data { Closed, Open, Ended }

pub(super) struct BufferData {
    owner: usize,
    bytes: Vec<u8>,
    ready: bool,
    completed: bool,
}

// IVF permits a finite declared frame count. Once every declared complete
// packet has arrived, the existing decoder can consume the genuine asset
// before endOfStream. A zero count has no finite completion marker and waits
// for endOfStream. This probe only signals readiness; Clip::load validates it.
fn finite_ivf_complete(bytes:&[u8])->bool {
    if bytes.len()<32 || bytes.get(..4)!=Some(b"DKIF") || bytes.get(8..12)!=Some(b"VP80") {
        return false;
    }
    let count=u32::from_le_bytes(bytes[24..28].try_into().unwrap());
    if count==0 {return false}
    let mut at=32usize;
    for _ in 0..count {
        let Some(header)=bytes.get(at..at.saturating_add(12)) else {return false};
        let size=u32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
        if size==0 {return false}
        let Some(end)=at.checked_add(12).and_then(|n|n.checked_add(size)) else {return false};
        if end>bytes.len() {return false}
        at=end;
    }
    at==bytes.len()
}

#[derive(Default)]
pub(super) struct Roots {
    prototype: Option<usize>,
    urls: std::collections::BTreeMap<String,usize>,
    attached: Option<usize>,
    buffer: Option<usize>,
    appended_bytes: usize,
}
impl Roots {
    pub(super) fn reachability_edges(&self, add:&mut impl FnMut(Edge)) {
        if let Some(id)=self.prototype { add(Edge::Object(id)); }
        for &id in self.urls.values() { add(Edge::Object(id)); }
        if let Some(id)=self.attached { add(Edge::Object(id)); }
        if let Some(id)=self.buffer { add(Edge::Object(id)); }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Op { Constructor, ReadyState, IsTypeSupported, AddSourceBuffer, EndOfStream, AppendBuffer, Updating }
impl Op {
    pub(super) fn arity(self)->usize {
        usize::from(matches!(self,Self::IsTypeSupported|Self::AddSourceBuffer|Self::AppendBuffer))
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
        if let Some(buffer_id)=self.media_source_roots.buffer.take() {
            if let Some(buffer)=self.objects.get_mut(buffer_id).and_then(|object|object.source_buffer.as_mut()) {
                buffer.bytes.clear();
                buffer.ready=false;
            }
        }
        self.media_source_roots.appended_bytes=0;
        if let Some(id)=self.media_source_roots.attached.take() {
            if let Some(object)=self.objects.get_mut(id) {object.media_source=Some(Data::Closed)}
        }
    }

    pub(crate) fn take_media_source_bytes(&mut self)->Option<Vec<u8>> {
        let id=self.media_source_roots.buffer?;
        let buffer=self.objects.get_mut(id)?.source_buffer.as_mut()?;
        if !buffer.ready {return None}
        buffer.ready=false;
        buffer.completed=true;
        let bytes=std::mem::take(&mut buffer.bytes);
        self.media_source_roots.appended_bytes-=bytes.len();
        Some(bytes)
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
            let mime=self.blob_string(input,host)?;
            return Ok(Value::Bool(mime.eq_ignore_ascii_case("video/x-ivf")));
        }
        if matches!(operation,Op::AppendBuffer|Op::Updating) {
            let Value::Object(id)=this else {return Err(Fault::exception("TypeError","SourceBuffer method has an incompatible receiver."))};
            let Some(buffer)=self.object(id)?.source_buffer.as_ref() else {return Err(Fault::exception("TypeError","SourceBuffer method has an incompatible receiver."))};
            if matches!(operation,Op::Updating) {return Ok(Value::Bool(false))}
            if buffer.ready || buffer.completed {
                return Err(Fault::exception("InvalidStateError","The finite IVF SourceBuffer asset is complete."));
            }
            let owner=buffer.owner;
            if self.media_source_roots.attached!=Some(owner) || !matches!(self.objects[owner].media_source,Some(Data::Open)) {
                return Err(Fault::exception("InvalidStateError","SourceBuffer is not attached to an open MediaSource."));
            }
            let input=args.first().cloned().unwrap_or(Value::Undefined);
            let range=self.binary_source_range(&input)?;
            let bytes=self.binary_source_bytes(range)?;
            if self.media_source_roots.appended_bytes.checked_add(bytes.len()).is_none_or(|total|total>16*1024*1024) {
                return Err(Fault::exception("QuotaExceededError","MediaSource buffers exceed 16 MiB."));
            }
            let copy=bytes.to_vec();
            self.objects[id].source_buffer.as_mut().unwrap().bytes.extend_from_slice(&copy);
            self.media_source_roots.appended_bytes+=copy.len();
            let buffer=self.objects[id].source_buffer.as_mut().unwrap();
            buffer.ready=finite_ivf_complete(&buffer.bytes);
            return Ok(Value::Undefined);
        }
        let Value::Object(id)=this else {return Err(Fault::exception("TypeError","MediaSource method has an incompatible receiver."))};
        if self.object(id)?.media_source.is_none() {
            return Err(Fault::exception("TypeError","MediaSource method has an incompatible receiver."));
        }
        match operation {
            Op::ReadyState=>Ok(Value::String(match self.objects[id].media_source.unwrap() {
                Data::Closed=>"closed",Data::Open=>"open",Data::Ended=>"ended",
            }.into())),
            Op::AddSourceBuffer=>{
                let input=args.first().cloned().unwrap_or(Value::Undefined);
                let mime=self.blob_string(input,host)?;
                if !mime.eq_ignore_ascii_case("video/x-ivf") {
                    return Err(Fault::exception("NotSupportedError","No in-house decoder for this SourceBuffer format."));
                }
                if self.media_source_roots.attached!=Some(id) || !matches!(self.objects[id].media_source,Some(Data::Open)) {
                    return Err(Fault::exception("InvalidStateError","MediaSource is not open."));
                }
                if self.media_source_roots.buffer.is_some() {
                    return Err(Fault::exception("QuotaExceededError","Only one IVF SourceBuffer is supported."));
                }
                let object=self.new_object(None)?;
                self.objects[object].source_buffer=Some(BufferData{owner:id,bytes:Vec::new(),ready:false,completed:false});
                self.store_symbol_property(object,self.symbol_to_string_tag.unwrap(),Value::String("SourceBuffer".into()),Some((false,false,true)))?;
                let append=self.native_function(Builtin::MediaSource(Op::AppendBuffer),"appendBuffer")?;
                self.store_property(object,"appendBuffer".into(),append,Some((true,true,true)))?;
                let Value::Function(getter)=self.native_function(Builtin::MediaSource(Op::Updating),"get updating")? else {unreachable!()};
                self.store_accessor_property(object,"updating".into(),Accessors{get:Some(getter),set:None},(true,true))?;
                self.media_source_roots.buffer=Some(object);
                Ok(Value::Object(object))
            }
            Op::EndOfStream=>{
                if self.media_source_roots.attached!=Some(id) || !matches!(self.objects[id].media_source,Some(Data::Open)) {
                    return Err(Fault::exception("InvalidStateError","MediaSource is not open."));
                }
                let Some(buffer)=self.media_source_roots.buffer else {return Err(Fault::exception("InvalidStateError","MediaSource has no SourceBuffer."))};
                if self.objects[buffer].source_buffer.as_ref().is_none_or(|b|b.bytes.is_empty()&&!b.completed) {
                    return Err(Fault::exception("InvalidStateError","SourceBuffer has no data."));
                }
                if !self.objects[buffer].source_buffer.as_ref().unwrap().completed {
                    self.objects[buffer].source_buffer.as_mut().unwrap().ready=true;
                }
                self.objects[id].media_source=Some(Data::Ended);
                Ok(Value::Undefined)
            },
            _=>unreachable!(),
        }
    }
}

#[cfg(test)]
#[path="media_source_tests.rs"]
mod tests;
