//! Notification Center banners (`UNUserNotificationCenter`). They need an app bundle: a bare
//! binary bounces the Dock icon instead, as does an app the user denied notifications.

use std::ptr;

use block2::DynBlock;
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::class;
use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::runtime::Bool;
use objc2_foundation::NSArray;
use objc2_foundation::NSError;
use objc2_foundation::NSString;

use crate::ns::NSInteger;
use crate::ns::NSUInteger;

#[link(name = "UserNotifications", kind = "framework")]
unsafe extern "C" {}

/// `UNAuthorizationOptionSound | UNAuthorizationOptionAlert`.
const AUTHORIZATION_OPTIONS: NSUInteger = 2 | 4;
/// `NSInformationalRequest`: the Dock icon bounces once.
const INFORMATIONAL_REQUEST: NSUInteger = 10;

/// `None` without a bundle identifier, where asking for the center throws.
fn center() -> Option<Retained<AnyObject>> {
    unsafe {
        let bundle: *mut AnyObject = msg_send![class!(NSBundle), mainBundle];
        let identifier: *mut AnyObject = msg_send![bundle, bundleIdentifier];
        if identifier.is_null() {
            return None;
        }
        msg_send![class!(UNUserNotificationCenter), currentNotificationCenter]
    }
}

/// `delegate` must implement the `UNUserNotificationCenterDelegate` methods and outlive the app.
pub(crate) fn set_delegate(delegate: &AnyObject) {
    if let Some(center) = center() {
        unsafe {
            let _: () = msg_send![&*center, setDelegate: delegate];
        }
    }
}

fn request_attention() {
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: NSInteger = msg_send![app, requestUserAttention: INFORMATIONAL_REQUEST];
    }
}

/// Must run on the main thread.
pub(crate) fn show(id: &str, title: &str, body: &str) {
    let Some(center) = center() else {
        request_attention();
        return;
    };
    let id = NSString::from_str(id);
    let title = NSString::from_str(title);
    let body = NSString::from_str(body);
    // Asks the user the first time, then answers with their choice. Runs on a background queue.
    let handler = RcBlock::new({
        let center = center.clone();
        move |granted: Bool, _error: *mut NSError| {
            if !granted.as_bool() {
                DispatchQueue::main().exec_async(request_attention);
                return;
            }
            unsafe {
                let content: Retained<AnyObject> = msg_send![class!(UNMutableNotificationContent), new];
                let _: () = msg_send![&*content, setTitle: &*title];
                let _: () = msg_send![&*content, setBody: &*body];
                let sound: *mut AnyObject = msg_send![class!(UNNotificationSound), defaultSound];
                let _: () = msg_send![&*content, setSound: sound];
                let request: *mut AnyObject = msg_send![
                    class!(UNNotificationRequest),
                    requestWithIdentifier: &*id,
                    content: &*content,
                    trigger: ptr::null::<AnyObject>()
                ];
                let _: () = msg_send![
                    &*center,
                    addNotificationRequest: request,
                    withCompletionHandler: ptr::null::<DynBlock<dyn Fn(*mut NSError)>>()
                ];
            }
        }
    });
    unsafe {
        let _: () =
            msg_send![&*center, requestAuthorizationWithOptions: AUTHORIZATION_OPTIONS, completionHandler: &*handler];
    }
}

pub(crate) fn dismiss(id: &str) {
    let Some(center) = center() else {
        return;
    };
    let ids = NSArray::from_retained_slice(&[NSString::from_str(id)]);
    unsafe {
        let _: () = msg_send![&*center, removePendingNotificationRequestsWithIdentifiers: &*ids];
        let _: () = msg_send![&*center, removeDeliveredNotificationsWithIdentifiers: &*ids];
    }
}
