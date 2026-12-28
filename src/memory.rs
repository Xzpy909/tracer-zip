//! How much memory there is, and how much this program uses.

/// Memory that programs can still get.
#[cfg(windows)]
pub fn free() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    #[allow(unsafe_code)]
    // SAFETY: The structure is valid, and has its own size in it as this function wants.
    let is_known = unsafe { GlobalMemoryStatusEx(&mut status) } != 0;
    is_known.then_some(status.ullAvailPhys)
}

/// Memory that this program uses.
#[cfg(windows)]
pub fn used() -> Option<u64> {
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: size,
        ..Default::default()
    };
    #[allow(unsafe_code)]
    // SAFETY: The structure is valid and has the size that is given. The handle always is.
    let is_known = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
    (is_known != 0).then_some(counters.WorkingSetSize as u64)
}

#[cfg(target_os = "linux")]
pub fn free() -> Option<u64> {
    line_of("/proc/meminfo", "MemAvailable:")
}

#[cfg(target_os = "linux")]
pub fn used() -> Option<u64> {
    line_of("/proc/self/status", "VmRSS:")
}

/// A number of kibibytes from a file of Linux.
#[cfg(target_os = "linux")]
fn line_of(path: &str, name: &str) -> Option<u64> {
    let text = std::fs::read_to_string(path).ok()?;
    let line = text.lines().find_map(|l| l.strip_prefix(name))?;
    let number: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
    Some(number * 1024)
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn free() -> Option<u64> {
    None
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn used() -> Option<u64> {
    None
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    #[test]
    fn is_known() {
        assert!(super::free().unwrap() > 1 << 20);
        assert!((1 << 20..1 << 40).contains(&super::used().unwrap()));
    }
}
