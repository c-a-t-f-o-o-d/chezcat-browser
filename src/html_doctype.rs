//! DOCTYPE tokens and the document mode they select.
//! https://html.spec.whatwg.org/multipage/parsing.html#the-initial-insertion-mode
use super::{DocumentTypeData,DocumentMode};

/// Missing parts differ from empty ones, both for the mode and for strict readers.
#[derive(Debug,Default)]
pub(super) struct Token {
    pub(super) name:Option<String>,
    pub(super) public:Option<String>,
    pub(super) system:Option<String>,
    pub(super) force_quirks:bool,
}

impl Token {
    pub(super) fn into_node(self)->(DocumentTypeData,DocumentMode){
        let name=self.name.unwrap_or_default();
        let mode=super::document_mode::for_token(&name,self.public.as_deref(),self.system.as_deref(),self.force_quirks);
        (DocumentTypeData{name:name.into(),public_id:self.public.unwrap_or_default().into(),system_id:self.system.unwrap_or_default().into()},mode)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::tokenizer::{Token as TokenKind,Tokenizer};
    #[test]
    fn native_document_records_token_boundaries_nulls_quotes_and_force_quirks_are_real(){
        for (source,name,public,system,mode) in [
            (" html>","html","","",DocumentMode::NoQuirks),
            ("html>","html","","",DocumentMode::NoQuirks),
            (">tail","","","",DocumentMode::Quirks),
            (" html PUBLIC\"p\"'s'>tail","html","p","s",DocumentMode::NoQuirks),
            (" html SYSTEM 'x>tail","html","","x",DocumentMode::Quirks),
            (" html SYSTEM 'x' trailing","html","","x",DocumentMode::NoQuirks),
            (" html PUBLIC","html","","",DocumentMode::Quirks),
            (" html PUBLIC 'a\0b'>","html","a\u{fffd}b","",DocumentMode::NoQuirks),
            (" html PUBLIC '-//W3C//DTD XHTML 1.0 Transitional//EN'>","html","-//W3C//DTD XHTML 1.0 Transitional//EN","",DocumentMode::LimitedQuirks),
            (" html PUBLIC '-//W3C//DTD HTML 4.01 Transitional//EN' ''>","html","-//W3C//DTD HTML 4.01 Transitional//EN","",DocumentMode::Quirks),
            (" html PUBLIC '-//W3C//DTD HTML 4.01 Transitional//EN' 'native'>","html","-//W3C//DTD HTML 4.01 Transitional//EN","native",DocumentMode::LimitedQuirks),
        ] {
            let source=format!("<!DocType{source}");
            let mut tokenizer=Tokenizer::new();
            let TokenKind::Doctype(token)=tokenizer.next(&source,true,false,None).unwrap() else{panic!("{source}")};
            let (data,actual)=token.into_node();
            assert_eq!(data.name,name,"{source}");assert_eq!(data.public_id,public,"{source}");assert_eq!(data.system_id,system,"{source}");assert_eq!(actual,mode,"{source}");
            let rest=match tokenizer.next(&source,true,false,None).unwrap(){TokenKind::Characters(text)=>text.into_owned(),_=>String::new()};
            assert_eq!(rest,source.split_once('>').map_or("",|(_,tail)|tail),"{source}");
        }
    }
    #[test]
    fn native_document_records_doctype_token_scan_checks_cancellation_before_publication(){
        let source=format!("<!doctype html SYSTEM '{}", "x".repeat(32768));let calls=std::cell::Cell::new(0);
        let check=||{calls.set(calls.get()+1);if calls.get()==2{Err("original cancellation".into())}else{Ok(())}};
        assert!(Tokenizer::new().next(&source,true,false,Some(&check)).is_err());assert_eq!(calls.get(),2);
    }
    #[test]
    fn native_document_records_mode_classification_keeps_three_modes_and_case_rules(){
        let classify=super::super::document_mode::for_token;
        assert_eq!(classify("html",Some("-//ietf//dtd html 2.0//en"),None,false),DocumentMode::Quirks);
        assert_eq!(classify("html",Some("unrecognized-public"),None,false),DocumentMode::NoQuirks);
        assert_eq!(classify("html",None,Some("about:legacy-compat"),false),DocumentMode::NoQuirks);
        assert_eq!(classify("html",None,Some("HTTP://WWW.IBM.COM/data/dtd/v11/ibmxhtml1-transitional.dtd"),false),DocumentMode::Quirks);
        assert_eq!(classify("html",None,None,true),DocumentMode::Quirks);
        assert_ne!(DocumentMode::LimitedQuirks,DocumentMode::NoQuirks);
        assert_eq!(DocumentMode::LimitedQuirks.compat_mode(),"CSS1Compat");
    }
}
