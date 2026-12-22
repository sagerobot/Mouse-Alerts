//! How busy this PC is and with which agent's work, for the meter in the chat. It measures only while the chat asks.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager};
use windows::core::{w, PCWSTR};
use windows::Wdk::System::Threading::{NtQueryInformationProcess, PROCESSINFOCLASS};
use windows::Win32::Foundation::{CloseHandle, FILETIME, UNICODE_STRING};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W,
    PDH_FMT_DOUBLE,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{GetProcessTimes, GetSystemTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

/// Processor and graphics use only show between two looks. One from longer ago says nothing about now.
const FRESH: Duration = Duration::from_secs(10);
const FIRST_LOOK: Duration = Duration::from_millis(400);

/// `ProcessCommandLineInformation`, which the `windows` crate has no name for.
const PROCESS_COMMAND_LINE: PROCESSINFOCLASS = PROCESSINFOCLASS(60);

/// Projects that take turns over all their agents, with one file per place holding the id of the process in it:
/// folder in the temp folder, project, and each kind of place with how many there are.
const TURNS: [(&str, &str, &[(&str, &str, usize)]); 1] = [
    ("critterra-godot-slots", "Critterra Wilds", &[("headless", "Hidden test runs", 10), ("window", "Game windows", 4)]),
];

/// Percent of the whole PC, and bytes.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Use {
    cpu: f64,
    gpu: f64,
    ram: u64,
    vram: u64,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Turns {
    project: String,
    label: String,
    used: usize,
    of: usize,
}

/// `Load` in `load.ts`.
#[derive(Serialize)]
pub struct Load {
    all: Use,
    ram_total: u64,
    vram_total: u64,
    /// What the agents of each project started.
    projects: Vec<(String, Use)>,
    turns: Vec<Turns>,
}

#[derive(Default)]
pub struct Meter(Mutex<Option<Look>>);

struct Look {
    at: Instant,
    /// Idle and total time of all processors together.
    system: (u64, u64),
    /// Processor time of each process that belongs to a project, with when it started.
    processes: HashMap<u32, (u64, u64)>,
    graphics: Option<Graphics>,
}

#[tauri::command]
pub async fn pc_load(app: AppHandle) -> Result<Load, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let agents = crate::dock::processes(&app);
        let meter = app.state::<Meter>();
        let mut last = meter.0.lock().unwrap();
        if last.as_ref().is_none_or(|l| l.at.elapsed() > FRESH) {
            let graphics = last.take().and_then(|l| l.graphics).or_else(Graphics::open);
            measure(&agents, &mut last, graphics);
            std::thread::sleep(FIRST_LOOK);
        }
        let graphics = last.as_mut().and_then(|l| l.graphics.take());
        measure(&agents, &mut last, graphics)
    }).await.map_err(|e| e.to_string())
}

fn ticks(t: FILETIME) -> u64 {
    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
}

fn system_times() -> (u64, u64) {
    let [mut idle, mut kernel, mut user] = [FILETIME::default(); 3];
    // SAFETY: three out-params.
    let _ = unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) };
    (ticks(idle), ticks(kernel) + ticks(user)) // the kernel's time includes the idle time
}

/// What it was started with.
fn command_line(pid: u32) -> Option<String> {
    // SAFETY: Windows fills `room` with a UNICODE_STRING whose text lies behind it in the same buffer.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut room = [0u64; 1024];
        let status = NtQueryInformationProcess(handle, PROCESS_COMMAND_LINE, room.as_mut_ptr().cast(), size_of_val(&room) as u32, &mut 0);
        let _ = CloseHandle(handle);
        status.ok().ok()?;
        let text = &*room.as_ptr().cast::<UNICODE_STRING>();
        (!text.Buffer.is_null())
            .then(|| String::from_utf16_lossy(std::slice::from_raw_parts(text.Buffer.0, usize::from(text.Length) / 2)))
    }
}

/// Whether `command` is about a file in a folder called `project`.
fn is_about(command: &str, project: &str) -> bool {
    !project.is_empty() && command.to_lowercase().replace('/', "\\").contains(&format!("\\{}\\", project.to_lowercase()))
}

/// All processes, by the one that started them.
fn children() -> HashMap<u32, Vec<u32>> {
    let mut by_parent: HashMap<u32, Vec<u32>> = HashMap::new();
    // SAFETY: the snapshot is closed below, and dwSize is set as Process32FirstW wants it.
    unsafe {
        let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return by_parent };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(all, &mut entry).is_ok();
        while more {
            by_parent.entry(entry.th32ParentProcessID).or_default().push(entry.th32ProcessID);
            more = Process32NextW(all, &mut entry).is_ok();
        }
        let _ = CloseHandle(all);
    }
    by_parent
}

/// When it started, its processor time so far, and its memory.
fn process(pid: u32) -> Option<(u64, u64, u64)> {
    // SAFETY: out-params of the right size; the handle is closed.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
        let times = GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user);
        let mut memory = PROCESS_MEMORY_COUNTERS::default();
        let _ = GetProcessMemoryInfo(handle, &mut memory, size_of::<PROCESS_MEMORY_COUNTERS>() as u32);
        let _ = CloseHandle(handle);
        times.ok()?;
        Some((ticks(created), ticks(kernel) + ticks(user), memory.WorkingSetSize as u64))
    }
}

/// Look at the PC, and compare with `last`, which this look replaces.
fn measure(agents: &[(String, u32)], last: &mut Option<Look>, mut graphics: Option<Graphics>) -> Load {
    let system = system_times();
    let before = last.take();
    let passed = before.as_ref().map_or(0, |b| system.1.saturating_sub(b.system.1));
    let part = |time: u64| if passed == 0 { 0.0 } else { (time as f64 * 100.0 / passed as f64).clamp(0.0, 100.0) };

    let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: dwLength is set.
    let _ = unsafe { GlobalMemoryStatusEx(&mut memory) };
    let seen = graphics.as_mut().map(Graphics::look).unwrap_or_default();
    let mut all = Use {
        cpu: before.as_ref().map_or(0.0, |b| 100.0 - part(system.0.saturating_sub(b.system.0))),
        gpu: seen.busiest(None),
        ram: memory.ullTotalPhys - memory.ullAvailPhys,
        vram: seen.card,
    };
    if passed == 0 {
        all.cpu = 0.0;
    }

    let by_parent = children();
    // Services that agents leave running are no children of theirs, but mostly work on files of the project.
    let mut names: Vec<&String> = agents.iter().map(|(project, _)| project).collect();
    names.dedup();
    let left_running = by_parent.values().flatten().filter_map(|pid| {
        let command = command_line(*pid)?;
        names.iter().find(|name| is_about(&command, name)).map(|name| ((*name).clone(), *pid))
    });
    let mut processes = HashMap::new();
    let mut projects: Vec<(String, Use, HashSet<u32>)> = Vec::new();
    for (project, root) in agents.iter().cloned().chain(left_running) {
        let at = projects.iter().position(|(p, ..)| *p == project).unwrap_or_else(|| {
            projects.push((project.clone(), Use::default(), HashSet::new()));
            projects.len() - 1
        });
        let (_, using, pids) = &mut projects[at];
        let mut todo = vec![(root, 0)];
        while let Some((pid, parent_started)) = todo.pop() {
            // A process id gets used again, so the "parent" can be a newer one that has nothing to do with it.
            let Some((started, time, ram)) = process(pid).filter(|p| p.0 >= parent_started) else { continue };
            if processes.insert(pid, (started, time)).is_some() {
                continue; // counted already
            }
            let earlier = before.as_ref().map(|b| b.processes.get(&pid).filter(|p| p.0 == started).map_or(
                // One we didn't know: all its time is new if it is.
                if b.at.elapsed().as_nanos() as u64 / 100 > now_ticks().saturating_sub(started) { 0 } else { time },
                |p| p.1,
            ));
            using.cpu += part(time - earlier.unwrap_or(time).min(time));
            using.ram += ram;
            using.vram += seen.memory.get(&pid).copied().unwrap_or(0);
            pids.insert(pid);
            todo.extend(by_parent.get(&pid).into_iter().flatten().map(|child| (*child, started)));
        }
    }
    for (_, using, pids) in &mut projects {
        using.gpu = seen.busiest(Some(pids));
    }
    let vram_total = graphics.as_ref().map_or(0, |g| g.memory);
    *last = Some(Look { at: Instant::now(), system, processes, graphics });
    Load {
        all, ram_total: memory.ullTotalPhys, vram_total,
        projects: projects.into_iter().map(|(name, using, _)| (name, using)).collect(),
        turns: turns(&std::env::temp_dir(), |pid| process(pid).is_some()),
    }
}

/// Now, as Windows counts: in 100 ns since 1601.
fn now_ticks() -> u64 {
    // SAFETY: no arguments.
    ticks(unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() })
}

fn turns(temp: &Path, is_alive: impl Fn(u32) -> bool) -> Vec<Turns> {
    TURNS.iter().flat_map(|(folder, project, kinds)| kinds.iter().map(move |kind| (folder, project, kind)))
        .filter_map(|(folder, project, (kind, label, of))| {
            let places = std::fs::read_dir(temp.join(folder).join(kind)).ok()?;
            let used = places.flatten()
                .filter_map(|p| std::fs::read_to_string(p.path()).ok()?.trim().parse().ok())
                .filter(|pid| is_alive(*pid)).count();
            (used > 0).then(|| Turns { project: project.to_string(), label: label.to_string(), used, of: *of })
        }).collect()
}

/// Windows' own counters, which work for every make of graphics card.
struct Graphics {
    query: isize,
    engines: isize,
    memories: isize,
    cards: isize,
    /// Of the biggest card.
    memory: u64,
}

#[derive(Default)]
struct Seen {
    /// How busy each process keeps each part of a card.
    engines: Vec<(u32, String, f64)>,
    memory: HashMap<u32, u64>,
    /// Memory in use on the fullest card. Not the sum of the processes: Windows gets some of those wildly wrong.
    card: u64,
}

impl Seen {
    /// A card is as busy as its busiest part, like the Task Manager has it.
    fn busiest(&self, only: Option<&HashSet<u32>>) -> f64 {
        let mut parts: HashMap<&str, f64> = HashMap::new();
        for (pid, engine, busy) in &self.engines {
            if only.is_none_or(|pids| pids.contains(pid)) {
                *parts.entry(engine).or_default() += busy;
            }
        }
        parts.into_values().fold(0.0, f64::max).min(100.0)
    }
}

/// `pid_12_luid_0x0_0x1_phys_0_eng_3_engtype_3D` is process 12 on the part named by the rest.
fn split(instance: &str) -> Option<(u32, &str)> {
    let (pid, rest) = instance.strip_prefix("pid_")?.split_once('_')?;
    Some((pid.parse().ok()?, rest))
}

impl Graphics {
    fn open() -> Option<Self> {
        let [mut query, mut engines, mut memories, mut cards] = [0isize; 4];
        // SAFETY: the counters live as long as the query, which stays open as long as the app.
        unsafe {
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0
                || PdhAddEnglishCounterW(query, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut engines) != 0
                || PdhAddEnglishCounterW(query, w!("\\GPU Process Memory(*)\\Dedicated Usage"), 0, &mut memories) != 0
                || PdhAddEnglishCounterW(query, w!("\\GPU Adapter Memory(*)\\Dedicated Usage"), 0, &mut cards) != 0
            {
                return None;
            }
        }
        // SAFETY: plain COM calls on an object of our own.
        let memory = unsafe {
            CreateDXGIFactory1::<IDXGIFactory1>().map_or(0, |factory| (0..)
                .map_while(|i| factory.EnumAdapters1(i).ok())
                .filter_map(|card| card.GetDesc1().ok())
                .map(|d| d.DedicatedVideoMemory as u64).max().unwrap_or(0))
        };
        Some(Self { query, engines, memories, cards, memory })
    }

    fn look(&mut self) -> Seen {
        // SAFETY: an open query.
        unsafe { PdhCollectQueryData(self.query) };
        let mut seen = Seen::default();
        each(self.engines, |name, busy| {
            if let Some((pid, engine)) = split(name).filter(|_| busy > 0.0) {
                seen.engines.push((pid, engine.to_string(), busy));
            }
        });
        each(self.memories, |name, bytes| {
            if let Some((pid, _)) = split(name) {
                *seen.memory.entry(pid).or_default() += bytes as u64;
            }
        });
        each(self.cards, |_, bytes| seen.card = seen.card.max(bytes as u64));
        seen
    }
}

/// Every value `counter` has now, by name.
fn each(counter: isize, mut take: impl FnMut(&str, f64)) {
    let format = PDH_FMT_DOUBLE;
    let (mut bytes, mut count) = (0u32, 0u32);
    // SAFETY: the first call only says how much room it needs; the second gets that much, aligned for the items,
    // whose names point into the same buffer.
    unsafe {
        PdhGetFormattedCounterArrayW(counter, format, &mut bytes, &mut count, None);
        if bytes == 0 {
            return;
        }
        let mut room: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> = Vec::with_capacity(bytes as usize / size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>() + 1);
        if PdhGetFormattedCounterArrayW(counter, format, &mut bytes, &mut count, Some(room.as_mut_ptr())) != 0 {
            return;
        }
        for item in std::slice::from_raw_parts(room.as_ptr(), count as usize) {
            if item.FmtValue.CStatus <= 1 {
                take(&item.szName.to_string().unwrap_or_default(), item.FmtValue.Anonymous.doubleValue);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_is_as_busy_as_its_busiest_part() {
        let (pid, engine) = split("pid_12_luid_0x0_0x1_phys_0_eng_3_engtype_3D").unwrap();
        assert_eq!((pid, engine), (12, "luid_0x0_0x1_phys_0_eng_3_engtype_3D"));
        let seen = Seen {
            engines: vec![(12, "3d".into(), 30.0), (13, "3d".into(), 20.0), (13, "copy".into(), 40.0)], ..Default::default()
        };
        assert_eq!(seen.busiest(None), 50.0);
        assert_eq!(seen.busiest(Some(&HashSet::from([13]))), 40.0);
    }

    #[test]
    fn a_program_belongs_to_the_project_whose_files_it_works_on() {
        assert!(command_line(std::process::id()).unwrap().contains("app_lib"));
        assert!(is_about("blender.exe --python \"C:/Repos/My Game/tools/a.py\"", "my game"));
        assert!(!is_about("C:\\Repos\\My Game 2\\a.exe", "My Game") && !is_about("C:\\a\\\\b", ""));
    }

    #[test]
    fn finds_what_a_process_of_ours_uses() {
        let mut last = None;
        let agents = [("Us".to_string(), std::process::id())];
        measure(&agents, &mut last, None);
        let end = Instant::now() + Duration::from_millis(300);
        while Instant::now() < end {}
        let load = measure(&agents, &mut last, None);
        let (name, using) = &load.projects[0];
        assert!(name == "Us" && using.cpu > 0.0 && using.ram > 1_000_000, "{using:?}");
        assert!(load.all.ram < load.ram_total && load.all.cpu > 0.0 && load.all.cpu <= 100.0);
    }

    #[test]
    fn a_place_left_by_a_process_that_is_gone_is_free() {
        let temp = std::env::temp_dir().join(format!("ma-turns-{}", std::process::id()));
        let places = temp.join("critterra-godot-slots").join("headless");
        std::fs::create_dir_all(&places).unwrap();
        for (name, pid) in [("slot0", "1"), ("slot1", "2"), ("slot2", "")] {
            std::fs::write(places.join(name), pid).unwrap();
        }
        let found = turns(&temp, |pid| pid == 1);
        std::fs::remove_dir_all(&temp).unwrap();
        assert_eq!(found, [Turns { project: "Critterra Wilds".into(), label: "Hidden test runs".into(), used: 1, of: 10 }]);
    }
}
