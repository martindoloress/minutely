//! Notifications through UNUserNotificationCenter, so clicking one can act on it
//! (open the meeting, or show why its notes failed).
//!
//! Each notification's identifier says what a click does (see `jobs::clicked`).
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
    use objc2_foundation::{NSArray, NSBundle, NSError, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
        UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
        UNUserNotificationCenter, UNUserNotificationCenterDelegate,
    };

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
                if let Some(app) = super::APP.get() {
                    crate::jobs::clicked(app, &id);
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
        let done = block2::RcBlock::new(|granted: Bool, error: *mut NSError| {
            if !granted.as_bool() {
                let error = unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string());
                eprintln!("minutely: notifications not allowed ({})", error.unwrap_or_else(|| "turned off in System Settings".into()));
            }
        });
        center.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert, &done);
    }

    pub fn post(id: &str, title: &str, body: &str) {
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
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
    // "Notes ready" names the meeting: keep its title out of the log.
    if id.starts_with("meeting:") {
        eprintln!("minutely: notify {id}: notes ready");
    } else {
        eprintln!("minutely: notify {title}: {body}");
    }
    #[cfg(target_os = "macos")]
    if mac::available() {
        mac::post(id, title, body);
        return true;
    }
    false
}

/// Takes a notification away once it no longer applies (the call audio came back).
pub fn remove(id: &str) {
    #[cfg(target_os = "macos")]
    if mac::available() {
        mac::remove(id);
    }
}
