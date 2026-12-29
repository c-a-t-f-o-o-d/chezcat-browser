//! Every message between the window side and the page side, and what keeps it
//! from being written to bytes and read back. The page is meant to move to a
//! process of its own, where only plain data can cross.
use super::*;
use super::super::page_startup::PageStartup;
use crate::wire::Wire;
use Barrier::*;

/// Why a message is not plain data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Barrier {
    /// A closure, in test builds only.
    Closure,
    /// It is plain data, but nobody wrote its byte form yet.
    Unwritten,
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

messages!(COMMANDS, command, Command<PageStartup<'static>>,
    Command::Install { .. } => "Install" [],
    Command::FinishLoading(_) => "FinishLoading" [],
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
    Command::StartAdmitted { .. } => "StartAdmitted" [],
    Command::InstallNavigation(_) => "InstallNavigation" [],
    Command::Background(..) => "Background" [],
    Command::Media(..) => "Media" [],
    Command::Resource(..) => "Resource" [],
    Command::NetworkResult(..) => "NetworkResult" [],
    Command::FetchBodyReadResult(..) => "FetchBodyReadResult" [],
    Command::DynamicScript { .. } => "DynamicScript" [],
    Command::Keyboard(..) => "Keyboard" [],
    Command::Inspector(..) => "Inspector" [],
    Command::NativeInput(..) => "NativeInput" [],
    Command::PasswordFill(..) => "PasswordFill" [],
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
    Completion::Requests(..) => "Requests" [],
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

/// What crosses beside the commands and their results. The compiler does not
/// know this list, so whoever adds a way between the two sides adds a line.
/// `PasswordFill` has a whole view in it, so the round trip covers that too.
const LANES: &[(&str, &[Barrier])] = &[
    ("requested view", &[]),
    ("finished frame", &[]),
    ("page load", &[]),
    ("stops", &[]),
    ("transfers", &[]),
];

fn blocked<'a>(list: &[(&'a str, &[Barrier])], barrier: Barrier) -> Vec<&'a str> {
    let mut names: Vec<_> = list.iter().filter(|(_, barriers)| barriers.contains(&barrier)).map(|(name, _)| *name).collect();
    names.sort_unstable();
    names
}

#[test]
fn messages_that_are_not_plain_data_are_known() {
    let (_session, tab, _) = super::tests::session_tabs();
    let page_key = PageKey { tab, document: 1, generation: 1 };
    assert_eq!(command(&Command::BeforeUnload(page_key)), ("BeforeUnload", &[][..]));
    assert_eq!(command(&Command::ObserveDocument(page_key, Box::new(|_| {}))), ("ObserveDocument", &[Closure][..]));
    assert_eq!(completion(&Completion::Retired), ("Retired", &[][..]));
    assert_eq!((COMMANDS.len(), COMPLETIONS.len()), (33, 31));
    for list in [COMMANDS, COMPLETIONS] {
        let names: std::collections::BTreeSet<_> = list.iter().map(|(name, _)| name).collect();
        assert_eq!(names.len(), list.len(), "a message is listed twice");
    }
    // A line goes when its messages become plain. None may be added.
    assert_eq!(blocked(COMMANDS, Closure), ["ObserveDocument"]);
    assert!(blocked(COMPLETIONS, Closure).is_empty());
    assert!(blocked(COMMANDS, Unwritten).is_empty());
    assert!(blocked(COMPLETIONS, Unwritten).is_empty());
    assert!(blocked(LANES, Unwritten).is_empty());
}

/// Every message without a barrier goes to bytes and back, with every variant
/// of every type in it.
#[test]
fn plain_messages_survive_as_bytes() {
    let mut pick = crate::wire::Pick::default();
    let (mut commands, mut completions) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
    // Rare choices lie deep. A fixed row of choices ends the loop at the same round every time.
    for round in 0.. {
        if round >= 600 && pick.unseen().is_empty() { break; }
        assert!(round < 20_000, "never chosen: {:?}", pick.unseen());
        let message = Command::<PageStartup<'static>>::any_some(&mut pick);
        crate::wire::check(&message, |message, out| assert!(message.write_some(out)), Command::read_some);
        commands.insert(command(&message).0);
        assert_eq!(command(&message), command(&message.across(Side::TEST)));
        crate::wire::check(&Stop::any(&mut pick), Stop::write, Stop::read);
        if round % 8 == 0 {
            // With what the lines of a page process put around them.
            crate::wire::check(&Envelope::<PageStartup<'static>>::any(&mut pick), Envelope::write, Envelope::read);
            crate::wire::check(&Event::any(&mut pick), Event::write, Event::read);
        }
        let message = Completion::any_some(&mut pick);
        crate::wire::check(&message, |message, out| assert!(message.write_some(out)), Completion::read_some);
        completions.insert(completion(&message).0);
        assert_eq!(completion(&message), completion(&message.across(Side::TEST)));
    }
    let plain = |list: &[(&'static str, &[Barrier])]| list.iter().filter(|(_, barriers)| barriers.is_empty())
        .map(|(name, _)| *name).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(commands, plain(COMMANDS));
    assert_eq!(completions, plain(COMPLETIONS));
}

#[test]
fn a_message_without_a_byte_form_crosses_as_it_is() {
    let (_session, tab, _) = super::tests::session_tabs();
    let page_key = PageKey { tab, document: 1, generation: 1 };
    let (sender, seen) = mpsc::channel::<()>();
    let observe = Command::<()>::ObserveDocument(page_key, Box::new(move |_| drop(sender)));
    let mut bytes = crate::wire::Output::new();
    assert!(!observe.write_some(&mut bytes) && bytes.is_empty());
    assert!(matches!(observe.across(Side::TEST), Command::ObserveDocument(key, _) if key == page_key));
    assert_eq!(seen.try_recv(), Err(TryRecvError::Disconnected));
}

/// A message that names a record is refused on the line of another page. The
/// others are plain data without any number.
#[test]
fn messages_with_numbers_belong_to_the_page_of_their_line() {
    let mut pick = crate::wire::Pick::default();
    let (mut commands, mut completions) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
    let other = Side::new();
    let refused = |bytes: &[u8], read: &dyn Fn(&mut crate::wire::Input<'_>) -> Option<crate::wire::Broken>| match read(&mut crate::wire::Input::of(other, bytes)) {
        Some(reason) => { assert_eq!(reason, crate::wire::Broken::Value); true }
        None => false,
    };
    for round in 0.. {
        if round >= 600 && pick.unseen().is_empty() { break; }
        assert!(round < 20_000, "never chosen: {:?}", pick.unseen());
        let (message, mut bytes) = (Command::<PageStartup<'static>>::any_some(&mut pick), crate::wire::Output::new());
        assert!(message.write_some(&mut bytes));
        if refused(&bytes, &|input| Command::<PageStartup<'static>>::read_some(input).err()) { commands.insert(command(&message).0); }
        let (message, mut bytes) = (Completion::any_some(&mut pick), crate::wire::Output::new());
        assert!(message.write_some(&mut bytes));
        if refused(&bytes, &|input| Completion::read_some(input).err()) { completions.insert(completion(&message).0); }
    }
    // The cookies of a document that starts. The line of a player is a name
    // that means nothing on another line.
    assert_eq!(commands.into_iter().collect::<Vec<_>>(), ["Install", "InstallNavigation", "StartAdmitted"]);
    // What a page tells names no record.
    assert_eq!(completions.into_iter().collect::<Vec<_>>(), [""; 0]);
}
