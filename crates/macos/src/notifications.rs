//! Scheduled system notifications. macOS keeps and delivers them itself, also
//! while the app is not running.

use std::sync::OnceLock;

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, AnyThread};
use objc2_foundation::{NSArray, NSBundle, NSCalendar, NSCalendarUnit, NSDate, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNCalendarNotificationTrigger, UNMutableNotificationContent, UNNotification,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse, UNNotificationSound,
    UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};

type ClickHandler = Box<dyn Fn(String) + Send + Sync>;
static ON_CLICK: OnceLock<ClickHandler> = OnceLock::new();

define_class!(
    // SAFETY: NSObject has no subclassing requirements; the class has no ivars and no Drop.
    #[unsafe(super(NSObject))]
    #[name = "PutOnStackNotificationDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        /// Without this nothing is shown while the app is in front.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(&self, _center: &UNUserNotificationCenter, response: &UNNotificationResponse, done: &DynBlock<dyn Fn()>) {
            let id = response.notification().request().identifier().to_string();
            if let Some(f) = ON_CLICK.get() {
                f(id);
            }
            done.call(());
        }
    }
);

/// None outside an app bundle (tests, `cargo run`): the system API aborts there.
fn center() -> Option<Retained<UNUserNotificationCenter>> {
    NSBundle::mainBundle().bundleIdentifier()?;
    Some(UNUserNotificationCenter::currentNotificationCenter())
}

/// Call once, while the app is starting: a click that launched the app is
/// delivered right after that. `on_click` gets the notification id.
pub fn init(on_click: impl Fn(String) + Send + Sync + 'static) {
    let Some(center) = center() else { return };
    if ON_CLICK.set(Box::new(on_click)).is_err() {
        return;
    }
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // The centre keeps a weak reference; the delegate lives as long as the app.
    std::mem::forget(delegate);
}

/// Shows the system question the first time; later answers at once.
pub fn request_permission(done: impl Fn(bool) + 'static) {
    let Some(center) = center() else { return };
    let block = RcBlock::new(move |granted: Bool, _err: *mut NSError| done(granted.as_bool()));
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &block,
    );
}

/// Schedules a notification for `at` (UTC ms); the same id replaces a pending one.
/// `failed` is called if macOS refuses it, e.g. without permission.
pub fn schedule(id: &str, at: i64, title: &str, body: &str, failed: impl Fn() + 'static) {
    let Some(center) = center() else { return };
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(title));
    content.setBody(&NSString::from_str(body));
    content.setSound(Some(&UNNotificationSound::defaultSound()));
    // By calendar date, not by interval: right also after sleep or a clock change.
    let units = NSCalendarUnit::Year
        | NSCalendarUnit::Month
        | NSCalendarUnit::Day
        | NSCalendarUnit::Hour
        | NSCalendarUnit::Minute
        | NSCalendarUnit::Second;
    let date = NSDate::dateWithTimeIntervalSince1970(at as f64 / 1000.0);
    let parts = NSCalendar::currentCalendar().components_fromDate(units, &date);
    let trigger = UNCalendarNotificationTrigger::triggerWithDateMatchingComponents_repeats(&parts, false);
    let request =
        UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(id), &content, Some(&trigger));
    let block = RcBlock::new(move |err: *mut NSError| {
        if let Some(e) = unsafe { err.as_ref() } {
            tracing::warn!("notification not scheduled: {}", e.localizedDescription());
            failed();
        }
    });
    center.addNotificationRequest_withCompletionHandler(&request, Some(&block));
}

pub fn cancel(ids: &[&str]) {
    let Some(center) = center() else { return };
    let ids: Vec<_> = ids.iter().map(|s| NSString::from_str(s)).collect();
    center.removePendingNotificationRequestsWithIdentifiers(&NSArray::from_retained_slice(&ids));
}

pub fn cancel_all() {
    if let Some(center) = center() {
        center.removeAllPendingNotificationRequests();
    }
}
