//! macOS: receive files opened from Finder ("Open With", double click, drop on the Dock icon).
//!
//! winit's application delegate does not implement `application:openURLs:`, so the
//! `kAEOpenDocuments` Apple Event is handled directly. The handler is installed when the
//! application is about to finish launching, which is where AppKit expects it and early enough
//! to receive the documents the app was launched with.

use std::ptr::NonNull;
use std::sync::{Mutex, OnceLock};

use block2::RcBlock;
use eframe::egui;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{define_class, msg_send, sel, AllocAnyThread};
use objc2_foundation::{NSAppleEventDescriptor, NSNotification, NSNotificationCenter, NSObjectProtocol, NSString, NSURL};

const K_CORE_EVENT_CLASS: u32 = u32::from_be_bytes(*b"aevt");
const K_AE_OPEN_DOCUMENTS: u32 = u32::from_be_bytes(*b"odoc");
const KEY_DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");

static PENDING: Mutex<Vec<String>> = Mutex::new(Vec::new());
static CONTEXT: OnceLock<egui::Context> = OnceLock::new();

struct Installed {
    _observer: Retained<ProtocolObject<dyn NSObjectProtocol>>,
    _handler: Retained<OpenHandler>,
}
// Only touched on the main thread; kept alive for the life of the process.
unsafe impl Send for Installed {}
unsafe impl Sync for Installed {}
static INSTALLED: OnceLock<Installed> = OnceLock::new();

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "ClassicPlayerOpenHandler"]
    struct OpenHandler;

    impl OpenHandler {
        #[unsafe(method(handleOpenDocuments:withReplyEvent:))]
        fn handle_open_documents(&self, event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            let paths = unsafe { document_paths(event) };
            if paths.is_empty() {
                return;
            }
            if let Ok(mut pending) = PENDING.lock() {
                pending.extend(paths);
            }
            if let Some(ctx) = CONTEXT.get() {
                ctx.request_repaint();
            }
        }
    }
);

impl OpenHandler {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

unsafe fn document_paths(event: &NSAppleEventDescriptor) -> Vec<String> {
    let list: Option<Retained<NSAppleEventDescriptor>> =
        unsafe { msg_send![event, paramDescriptorForKeyword: KEY_DIRECT_OBJECT] };
    let Some(list) = list else { return Vec::new() };
    let count: isize = unsafe { msg_send![&*list, numberOfItems] };
    let mut paths = Vec::new();
    // A single document may arrive as a bare descriptor (count 0) instead of a list.
    let items: Vec<Retained<NSAppleEventDescriptor>> = if count <= 0 {
        vec![list]
    } else {
        (1..=count)
            .filter_map(|i| unsafe { msg_send![&*list, descriptorAtIndex: i] })
            .collect()
    };
    for item in items {
        let url: Option<Retained<NSURL>> = unsafe { msg_send![&*item, fileURLValue] };
        if let Some(path) = url.and_then(|u| u.path()) {
            paths.push(path.to_string());
        }
    }
    paths
}

/// Call before the event loop starts.
pub fn install() {
    if INSTALLED.get().is_some() {
        return;
    }
    let handler = OpenHandler::new();
    let target = handler.clone();
    let block = RcBlock::new(move |_note: NonNull<NSNotification>| unsafe {
        let manager: Retained<AnyObject> =
            msg_send![objc2::class!(NSAppleEventManager), sharedAppleEventManager];
        let _: () = msg_send![
            &*manager,
            setEventHandler: &*target,
            andSelector: sel!(handleOpenDocuments:withReplyEvent:),
            forEventClass: K_CORE_EVENT_CLASS,
            andEventID: K_AE_OPEN_DOCUMENTS
        ];
    });
    let name = NSString::from_str("NSApplicationWillFinishLaunchingNotification");
    let observer = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(&name),
            None,
            None,
            &block,
        )
    };
    let _ = INSTALLED.set(Installed { _observer: observer, _handler: handler });
}

/// Lets the handler wake the UI when documents arrive.
pub fn set_context(ctx: &egui::Context) {
    let _ = CONTEXT.set(ctx.clone());
}

/// Documents received since the last call.
pub fn take_opened() -> Vec<String> {
    PENDING.lock().map(|mut p| std::mem::take(&mut *p)).unwrap_or_default()
}

// ---- Default application (Options → Formats, --regvid / --regaud / --regall) ----
//
// NSWorkspace's setDefaultApplicationAtURL:toOpenContentType: (macOS 12+). The older
// LSSetDefaultRoleHandlerForContentType reports success but no longer changes anything.

#[link(name = "UniformTypeIdentifiers", kind = "framework")]
unsafe extern "C" {}

/// Where to point LaunchServices when not running from the app bundle (e.g. `cargo run`).
const INSTALLED_APP: &str = "/Applications/ClassicPlayer.app";

/// Makes this app the default for `conforming_to` and for the type of each extension
/// (resolved within `conforming_to`, so "ts" is a transport stream, not TypeScript).
/// Extensions without a declared type are skipped. Returns the number of types set and the failures.
pub fn set_default_for(extensions: &[&str], conforming_to: &str) -> (usize, Vec<String>) {
    use objc2_foundation::{NSBundle, NSError};
    let bundle = NSBundle::mainBundle().bundleURL();
    let app = if bundle.path().is_some_and(|p| p.to_string().ends_with(".app")) {
        bundle
    } else {
        NSURL::fileURLWithPath(&NSString::from_str(INSTALLED_APP))
    };
    let ut = objc2::class!(UTType);
    let parent: Option<Retained<AnyObject>> =
        unsafe { msg_send![ut, typeWithIdentifier: &*NSString::from_str(conforming_to)] };
    let Some(parent) = parent else { return (0, vec![format!("{conforming_to}: unknown type")]) };
    let mut seen = std::collections::BTreeSet::from([conforming_to.to_owned()]);
    let mut types = vec![(conforming_to.to_owned(), parent.clone())];
    for ext in extensions {
        let t: Option<Retained<AnyObject>> = unsafe {
            msg_send![ut, typeWithFilenameExtension: &*NSString::from_str(ext), conformingToType: &*parent]
        };
        let Some(t) = t else { continue };
        let id: Retained<NSString> = unsafe { msg_send![&*t, identifier] };
        let id = id.to_string();
        if !id.starts_with("dyn.") && seen.insert(id.clone()) {
            types.push((id, t));
        }
    }
    let workspace: Retained<AnyObject> = unsafe { msg_send![objc2::class!(NSWorkspace), sharedWorkspace] };
    let mut failed = Vec::new();
    for (id, t) in &types {
        let (tx, rx) = std::sync::mpsc::channel::<Option<String>>();
        // The completion handler runs on a background queue, so waiting here does not deadlock.
        let done = RcBlock::new(move |error: *mut NSError| {
            let message = unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string());
            let _ = tx.send(message);
        });
        let _: () = unsafe {
            msg_send![&*workspace, setDefaultApplicationAtURL: &*app, toOpenContentType: &**t, completionHandler: &*done]
        };
        match rx.recv_timeout(std::time::Duration::from_secs(5)) {
            Ok(None) => {}
            Ok(Some(e)) => failed.push(format!("{id}: {e}")),
            Err(_) => failed.push(format!("{id}: no answer")),
        }
    }
    (types.len() - failed.len(), failed)
}

// ---- Always on Top ----

/// NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorFullScreenAuxiliary.
const ON_TOP_BEHAVIOR: usize = (1 << 0) | (1 << 8);

/// With "on top", also show the window on every desktop (Space) and over full-screen apps,
/// like a picture-in-picture window; the floating level itself is set by winit.
pub fn follow_all_spaces(on: bool) {
    unsafe {
        let app: Retained<AnyObject> = msg_send![objc2::class!(NSApplication), sharedApplication];
        let windows: Retained<AnyObject> = msg_send![&*app, windows];
        let count: usize = msg_send![&*windows, count];
        for i in 0..count {
            let window: Retained<AnyObject> = msg_send![&*windows, objectAtIndex: i];
            let behavior: usize = msg_send![&*window, collectionBehavior];
            let behavior = if on { behavior | ON_TOP_BEHAVIOR } else { behavior & !ON_TOP_BEHAVIOR };
            let _: () = msg_send![&*window, setCollectionBehavior: behavior];
        }
    }
}
