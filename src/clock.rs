//! The time and date as the panel writes them.

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// Local time: ("14:05", "Wednesday, 30 December").
pub fn now() -> (String, String) {
    let (hour, minute, weekday, day, month) = local();
    let date = format!("{}, {day} {}", DAYS[weekday.min(6)], MONTHS[month.min(11)]);
    (format!("{hour:02}:{minute:02}"), date)
}

/// (hour, minute, weekday from Sunday, day of the month, month from January).
#[cfg(windows)]
fn local() -> (u32, u32, usize, u32, usize) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (
        t.wHour.into(),
        t.wMinute.into(),
        t.wDayOfWeek.into(),
        t.wDay.into(),
        usize::from(t.wMonth).saturating_sub(1),
    )
}

#[cfg(unix)]
fn local() -> (u32, u32, usize, u32, usize) {
    // SAFETY: both calls only write into what they are handed.
    let t = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut t: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut t);
        t
    };
    (t.tm_hour as u32, t.tm_min as u32, t.tm_wday as usize, t.tm_mday as u32, t.tm_mon as usize)
}
