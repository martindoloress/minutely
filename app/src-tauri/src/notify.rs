//! Notifications through UNUserNotificationCenter, so clicking one can act on it
//! (open the meeting, or show why its notes failed).
//!
//! Each notification's identifier says what a click does (see `jobs::clicked`).
//! The prompt to record and the "Recording…" notice also have a button (a
//! category, see `Buttons`), handled by `calls::button`.
//! Notifications need a bundle identifier, so they only work in the built
//! Minutely.app. In `tauri dev`, `post` returns false and callers fall back.

use std::sync::OnceLock;

use tauri::AppHandle;

static APP: OnceLock<AppHandle> = OnceLock::new();

#[cfg(target_os = "macos")]
mod mac {
    use objc2::rc::Retained;
    use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{define_class, msg_send, AnyThread};
    use objc2_foundation::{NSArray, NSBundle, NSError, NSSet, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationAction,
        UNNotificationActionOptions, UNNotificationCategory, UNNotificationCategoryOptions,
        UNNotificationDefaultActionIdentifier, UNNotificationPresentationOptions, UNNotificationRequest,
        UNNotificationResponse, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
    };

    use super::Buttons;

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "MinutelyNotificationDelegate"]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl UNUserNotificationCenterDelegate for Delegate {
            /// Show banners even while Minutely is the active app (it is after a dialog).
            #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
            fn will_present(
                &self,
                _center: &UNUserNotificationCenter,
                _notification: &UNNotification,
                handler: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
            ) {
                handler.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,));
            }

            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn did_receive(
                &self,
                _center: &UNUserNotificationCenter,
                response: &UNNotificationResponse,
                handler: &block2::DynBlock<dyn Fn()>,
            ) {
                let id = response.notification().request().identifier().to_string();
                let action = response.actionIdentifier();
                if let Some(app) = super::APP.get() {
                    if &*action == unsafe { UNNotificationDefaultActionIdentifier } {
                        crate::jobs::clicked(app, &id);
                    } else {
                        crate::calls::button(app, &id, &action.to_string());
                    }
                }
                handler.call(());
            }
        }
    );

    pub fn available() -> bool {
        NSBundle::mainBundle().bundleIdentifier().is_some()
    }

    pub fn init() {
        let center = UNUserNotificationCenter::currentNotificationCenter();
        let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        // The center holds its delegate weakly; this one lives as long as the app.
        std::mem::forget(delegate);
        let categories: Vec<_> = [Buttons::Record, Buttons::Stop]
            .into_iter()
            .map(|b| {
                let (button, title) = b.button();
                let action = UNNotificationAction::actionWithIdentifier_title_options(
                    &NSString::from_str(button),
                    &NSString::from_str(title),
                    UNNotificationActionOptions::empty(),
                );
                UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
                    &NSString::from_str(b.category()),
                    &NSArray::from_retained_slice(&[action]),
                    &NSArray::new(),
                    UNNotificationCategoryOptions::empty(),
                )
            })
            .collect();
        center.setNotificationCategories(&NSSet::from_retained_slice(&categories));
        let done = block2::RcBlock::new(|granted: Bool, error: *mut NSError| {
            if !granted.as_bool() {
                let error = unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string());
                eprintln!("minutely: notifications not allowed ({})", error.unwrap_or_else(|| "turned off in System Settings".into()));
            }
        });
        center.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert, &done);
    }

    pub fn post(id: &str, title: &str, body: &str, buttons: Option<Buttons>) {
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
        if let Some(b) = buttons {
            content.setCategoryIdentifier(&NSString::from_str(b.category()));
        }
        // No sound: these often arrive during the next meeting.
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(id), &content, None);
        let done = block2::RcBlock::new(|error: *mut NSError| {
            if let Some(e) = unsafe { error.as_ref() } {
                eprintln!("minutely: notification failed: {}", e.localizedDescription());
            }
        });
        UNUserNotificationCenter::currentNotificationCenter().addNotificationRequest_withCompletionHandler(&request, Some(&done));
    }

    pub fn remove(id: &str) {
        let ids = NSArray::from_retained_slice(&[NSString::from_str(id)]);
        UNUserNotificationCenter::currentNotificationCenter().removeDeliveredNotificationsWithIdentifiers(&ids);
    }
}

/// A notification's button.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Buttons {
    /// The prompt to record a call.
    Record,
    /// "Recording ‹title›", started on its own.
    Stop,
}

impl Buttons {
    fn category(self) -> &'static str {
        match self {
            Buttons::Record => "prompt",
            Buttons::Stop => "recording",
        }
    }

    /// The button's identifier (what `calls::button` gets) and its label.
    pub fn button(self) -> (&'static str, &'static str) {
        match self {
            Buttons::Record => ("record", "Record"),
            Buttons::Stop => ("stop", "Stop"),
        }
    }
}

/// Sets up click handling and asks for permission (the first time only).
pub fn init(app: &AppHandle) {
    let _ = APP.set(app.clone());
    #[cfg(target_os = "macos")]
    if mac::available() {
        mac::init();
    } else {
        eprintln!("minutely: not running as Minutely.app, so notifications are off");
    }
}

/// Shows a notification. False when notifications can't be shown here (`tauri dev`).
pub fn post(id: &str, title: &str, body: &str) -> bool {
    post_with(id, title, body, None)
}

/// The same, with a button.
pub fn post_with(id: &str, title: &str, body: &str, buttons: Option<Buttons>) -> bool {
    // "Notes ready" and the calls' notifications name the meeting: keep titles out of the log.
    if id.starts_with("meeting:") || id.starts_with("voices:") {
        eprintln!("minutely: notify {id}: notes ready");
    } else if buttons.is_some() {
        eprintln!("minutely: notify {id}");
    } else {
        eprintln!("minutely: notify {title}: {body}");
    }
    #[cfg(target_os = "macos")]
    if mac::available() {
        mac::post(id, title, body, buttons);
        return true;
    }
    false
}

/// Asks with an alert the system shows above every app, for when notifications
/// can't be used. Waits for the answer, or until it's no longer `wanted`, which
/// closes it: true for `yes`.
pub fn alert(title: &str, body: &str, yes: &str, no: &str, wanted: impl Fn() -> bool) -> bool {
    #[cfg(target_os = "macos")]
    {
        use core_foundation::base::TCFType;
        use core_foundation::dictionary::CFDictionary;
        use core_foundation::string::CFString;
        use core_foundation_sys::base::CFRelease;
        use core_foundation_sys::user_notification::*;

        let text = unsafe {
            CFDictionary::from_CFType_pairs(&[
                (CFString::wrap_under_get_rule(kCFUserNotificationAlertHeaderKey), CFString::new(title)),
                (CFString::wrap_under_get_rule(kCFUserNotificationAlertMessageKey), CFString::new(body)),
                (CFString::wrap_under_get_rule(kCFUserNotificationDefaultButtonTitleKey), CFString::new(yes)),
                (CFString::wrap_under_get_rule(kCFUserNotificationAlternateButtonTitleKey), CFString::new(no)),
            ])
        };
        let mut error = 0;
        let alert = unsafe {
            CFUserNotificationCreate(std::ptr::null(), 0.0, kCFUserNotificationNoteAlertLevel, &mut error, text.as_concrete_TypeRef())
        };
        if alert.is_null() {
            eprintln!("minutely: couldn't show the alert ({error})");
            return false;
        }
        let mut response = kCFUserNotificationCancelResponse;
        // Not zero: no answer yet.
        let answered = loop {
            if unsafe { CFUserNotificationReceiveResponse(alert, 0.5, &mut response) } == 0 {
                break true;
            }
            if !wanted() {
                unsafe { CFUserNotificationCancel(alert) };
                break false;
            }
        };
        unsafe { CFRelease(alert as _) };
        // The low two bits are the button; the rest are flags.
        answered && response & 3 == kCFUserNotificationDefaultResponse
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (title, body, yes, no, wanted);
        false
    }
}

/// Takes a notification away once it no longer applies (the call audio came back).
pub fn remove(id: &str) {
    #[cfg(target_os = "macos")]
    if mac::available() {
        mac::remove(id);
    }
}
