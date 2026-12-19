//! Original, bounded MediaSource interface foundation. No source-buffer
//! format is admitted until its demux and decoder are implemented in ChezCat.
use super::*;
use super::function_reachability::Edge;

#[derive(Clone, Copy)]
pub(super) enum Data { Closed }

#[derive(Default)]
pub(super) struct Roots { prototype: Option<usize> }
impl Roots {
    pub(super) fn reachability_edges(&self, add:&mut impl FnMut(Edge)) {
        if let Some(id)=self.prototype { add(Edge::Object(id)); }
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
            Op::ReadyState=>Ok(Value::String("closed".into())),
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
