//! Every message between the window side and the page side, and what keeps it
//! from being written to bytes and read back. The page is meant to move to a
//! process of its own, where only plain data can cross.
use super::*;
use Barrier::*;

/// Why a message is not plain data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Barrier {
    /// The fonts of the page. Both sides change their progress.
    Fonts,
    /// A closure, in test builds only.
    Closure,
}

/// One table gives the names and the match. A variant that is missing here is
/// a compile error, and so is one that no longer exists.
macro_rules! messages {
    ($list:ident, $barriers:ident, $type:ty, $($path:pat => $name:literal [$($barrier:ident)*],)*) => {
        const $list: &[(&str, &[Barrier])] = &[$(($name, &[$($barrier),*])),*];
        #[deny(unreachable_patterns)]
        fn $barriers(message: &$type) -> (&'static str, &'static [Barrier]) {
            match message { $($path => ($name, &[$($barrier),*]),)* }
        }
    };
}

messages!(COMMANDS, command, Command<()>,
    Command::Install { .. } => "Install" [Fonts],
    Command::FinishLoading(_) => "FinishLoading" [],
    Command::Timer(_) => "Timer" [],
    Command::Startup(_) => "Startup" [],
    Command::Visibility(..) => "Visibility" [],
    Command::BeforeUnload(..) => "BeforeUnload" [],
    Command::ValidateBeforeUnloadHistory(..) => "ValidateBeforeUnloadHistory" [],
    Command::Present(_) => "Present" [],
    Command::PaintStopped(_) => "PaintStopped" [],
    Command::Animate(..) => "Animate" [],
    Command::SelectHistory(..) => "SelectHistory" [],
    Command::ScriptHistory(..) => "ScriptHistory" [],
    Command::TraverseSameDocument(..) => "TraverseSameDocument" [],
    Command::Fragment(..) => "Fragment" [],
    Command::InitialFragment(..) => "InitialFragment" [],
    Command::FocusFragment(..) => "FocusFragment" [],
    Command::BeginNavigation(..) => "BeginNavigation" [],
    Command::CancelNavigation(_) => "CancelNavigation" [],
    Command::AdmitNavigation { .. } => "AdmitNavigation" [],
    Command::StartAdmitted { .. } => "StartAdmitted" [Fonts],
    Command::InstallNavigation(_) => "InstallNavigation" [Fonts],
    Command::CollectRequests(_) => "CollectRequests" [],
    Command::Background(..) => "Background" [],
    Command::Media(..) => "Media" [],
    Command::Resource(..) => "Resource" [Fonts],
    Command::NetworkResult(..) => "NetworkResult" [],
    Command::FetchBodyReadResult(..) => "FetchBodyReadResult" [],
    Command::DynamicScript { .. } => "DynamicScript" [],
    Command::Keyboard(..) => "Keyboard" [],
    Command::Inspector(..) => "Inspector" [],
    Command::NativeInput(..) => "NativeInput" [],
    Command::PasswordFill(..) => "PasswordFill" [Fonts],
    Command::Resume(_) => "Resume" [],
    Command::ResumeForNavigation(_) => "ResumeForNavigation" [],
    Command::ResumeCommitted(_) => "ResumeCommitted" [],
    Command::ObserveDocument(..) => "ObserveDocument" [Closure],
);

messages!(COMPLETIONS, completion, Completion,
    Completion::Installed(_) => "Installed" [],
    Completion::Finished(_) => "Finished" [],
    Completion::Timer(_) => "Timer" [],
    Completion::Visibility => "Visibility" [],
    Completion::BeforeUnload(..) => "BeforeUnload" [],
    Completion::BeforeUnloadHistory(_) => "BeforeUnloadHistory" [],
    Completion::Presented { .. } => "Presented" [],
    Completion::Moved(_) => "Moved" [],
    Completion::HistorySelection(_) => "HistorySelection" [],
    Completion::ScriptHistory(_) => "ScriptHistory" [],
    Completion::HistoryTraversed(_) => "HistoryTraversed" [],
    Completion::HistoryFragment(_) => "HistoryFragment" [],
    Completion::InitialFragment(_) => "InitialFragment" [],
    Completion::FocusedFragment(_) => "FocusedFragment" [],
    Completion::NavigationPending(..) => "NavigationPending" [],
    Completion::NavigationAdmitted(_) => "NavigationAdmitted" [],
    Completion::NavigationCancelled(..) => "NavigationCancelled" [],
    Completion::NavigationRejected(_) => "NavigationRejected" [],
    Completion::Requests(..) => "Requests" [Fonts],
    Completion::Resource(_) => "Resource" [],
    Completion::Media(_) => "Media" [],
    Completion::DynamicScript(_) => "DynamicScript" [],
    Completion::NetworkResult(_) => "NetworkResult" [],
    Completion::Keyboard(_) => "Keyboard" [],
    Completion::Inspector { .. } => "Inspector" [],
    Completion::NativeInput(_) => "NativeInput" [],
    Completion::PasswordFilled(_) => "PasswordFilled" [],
    Completion::Hover => "Hover" [],
    Completion::Resumed => "Resumed" [],
    Completion::Failed(_) => "Failed" [],
    Completion::Retired => "Retired" [],
);

fn blocked<'a>(list: &[(&'a str, &[Barrier])], barrier: Barrier) -> Vec<&'a str> {
    list.iter().filter(|(_, barriers)| barriers.contains(&barrier)).map(|(name, _)| *name).collect()
}

#[test]
fn messages_that_are_not_plain_data_are_known() {
    let (_session, tab, _) = super::tests::session_tabs();
    let page_key = PageKey { tab, document: 1, generation: 1 };
    assert_eq!(command(&Command::BeforeUnload(page_key)), ("BeforeUnload", &[][..]));
    assert_eq!(command(&Command::ObserveDocument(page_key, Box::new(|_| {}))), ("ObserveDocument", &[Closure][..]));
    assert_eq!(completion(&Completion::Retired), ("Retired", &[][..]));
    assert_eq!((COMMANDS.len(), COMPLETIONS.len()), (36, 31));
    for list in [COMMANDS, COMPLETIONS] {
        let names: std::collections::BTreeSet<_> = list.iter().map(|(name, _)| name).collect();
        assert_eq!(names.len(), list.len(), "a message is listed twice");
    }
    // A line goes when its messages become plain. None may be added.
    assert_eq!(blocked(COMMANDS, Fonts), ["Install", "StartAdmitted", "InstallNavigation", "Resource", "PasswordFill"]);
    assert_eq!(blocked(COMMANDS, Closure), ["ObserveDocument"]);
    assert_eq!(blocked(COMPLETIONS, Fonts), ["Requests"]);
    assert!(blocked(COMPLETIONS, Closure).is_empty());
}
