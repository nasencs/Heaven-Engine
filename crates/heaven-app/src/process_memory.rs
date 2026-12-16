//! Process memory counters shared by the performance overlay and the memory report.
//!
//! Linux reads `/proc/self/status`; Windows uses `K32GetProcessMemoryInfo`. Other platforms
//! report nothing.

/// Memory used by the current process, in bytes.
///
/// `resident_bytes` is what the overlay's `RAM` line shows: Linux `VmRSS`, Windows working set.
/// It includes the mapped executable, shared libraries and memory that GPU drivers map into
/// the process. `private_bytes` is the process' own memory: Linux `RssAnon`, Windows
/// `PrivateUsage` (the commit charge, Task Manager's "Commit size" column).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProcessMemory {
    pub resident_bytes: u64,
    pub private_bytes: Option<u64>,
    /// Linux `RssFile`: resident file-backed mappings (executable, libraries).
    pub file_bytes: Option<u64>,
    /// Linux `RssShmem`: resident shared memory.
    pub shmem_bytes: Option<u64>,
}

/// Reads the current process memory counters. `None` when the platform is unsupported or the
/// OS call fails.
pub fn process_memory() -> Option<ProcessMemory> {
    imp::process_memory()
}

/// Parses the `VmRSS`, `RssAnon`, `RssFile` and `RssShmem` lines of a Linux
/// `/proc/<pid>/status` file. `None` without a `VmRSS` line.
#[cfg(any(target_os = "linux", test))]
fn parse_proc_status(status: &str) -> Option<ProcessMemory> {
    let mut out = ProcessMemory::default();
    let mut has_rss = false;
    for line in status.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let slot = match key {
            "VmRSS" => None,
            "RssAnon" => Some(&mut out.private_bytes),
            "RssFile" => Some(&mut out.file_bytes),
            "RssShmem" => Some(&mut out.shmem_bytes),
            _ => continue,
        };
        let Some(bytes) = parse_kib_value(rest) else {
            continue;
        };
        match slot {
            Some(field) => *field = Some(bytes),
            None => {
                out.resident_bytes = bytes;
                has_rss = true;
            }
        }
    }
    has_rss.then_some(out)
}

/// Sums the `Rss:` of every mapping in a Linux `/proc/<pid>/smaps` file whose path starts
/// with `/dev/`. GPU drivers map their memory through device files (`/dev/nvidiactl`,
/// `/dev/dri/renderD*`), so this is the driver-mapped share of the resident set.
#[cfg(any(target_os = "linux", test))]
fn parse_smaps_device_rss(smaps: &str) -> u64 {
    let mut total = 0u64;
    let mut in_device_mapping = false;
    for line in smaps.lines() {
        if let Some(rest) = line.strip_prefix("Rss:") {
            if in_device_mapping {
                total = total.saturating_add(parse_kib_value(rest).unwrap_or(0));
            }
        } else if is_smaps_mapping_header(line) {
            in_device_mapping = line
                .split_whitespace()
                .nth(5)
                .is_some_and(|path| path.starts_with("/dev/"));
        }
    }
    total
}

/// Sums resident `/dev/*` mappings from `/proc/self/smaps` for the current process (Linux only).
pub fn device_mapped_bytes() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let smaps = std::fs::read_to_string("/proc/self/smaps").ok()?;
        Some(parse_smaps_device_rss(&smaps))
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// Mapping header lines start with an address range (`7f00-7f10 r--p ...`); attribute lines
/// start with a `Key:` word.
#[cfg(any(target_os = "linux", test))]
fn is_smaps_mapping_header(line: &str) -> bool {
    line.split_whitespace().next().is_some_and(|first| {
        first.contains('-') && first.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
    })
}

#[cfg(any(target_os = "linux", test))]
fn parse_kib_value(rest: &str) -> Option<u64> {
    rest.split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{ProcessMemory, parse_proc_status};

    pub(super) fn process_memory() -> Option<ProcessMemory> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        parse_proc_status(&status)
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use super::ProcessMemory;

    /// `PROCESS_MEMORY_COUNTERS_EX` from `psapi.h`.
    #[repr(C)]
    struct ProcessMemoryCountersEx {
        cb: u32,
        _page_fault_count: u32,
        _peak_working_set_size: usize,
        working_set_size: usize,
        _quota_peak_paged_pool_usage: usize,
        _quota_paged_pool_usage: usize,
        _quota_peak_non_paged_pool_usage: usize,
        _quota_non_paged_pool_usage: usize,
        _pagefile_usage: usize,
        _peak_pagefile_usage: usize,
        private_usage: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut std::ffi::c_void;
        fn K32GetProcessMemoryInfo(
            process: *mut std::ffi::c_void,
            ppsmem_counters: *mut ProcessMemoryCountersEx,
            cb: u32,
        ) -> i32;
    }

    pub(super) fn process_memory() -> Option<ProcessMemory> {
        let mut counters = ProcessMemoryCountersEx {
            cb: std::mem::size_of::<ProcessMemoryCountersEx>() as u32,
            _page_fault_count: 0,
            _peak_working_set_size: 0,
            working_set_size: 0,
            _quota_peak_paged_pool_usage: 0,
            _quota_paged_pool_usage: 0,
            _quota_peak_non_paged_pool_usage: 0,
            _quota_non_paged_pool_usage: 0,
            _pagefile_usage: 0,
            _peak_pagefile_usage: 0,
            private_usage: 0,
        };

        // SAFETY: GetCurrentProcess returns a valid pseudo-handle for this process, and
        // `counters` is a properly aligned, stack-allocated `PROCESS_MEMORY_COUNTERS_EX` whose
        // `cb` is its size, which tells the API to fill the extended structure.
        let ok = unsafe {
            let handle = GetCurrentProcess();
            K32GetProcessMemoryInfo(handle, &mut counters, counters.cb)
        };
        (ok != 0).then_some(ProcessMemory {
            resident_bytes: counters.working_set_size as u64,
            private_bytes: Some(counters.private_usage as u64),
            file_bytes: None,
            shmem_bytes: None,
        })
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
mod imp {
    use super::ProcessMemory;

    pub(super) fn process_memory() -> Option<ProcessMemory> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_linux_status_split() {
        let sample = "Name:\theaven\nVmPeak:\t  500000 kB\nVmRSS:\t  123456 kB\n\
                      RssAnon:\t   80000 kB\nRssFile:\t   40000 kB\nRssShmem:\t    3456 kB\n";
        let mem = parse_proc_status(sample).expect("VmRSS present");
        assert_eq!(mem.resident_bytes, 123_456 * 1024);
        assert_eq!(mem.private_bytes, Some(80_000 * 1024));
        assert_eq!(mem.file_bytes, Some(40_000 * 1024));
        assert_eq!(mem.shmem_bytes, Some(3_456 * 1024));
    }

    #[test]
    fn status_without_rss_or_with_garbage_is_handled() {
        assert_eq!(parse_proc_status("Name:\theaven\nRssAnon:\t1 kB\n"), None);
        let mem = parse_proc_status("VmRSS:\t 10 kB\nRssAnon:\tbroken\n").expect("VmRSS");
        assert_eq!(mem.resident_bytes, 10 * 1024);
        assert_eq!(mem.private_bytes, None);
    }

    #[test]
    fn sums_device_mappings_from_smaps() {
        let smaps = "\
55d0c0000000-55d0c0100000 r--p 00000000 103:02 123 /usr/bin/heaven
Size:               1024 kB
Rss:                 512 kB
7f0000000000-7f0004000000 rw-s 00000000 00:05 456 /dev/nvidiactl
Size:              65536 kB
Rss:               65536 kB
7f0010000000-7f0010100000 rw-p 00000000 00:00 0
Rss:                 100 kB
7f0020000000-7f0020200000 rw-s 00000000 00:05 789 /dev/dri/renderD128
Rss:                2048 kB
";
        assert_eq!(parse_smaps_device_rss(smaps), (65_536 + 2_048) * 1024);
        assert_eq!(parse_smaps_device_rss(""), 0);
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    #[test]
    fn reads_current_process_memory() {
        let mem = process_memory().expect("supported platform");
        assert!(mem.resident_bytes > 0);
        assert!(mem.private_bytes.is_some_and(|b| b > 0));
    }
}
