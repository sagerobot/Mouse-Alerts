//! How busy this PC is and with which agent's work: for the meter in the chat, and to share it out (`jobs.rs`).

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager};
use turns::Process;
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
use windows::Win32::System::Threading::{
    GetActiveProcessorCount, GetProcessTimes, GetSystemTimes, OpenProcess, ALL_PROCESSOR_GROUPS, PROCESS_QUERY_LIMITED_INFORMATION,
};

/// Processor and graphics use only show between two looks. One from longer ago says nothing about now.
const FRESH: Duration = Duration::from_secs(10);
const FIRST_LOOK: Duration = Duration::from_millis(400);
/// The programs of agents. What they leave running has one of these above it, unlike what the user started.
const AGENTS: [&str; 3] = ["omp.exe", "claude.exe", "codex.exe"];
/// Graphics with less memory than this use the PC's.
const OWN_MEMORY: u64 = 1 << 30;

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
    pub cpu: f64,
    pub gpu: f64,
    pub ram: u64,
    pub vram: u64,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Turns {
    pub project: String,
    label: String,
    pub used: usize,
    pub of: usize,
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
    #[serde(flatten)]
    jobs: crate::jobs::Shown,
}

#[derive(Default)]
pub struct Meter {
    last: Mutex<Option<Arc<Look>>>,
    counters: Mutex<Option<Counters>>,
}

/// One look at the PC.
pub struct Look {
    pub at: Instant,
    /// Between this and the look before.
    pub secs: f64,
    pub machine: turns::Machine,
    pub all: Use,
    pub ram_free: u64,
    /// Part of all the memory Windows can give out, the page file included, that is left.
    pub promise_free: f64,
    /// Pages read back from disk per second.
    pub paging: f64,
    pub projects: Vec<(String, Use)>,
    /// All that agents started.
    pub running: Vec<Process>,
    /// Idle and total time of all processors together.
    system: (u64, u64),
    /// Processor time of each process that belongs to a project, with when it started.
    processes: HashMap<u32, (u64, u64)>,
}

/// Look at the PC, unless the last look is no older than `old`. Takes a while; not for the main thread.
pub fn look(app: &AppHandle, old: Duration) -> Arc<Look> {
    let meter = app.state::<Meter>();
    let mut last = meter.last.lock().unwrap();
    if let Some(l) = last.as_ref().filter(|l| l.at.elapsed() <= old) {
        return l.clone();
    }
    let agents = crate::jobs::agents(app);
    let mut counters = meter.counters.lock().unwrap();
    if counters.is_none() {
        *counters = Some(Counters::open());
    }
    let counters = counters.as_mut().unwrap();
    if last.as_ref().is_none_or(|l| l.at.elapsed() > FRESH) {
        *last = Some(Arc::new(measure(&agents, None, counters)));
        std::thread::sleep(FIRST_LOOK);
    }
    let now = Arc::new(measure(&agents, last.as_deref(), counters));
    *last = Some(now.clone());
    now
}

#[tauri::command]
pub async fn pc_load(app: AppHandle) -> Result<Load, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let look = look(&app, Duration::from_millis(1500));
        Load {
            all: look.all.clone(), ram_total: look.machine.ram, vram_total: look.machine.vram, projects: look.projects.clone(),
            turns: turns(crate::jobs::places(&app, &look)), jobs: crate::jobs::shown(&app, &look),
        }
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

/// OMP's own Python, which stays open between the bits of code it runs. No job, or that one would never be over.
fn is_runner(command: &str) -> bool {
    command.contains("omp-python-runner")
}

/// Whether `command` is about a file in a folder whose path ends with `project`.
fn is_about(command: &str, project: &str) -> bool {
    !project.is_empty() && command.to_lowercase().replace('/', "\\").contains(&format!("\\{}\\", project.to_lowercase()))
}

/// All processes: their ids, the one that started them, and the name of their program.
fn everything() -> Vec<(u32, u32, String)> {
    let mut found = Vec::new();
    // SAFETY: the snapshot is closed below, and dwSize is set as Process32FirstW wants it.
    unsafe {
        let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return found };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(all, &mut entry).is_ok();
        while more {
            let name = entry.szExeFile.split(|c| *c == 0).next().unwrap_or_default();
            found.push((entry.th32ProcessID, entry.th32ParentProcessID, String::from_utf16_lossy(name)));
            more = Process32NextW(all, &mut entry).is_ok();
        }
        let _ = CloseHandle(all);
    }
    found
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

/// Look at the PC, and compare with the look `before`.
fn measure(agents: &[(String, u32)], before: Option<&Look>, counters: &mut Counters) -> Look {
    let system = system_times();
    let passed = before.as_ref().map_or(0, |b| system.1.saturating_sub(b.system.1));
    let part = |time: u64| if passed == 0 { 0.0 } else { (time as f64 * 100.0 / passed as f64).clamp(0.0, 100.0) };

    let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: dwLength is set.
    let _ = unsafe { GlobalMemoryStatusEx(&mut memory) };
    let seen = counters.look();
    // SAFETY: no pointers.
    let cores = f64::from(unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }.max(1));
    let mut all = Use {
        cpu: before.as_ref().map_or(0.0, |b| 100.0 - part(system.0.saturating_sub(b.system.0))),
        gpu: seen.busiest(None),
        ram: memory.ullTotalPhys - memory.ullAvailPhys,
        vram: seen.card,
    };
    if passed == 0 {
        all.cpu = 0.0;
    }

    let everything = everything();
    let mut by_parent: HashMap<u32, Vec<u32>> = HashMap::new();
    for (pid, parent, _) in &everything {
        by_parent.entry(*parent).or_default().push(*pid);
    }
    let about: HashMap<u32, (u32, &String)> = everything.iter().map(|(pid, parent, name)| (*pid, (*parent, name))).collect();
    let is_agents = |mut pid: u32| {
        for _ in 0..16 {
            let Some((parent, name)) = about.get(&pid) else { return false };
            if AGENTS.contains(&name.to_lowercase().as_str()) {
                return true;
            }
            pid = *parent;
        }
        false
    };
    // Services that agents leave running are no children of theirs, but mostly work on files of the project.
    let mut names: Vec<&String> = agents.iter().map(|(project, _)| project).collect();
    names.sort_unstable();
    names.dedup();
    let mut names: Vec<(&String, String)> = names.into_iter().map(|name| (name, crate::labels::end_of_path(name))).collect();
    names.sort_by_key(|(_, path)| !path.contains('\\')); // the more exact ones first
    let left_running = everything.iter().filter_map(|(pid, ..)| {
        let command = command_line(*pid)?;
        names.iter().find(|(_, path)| is_about(&command, path)).map(|(name, _)| ((*name).clone(), *pid, 0))
    });
    // An agent that another started comes first, or all it does would count as the other's.
    let mut newest: Vec<&(String, u32)> = agents.iter().collect();
    newest.sort_by_key(|(_, pid)| std::cmp::Reverse(process(*pid).map_or(0, |p| p.0)));
    let mut running = Vec::new();
    let mut processes = HashMap::new();
    let mut projects: Vec<(String, Use, HashSet<u32>)> = Vec::new();
    for (project, root, agent) in newest.into_iter().map(|(project, pid)| (project.clone(), *pid, *pid)).chain(left_running) {
        let at = projects.iter().position(|(p, ..)| *p == project).unwrap_or_else(|| {
            projects.push((project.clone(), Use::default(), HashSet::new()));
            projects.len() - 1
        });
        let (_, using, pids) = &mut projects[at];
        let is_ours = agent != 0 || is_agents(root);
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
            let cpu = part(time - earlier.unwrap_or(time).min(time));
            // Windows gets some wrong by hundreds of GB: those are no measurement at all.
            let vram = seen.memory.get(&pid).copied().filter(|vram| *vram <= counters.memory).unwrap_or(0).min(seen.card);
            using.cpu += cpu;
            using.ram += ram;
            using.vram += vram;
            if is_ours && pid != agent {
                let (parent, name) = about.get(&pid).map(|(parent, name)| (*parent, (*name).clone())).unwrap_or_default();
                // What an agent started itself has to be matched to its command; the rest goes with its parent.
                let command = if parent == agent || agent == 0 { command_line(pid).unwrap_or_default() } else { String::new() };
                if !is_runner(&command) {
                    running.push(Process { pid, parent, name, command, started, cores: cpu * cores / 100.0, ram, vram, agent, project: project.clone() });
                }
            }
            pids.insert(pid);
            todo.extend(by_parent.get(&pid).into_iter().flatten().map(|child| (*child, started)));
        }
    }
    for (_, using, pids) in &mut projects {
        using.gpu = seen.busiest(Some(pids));
    }
    Look {
        at: Instant::now(), secs: before.map_or(0.0, |b| b.at.elapsed().as_secs_f64()), system, processes, all, running,
        machine: turns::Machine { cores, ram: memory.ullTotalPhys, vram: if counters.memory < OWN_MEMORY { 0 } else { counters.memory } },
        ram_free: memory.ullAvailPhys, promise_free: memory.ullAvailPageFile as f64 / memory.ullTotalPageFile.max(1) as f64, paging: seen.paging,
        projects: projects.into_iter().map(|(name, using, _)| (name, using)).collect(),
    }
}

/// Now, as Windows counts: in 100 ns since 1601.
pub fn now_ticks() -> u64 {
    // SAFETY: no arguments.
    ticks(unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() })
}

/// `most`: how many places there are now, without a window and with one.
pub fn turns(most: Option<(usize, usize)>) -> Vec<Turns> {
    let mut turns = turns_in(&std::env::temp_dir(), |pid| process(pid).is_some());
    if let Some((runs, windows)) = most {
        for t in &mut turns {
            t.of = t.of.min(if t.label == TURNS[0].2[1].1 { windows } else { runs });
        }
    }
    turns
}

fn turns_in(temp: &Path, is_alive: impl Fn(u32) -> bool) -> Vec<Turns> {
    TURNS.iter().flat_map(|(folder, project, kinds)| kinds.iter().map(move |kind| (folder, project, kind)))
        .filter_map(|(folder, project, (kind, label, of))| {
            let places = std::fs::read_dir(temp.join(folder).join(kind)).ok()?;
            let used = places.flatten()
                .filter_map(|p| std::fs::read_to_string(p.path()).ok()?.trim().parse().ok())
                .filter(|pid| is_alive(*pid)).count();
            (used > 0).then(|| Turns { project: project.to_string(), label: label.to_string(), used, of: *of })
        }).collect()
}

/// Windows' own counters, which work for every make of graphics card. One that a PC doesn't have says nothing.
struct Counters {
    query: isize,
    engines: isize,
    memories: isize,
    cards: isize,
    paging: isize,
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
    paging: f64,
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

impl Counters {
    fn open() -> Self {
        let [mut query, mut engines, mut memories, mut cards, mut paging] = [0isize; 5];
        // SAFETY: the counters live as long as the query, which stays open as long as the app.
        unsafe {
            PdhOpenQueryW(PCWSTR::null(), 0, &mut query);
            PdhAddEnglishCounterW(query, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut engines);
            PdhAddEnglishCounterW(query, w!("\\GPU Process Memory(*)\\Dedicated Usage"), 0, &mut memories);
            PdhAddEnglishCounterW(query, w!("\\GPU Adapter Memory(*)\\Dedicated Usage"), 0, &mut cards);
            PdhAddEnglishCounterW(query, w!("\\Memory(*)\\Pages Input/sec"), 0, &mut paging);
        }
        // SAFETY: plain COM calls on an object of our own.
        let memory = unsafe {
            CreateDXGIFactory1::<IDXGIFactory1>().map_or(0, |factory| (0..)
                .map_while(|i| factory.EnumAdapters1(i).ok())
                .filter_map(|card| card.GetDesc1().ok())
                .map(|d| d.DedicatedVideoMemory as u64).max().unwrap_or(0))
        };
        Self { query, engines, memories, cards, paging, memory }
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
        each(self.paging, |_, pages| seen.paging = pages);
        seen
    }
}

/// Every value `counter` has now, by name.
fn each(counter: isize, mut take: impl FnMut(&str, f64)) {
    if counter == 0 {
        return;
    }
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
        // As on a PC that has none of the counters.
        let mut counters = Counters { query: 0, engines: 0, memories: 0, cards: 0, paging: 0, memory: 0 };
        let mut child = std::process::Command::new("ping").args(["-n", "3", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let agents = [("Us".to_string(), std::process::id())];
        let before = measure(&agents, None, &mut counters);
        let end = Instant::now() + Duration::from_millis(300);
        while Instant::now() < end {}
        let look = measure(&agents, Some(&before), &mut counters);
        child.kill().unwrap();
        let (name, using) = &look.projects[0];
        assert!(name == "Us" && using.cpu > 0.0 && using.ram > 1_000_000, "{using:?}");
        assert!(look.running.iter().any(|p| p.pid == child.id() && p.agent == std::process::id()));
        assert!(look.running.iter().all(|p| p.pid != std::process::id())); // the agent itself is no job
        assert!(look.all.ram < look.machine.ram && look.all.cpu > 0.0 && look.all.cpu <= 100.0 && look.machine.vram == 0);
        assert!((0.0..=1.0).contains(&look.promise_free));
    }

    #[test]
    fn a_place_left_by_a_process_that_is_gone_is_free() {
        let temp = std::env::temp_dir().join(format!("ma-turns-{}", std::process::id()));
        let places = temp.join("critterra-godot-slots").join("headless");
        std::fs::create_dir_all(&places).unwrap();
        for (name, pid) in [("slot0", "1"), ("slot1", "2"), ("slot2", "")] {
            std::fs::write(places.join(name), pid).unwrap();
        }
        let found = turns_in(&temp, |pid| pid == 1);
        std::fs::remove_dir_all(&temp).unwrap();
        assert_eq!(found, [Turns { project: "Critterra Wilds".into(), label: "Hidden test runs".into(), used: 1, of: 10 }]);
    }
}
