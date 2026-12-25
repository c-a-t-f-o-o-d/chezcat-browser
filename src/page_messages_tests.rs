//! Every message between the window side and the page side, and what keeps it
//! from being written to bytes and read back. The page is meant to move to a
//! process of its own, where only plain data can cross.
use super::*;
use Barrier::*;

/// Why a message is not plain data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Barrier {
    /// A parsed document.
    Tree,
    /// A stop signal that both sides hold.
    Interrupt,
    /// An allowance that returns its bytes when it is dropped.
    Lease,
    /// The startup configuration, which holds the cookie session and caches.
    Context,
    /// A counter, flag or record in memory that both sides hold.
    Shared,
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
    Command::Install { .. } => "Install" [Tree Context],
    Command::FinishLoading(_) => "FinishLoading" [],
    Command::Timer(_) => "Timer" [],
    Command::Startup(_) => "Startup" [],
    Command::Visibility(..) => "Visibility" [],
    Command::BeforeUnload(..) => "BeforeUnload" [Interrupt],
    Command::ValidateBeforeUnloadHistory(..) => "ValidateBeforeUnloadHistory" [],
    Command::Present(_) => "Present" [],
    Command::PaintStopped(_) => "PaintStopped" [],
    Command::Animate(..) => "Animate" [],
    Command::SelectHistory(..) => "SelectHistory" [],
    Command::ScriptHistory(..) => "ScriptHistory" [],
    Command::TraverseSameDocument(..) => "TraverseSameDocument" [],
    Command::Fragment(..) => "Fragment" [],
    Command::InitialFragment(..) => "InitialFragment" [Interrupt],
    Command::FocusFragment(..) => "FocusFragment" [Interrupt],
    Command::BeginNavigation(..) => "BeginNavigation" [],
    Command::CancelNavigation(_) => "CancelNavigation" [],
    Command::AdmitNavigation { .. } => "AdmitNavigation" [],
    Command::StartAdmitted { .. } => "StartAdmitted" [Tree Context],
    Command::InstallNavigation(_) => "InstallNavigation" [Tree Context],
    Command::CollectRequests(_) => "CollectRequests" [],
    Command::Background(..) => "Background" [],
    Command::Media(..) => "Media" [Shared],
    Command::Resource(..) => "Resource" [Shared],
    Command::NetworkResult(..) => "NetworkResult" [Lease Shared],
    Command::FetchBodyReadResult(..) => "FetchBodyReadResult" [],
    Command::DynamicScript { .. } => "DynamicScript" [Lease Shared],
    Command::Keyboard(..) => "Keyboard" [],
    Command::Inspector(..) => "Inspector" [],
    Command::NativeInput(..) => "NativeInput" [Shared],
    Command::PasswordFill(..) => "PasswordFill" [Shared],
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
    Completion::Requests(..) => "Requests" [Lease Shared],
    Completion::Resource(_) => "Resource" [Shared],
    Completion::Media(_) => "Media" [Shared],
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
    assert_eq!(command(&Command::BeforeUnload(page_key, ExecutionInterrupt::new())), ("BeforeUnload", &[Interrupt][..]));
    assert_eq!(completion(&Completion::Retired), ("Retired", &[][..]));
    assert_eq!((COMMANDS.len(), COMPLETIONS.len()), (36, 31));
    for list in [COMMANDS, COMPLETIONS] {
        let names: std::collections::BTreeSet<_> = list.iter().map(|(name, _)| name).collect();
        assert_eq!(names.len(), list.len(), "a message is listed twice");
    }
    // A line goes when its messages become plain. None may be added.
    assert_eq!(blocked(COMMANDS, Tree), ["Install", "StartAdmitted", "InstallNavigation"]);
    assert_eq!(blocked(COMMANDS, Context), ["Install", "StartAdmitted", "InstallNavigation"]);
    assert_eq!(blocked(COMMANDS, Interrupt), ["BeforeUnload", "InitialFragment", "FocusFragment"]);
    assert_eq!(blocked(COMMANDS, Lease), ["NetworkResult", "DynamicScript"]);
    assert_eq!(blocked(COMMANDS, Shared), ["Media", "Resource", "NetworkResult", "DynamicScript", "NativeInput", "PasswordFill"]);
    assert_eq!(blocked(COMMANDS, Closure), ["ObserveDocument"]);
    assert_eq!(blocked(COMPLETIONS, Lease), ["Requests"]);
    assert_eq!(blocked(COMPLETIONS, Shared), ["Requests", "Resource", "Media"]);
    for barrier in [Tree, Context, Interrupt, Closure] {
        assert!(blocked(COMPLETIONS, barrier).is_empty(), "{barrier:?}");
    }
}
