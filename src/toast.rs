//! The part of the notifications that talks to Windows. See notify.rs.

use std::ffi::c_void;

use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::{DateTime, IPropertyValue, IReference, PropertyValue, TypedEventHandler};
use windows::UI::Notifications::{
    NotificationSetting, ToastActivatedEventArgs, ToastDismissalReason, ToastDismissedEventArgs,
    ToastNotification, ToastNotificationManager, ToastNotifier,
};
use windows::core::{HSTRING, IInspectable, Interface};

use crate::office::{Office, Shared, now};

/// The name under which Windows knows this program.
const PROGRAM: &str = "Moba.TheOffice";
const ICON: &[u8] = include_bytes!("../web/icon.png");

/// A notification on the screen or in the list of Windows, and the time at which it goes away.
pub struct Toast(ToastNotification, Option<u64>);

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Tells Windows the name and the icon of this program. Windows shows no notifications without it.
pub fn register(office: &Office) {
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegSetKeyValueW(
            key: isize,
            path: *const u16,
            name: *const u16,
            kind: u32,
            data: *const c_void,
            size: u32,
        ) -> i32;
    }
    const CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
    const TEXT: u32 = 1;
    let icon = office.home.join("icon.png");
    let _ = std::fs::write(&icon, ICON);
    let path = wide(&format!("Software\\Classes\\AppUserModelId\\{PROGRAM}"));
    for (name, value) in [("DisplayName", "The Office"), ("IconUri", &icon.display().to_string())] {
        let (name, value) = (wide(name), wide(value));
        // SAFETY: all texts end with a zero and live until the call returns. The size is in bytes.
        unsafe {
            RegSetKeyValueW(
                CURRENT_USER,
                path.as_ptr(),
                name.as_ptr(),
                TEXT,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            )
        };
    }
}

fn notifier() -> windows::core::Result<ToastNotifier> {
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(PROGRAM))
}

/// Shows a notification. It replaces the one with the same tag.
pub fn show(office: &Shared, tag: &str, xml: &str, until: Option<u64>) -> Result<(), String> {
    hide(office, |open| open == tag);
    let notifier = notifier().map_err(|e| e.message())?;
    // Before the first notification of a program, Windows gives an error here. Then the call to Show tells
    // if it works.
    if notifier.Setting().is_ok_and(|setting| setting != NotificationSetting::Enabled) {
        return Err("Windows blocks the notifications of The Office. Allow them in the settings of \
                    Windows, at System, Notifications."
            .into());
    }
    let toast = make(office, tag, xml, until).map_err(|e| e.message())?;
    // Keep it, because the buttons stop working when it is gone.
    office.toasts.lock().unwrap().insert(tag.to_string(), Toast(toast.clone(), until));
    notifier.Show(&toast).map_err(|e| e.message())
}

fn make(
    office: &Shared,
    tag: &str,
    xml: &str,
    until: Option<u64>,
) -> windows::core::Result<ToastNotification> {
    let page = XmlDocument::new()?;
    page.LoadXml(&HSTRING::from(xml))?;
    let toast = ToastNotification::CreateToastNotification(&page)?;
    if let Some(until) = until {
        // Windows counts in steps of 100 nanoseconds from the year 1601.
        let time = DateTime { UniversalTime: (until as i64 + 11_644_473_600_000) * 10_000 };
        toast.SetExpirationTime(&PropertyValue::CreateDateTime(time)?.cast::<IReference<DateTime>>()?)?;
    }
    // Windows calls these from its own threads.
    let handle = tokio::runtime::Handle::current();
    let (shared, name) = (office.clone(), tag.to_string());
    toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(move |_, event| {
        let event: ToastActivatedEventArgs = event.ok()?.cast()?;
        let arguments = event.Arguments()?.to_string();
        let reply = event.UserInput().and_then(|all| all.Lookup(&HSTRING::from("reply")));
        let reply =
            reply.and_then(|r| r.cast::<IPropertyValue>()?.GetString()).unwrap_or_default().to_string();
        let (office, name) = (shared.clone(), name.clone());
        handle.spawn(async move {
            office.toasts.lock().unwrap().remove(&name);
            super::act(&office, &arguments, &reply);
        });
        Ok(())
    }))?;
    let (shared, name) = (office.clone(), tag.to_string());
    toast.Dismissed(&TypedEventHandler::<ToastNotification, ToastDismissedEventArgs>::new(
        move |_, event| {
            // After some seconds without an answer, it goes to the list of Windows. The buttons work there too.
            if event.ok()?.Reason()? == ToastDismissalReason::UserCanceled {
                shared.toasts.lock().unwrap().remove(&name);
            }
            Ok(())
        },
    ))?;
    Ok(toast)
}

/// Takes notifications away, also from the list of Windows.
pub fn hide(office: &Office, which: impl Fn(&str) -> bool) {
    let gone: Vec<Toast> = {
        let mut open = office.toasts.lock().unwrap();
        open.extract_if(|tag, toast| which(tag) || toast.1.is_some_and(|end| end < now()))
            .map(|(_, t)| t)
            .collect()
    };
    if let (false, Ok(notifier)) = (gone.is_empty(), notifier()) {
        for Toast(toast, _) in gone {
            let _ = notifier.Hide(&toast);
        }
    }
}

impl Toast {
    /// You can still answer it, and the program does not wait for that answer in another way.
    pub fn needs_program(&self) -> bool {
        self.1.is_some_and(|end| end > now())
    }
}

/// Takes all notifications of this program away.
pub fn clear() {
    let _ = ToastNotificationManager::History().and_then(|all| all.ClearWithId(&HSTRING::from(PROGRAM)));
}

/// Brings a window of the office to the front. The title starts with the name of the office, after
/// the number of open questions.
pub fn raise(office_name: &str) -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(each: unsafe extern "system" fn(isize, isize) -> i32, data: isize) -> i32;
        fn IsWindowVisible(window: isize) -> i32;
        fn GetWindowTextW(window: isize, text: *mut u16, size: i32) -> i32;
        fn GetClassNameW(window: isize, text: *mut u16, size: i32) -> i32;
        fn ShowWindow(window: isize, how: i32) -> i32;
        fn IsIconic(window: isize) -> i32;
        fn SetForegroundWindow(window: isize) -> i32;
        fn GetForegroundWindow() -> isize;
        fn GetWindowThreadProcessId(window: isize, process: *mut u32) -> u32;
        fn AttachThreadInput(thread: u32, to: u32, on: i32) -> i32;
        fn IsHungAppWindow(window: isize) -> i32;
        fn PeekMessageW(message: *mut [usize; 6], window: isize, first: u32, last: u32, how: u32) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
    }
    const RESTORE: i32 = 9;
    struct Search {
        name: String,
        found: Option<isize>,
    }
    type Read = unsafe extern "system" fn(isize, *mut u16, i32) -> i32;
    fn read(window: isize, read: Read) -> String {
        let mut text = [0u16; 256];
        // SAFETY: the size is the size of the buffer.
        let length = unsafe { read(window, text.as_mut_ptr(), text.len() as i32) };
        String::from_utf16_lossy(&text[..length.max(0) as usize])
    }
    unsafe extern "system" fn check(window: isize, data: isize) -> i32 {
        // SAFETY: "data" is the search below, which lives until EnumWindows returns.
        let search = unsafe { &mut *(data as *mut Search) };
        if unsafe { IsWindowVisible(window) } != 0 && read(window, GetClassNameW) == "Chrome_WidgetWin_1" {
            let title = read(window, GetWindowTextW);
            let title = match title.strip_prefix('(').and_then(|t| t.split_once(") ")) {
                Some((number, rest)) if number.parse::<u32>().is_ok() => rest,
                _ => &title,
            };
            if title == search.name {
                search.found = Some(window);
                return 0;
            }
        }
        1
    }
    let name = if office_name.is_empty() { "The Office" } else { office_name };
    let mut search = Search { name: name.into(), found: None };
    // SAFETY: "check" gets a pointer to "search", which lives longer than the call.
    unsafe { EnumWindows(check, &raw mut search as isize) };
    let Some(window) = search.found else { return false };
    // SAFETY: these calls take the number of a window, and fail when that window is gone. A message of
    // Windows takes 48 bytes, the size of the buffer.
    let to_front = move || unsafe {
        if IsIconic(window) != 0 {
            ShowWindow(window, RESTORE);
        }
        let front = GetForegroundWindow();
        if front == window {
            return;
        }
        SetForegroundWindow(window);
        if GetForegroundWindow() == window || IsHungAppWindow(front) != 0 {
            return;
        }
        // Windows only gives the focus to the program that got the last key or click. You pressed a
        // button to see this window, so take part in the input of the program in front for a moment.
        PeekMessageW(&mut [0; 6], 0, 0, 0, 0);
        let (this, other) = (GetCurrentThreadId(), GetWindowThreadProcessId(front, std::ptr::null_mut()));
        if AttachThreadInput(this, other, 1) != 0 {
            SetForegroundWindow(window);
            AttachThreadInput(this, other, 0);
        }
    };
    std::thread::spawn(move || {
        // When the notification closes, Windows can give the focus back to the window that had it before.
        for _ in 0..3 {
            to_front();
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    });
    true
}
