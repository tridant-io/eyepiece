//! the probe (adr 0011): which encoders open and write a frame on this machine, found by a one-frame encode of each
//! with ffmpeg's program. it runs at the first export, never at launch, and its answer is kept in eyepiece's own cache
//! folder, keyed by the graphics cards with their drivers and by ffmpeg's version: a new card, driver or ffmpeg is
//! probed again.

use super::Encoders;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// what the probe tries on this system: the encoders adr 0011 allows here, and pcm, which every ffmpeg has
const TRIED: &[&str] = if cfg!(target_os = "macos") {
    &["h264_videotoolbox", "hevc_videotoolbox", "prores_videotoolbox", "prores_ks", "hap", "png", "aac_at", "pcm_s24le"]
} else {
    &["h264_nvenc", "hevc_nvenc", "h264_amf", "hevc_amf", "h264_mf", "hevc_mf", "prores_ks", "hap", "png", "aac_mf", "pcm_s24le"]
};

/// how long one encoder may take to open and write its frame: a driver that hangs is taken not to work
const PATIENCE: Duration = Duration::from_secs(20);

/// the cache file's first line
const HEADER: &str = "eyepiece's encoders, as an export found them (adr 0011)";

/// the last answer this run has, from the probe or the cache: what `encoders` hands out
static LAST: Mutex<Option<Encoders>> = Mutex::new(None);

/// what this machine can encode, as the last export found it: the cache's answer until this run's first export has
/// checked it, and none before any export ever ran here. it reads one small file the first time, and starts nothing.
pub fn encoders() -> Encoders {
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    last.get_or_insert_with(|| cache_file().and_then(|file| read(&file)).map(|(_, found)| found).unwrap_or_default()).clone()
}

/// ffmpeg's program, beside eyepiece's own: the build puts it beside the player, the installer and the app bundle
/// beside the installed program
pub(crate) fn program() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    // from cargo 1.100 a test runs from target/<profile>/build/<pkg>/<hash>/out, a folder the build cannot know: the
    // build puts the program in the profile's folder, above it (build.rs)
    let profile = exe.ancestors().find(|dir| dir.file_name().is_some_and(|name| name == "build")).and_then(Path::parent).filter(|_| cfg!(test));
    let mut places = [exe.parent(), profile].into_iter().flatten().map(|dir| dir.join(if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" }));
    places.find(|at| at.is_file())
}

/// ffmpeg's program as a process of its own, behind the player: idle priority with no console window on windows, the
/// utility class of service on a mac (decision 6). idle, not below-normal: a cpu encode at below-normal beside a 4k
/// prores clip playing doubled its late frames (measured 2026-11-28); idle still has every core no one else wants
pub(crate) fn spawnable(program: &Path) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const IDLE_PRIORITY_CLASS: u32 = 0x0000_0040;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut command = Command::new(program);
        command.creation_flags(IDLE_PRIORITY_CLASS | CREATE_NO_WINDOW);
        command
    }
    #[cfg(not(windows))]
    {
        // taskpolicy starts the program in its own place, under the same process id, with the class it was given,
        // under a shell that watches over it (`WATCH`)
        let mut command = Command::new("/bin/sh");
        command.args(["-c", WATCH, "sh", "/usr/sbin/taskpolicy", "-c", "utility"]).arg(program);
        command
    }
}

/// a mac has no job to end a program with its parent, and ffmpeg's program does not stop when the pipe its progress
/// goes to breaks (measured, 2026-11-28): this shell starts it, and kills it when the shell's input, which the player
/// holds open for its whole life, closes, however the player ended. otherwise it waits for the program and ends as it
/// does. only the program keeps the pipes it was given
#[cfg(not(windows))]
const WATCH: &str = r#"exec 3<&0
"$@" &
program=$!
exec </dev/null >/dev/null 2>&1
( read -r _ <&3; kill -9 $program ) &
watch=$!
wait $program
ended=$?
kill $watch
exit $ended"#;

/// starts ffmpeg's program as `command` asks. on windows it joins a job the player holds open for its whole life,
/// which the system ends with every program in it when the player ends however it ends, a crash or a kill too. on a
/// mac its shell's input is a pipe from the player, which the child holds: dropping its stdin, or the player ending,
/// ends the program
pub(crate) fn spawn(command: &mut Command) -> std::io::Result<std::process::Child> {
    #[cfg(not(windows))]
    command.stdin(Stdio::piped());
    let child = command.spawn()?;
    #[cfg(windows)]
    if let Some(job) = job() {
        use std::os::windows::io::AsRawHandle;
        // one that could not join runs on as before: an export is not refused for it
        let _ = unsafe { windows::Win32::System::JobObjects::AssignProcessToJobObject(job, windows::Win32::Foundation::HANDLE(child.as_raw_handle())) };
    }
    Ok(child)
}

/// the job every ffmpeg joins, made once: its handle is never closed, so it is closed, and its programs ended
/// (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`), only as the player's process ends
#[cfg(windows)]
fn job() -> Option<windows::Win32::Foundation::HANDLE> {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::JobObjects::{CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE};
    // the handle as a number: the raw pointer may not be shared between threads
    static JOB: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let made = *JOB.get_or_init(|| unsafe {
        let Ok(job) = CreateJobObjectW(None, windows::core::PCWSTR::null()) else { return 0 };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(job, JobObjectExtendedLimitInformation, &limits as *const _ as *const std::ffi::c_void, std::mem::size_of_val(&limits) as u32).is_err() {
            let _ = CloseHandle(job);
            return 0;
        }
        job.0 as usize
    });
    (made != 0).then(|| HANDLE(made as *mut std::ffi::c_void))
}

/// what this machine can encode now: the cache's answer when its key is this machine's, else the probe's, which is
/// then kept. Err when there is no ffmpeg program to ask.
pub(crate) fn find() -> Result<Encoders, String> {
    let program = program().ok_or("ffmpeg's program is not beside eyepiece, so it cannot re-encode")?;
    let key = key(&program)?;
    let file = cache_file();
    let found = match file.as_deref().and_then(read) {
        Some((kept, found)) if kept == key => found,
        _ => {
            let found = probe(&program);
            if let Some(file) = &file {
                if let Err(why) = write(file, &key, &found) {
                    eprintln!("eyepiece: the encoders found were not kept: {why}");
                }
            }
            found
        }
    };
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(found.clone());
    Ok(found)
}

/// what the cache is kept under: ffmpeg's version and how it was configured, as its program says them, so a build of
/// the same version made another way is probed again, and this machine's graphics cards with their drivers
fn key(program: &Path) -> Result<String, String> {
    let mut child = spawn(spawnable(program).args(["-hide_banner", "-version"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())).map_err(|e| format!("ffmpeg's program did not start: {e}"))?;
    // read whole before the wait, which closes its input, and so on a mac ends it
    let mut text = String::new();
    let _ = child.stdout.take().map(|mut out| std::io::Read::read_to_string(&mut out, &mut text));
    let _ = child.wait();
    let build: Vec<&str> = text.lines().map(str::trim).filter(|line| line.starts_with("ffmpeg version") || line.starts_with("configuration:")).collect();
    Ok(format!("{} · {}", build.join(" · "), crate::sys::cards()))
}

/// every encoder tried at once, each in a process of its own: those that wrote their frame
pub(crate) fn probe(program: &Path) -> Encoders {
    let works: Vec<bool> = std::thread::scope(|scope| {
        let tries: Vec<_> = TRIED.iter().map(|name| scope.spawn(move || works(program, name))).collect();
        tries.into_iter().map(|t| t.join().unwrap_or(false)).collect()
    });
    Encoders { working: TRIED.iter().zip(works).filter(|(_, works)| *works).map(|(name, _)| name.to_string()).collect() }
}

/// one encoder, asked for one frame of a made-up picture, or a tenth of a second of a made-up tone, into nothing
fn works(program: &Path, encoder: &str) -> bool {
    let sound = encoder.starts_with("aac") || encoder.starts_with("pcm");
    let made = if sound { "sine=r=48000:d=1[o]" } else { "color=c=gray:s=640x360:r=30:d=1[o]" };
    let mut command = spawnable(program);
    command.args(["-hide_banner", "-nostdin", "-loglevel", "quiet", "-filter_complex", made, "-map", "[o]"]);
    if sound {
        command.args(["-t", "0.1", "-ac", "2", "-c:a", encoder]);
    } else {
        command.args(["-frames:v", "1", "-c:v", encoder]);
    }
    let Ok(mut child) = spawn(command.args(["-f", "null", "-"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())) else { return false };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if started.elapsed() < PATIENCE => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// the cache's file: `encoders.txt` in eyepiece's folder of the os cache folder, or of `EYEPIECE_CACHE`, as the
/// previews' cache has it. the tests keep theirs in the temporary folder, out of the owner's cache
fn cache_file() -> Option<PathBuf> {
    if cfg!(test) {
        return Some(std::env::temp_dir().join("eyepiece-tests-encoders.txt"));
    }
    let system = if cfg!(windows) { std::env::var_os("LOCALAPPDATA").map(PathBuf::from) } else { std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Library/Caches")) };
    Some(std::env::var_os("EYEPIECE_CACHE").map(PathBuf::from).or(system)?.join("eyepiece").join("cache").join("encoders.txt"))
}

/// the key a cache file was kept under, and what it found. None for no file, or one this build did not write
fn read(file: &Path) -> Option<(String, Encoders)> {
    let text = std::fs::read_to_string(file).ok()?;
    let mut lines = text.lines();
    (lines.next()? == HEADER).then_some(())?;
    let key = lines.next()?.strip_prefix("key: ")?.to_string();
    let working = lines.next()?.strip_prefix("working:")?.split_whitespace().map(str::to_string).collect();
    Some((key, Encoders { working }))
}

/// keeps an answer: written whole beside the file, then put in its place
fn write(file: &Path, key: &str, found: &Encoders) -> std::io::Result<()> {
    std::fs::create_dir_all(file.parent().unwrap_or(Path::new(".")))?;
    let temp = file.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&temp, format!("{HEADER}\nkey: {key}\nworking: {}\n", found.working.join(" ")))?;
    std::fs::rename(&temp, file)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// the probe on this machine, once a run: the tests that need an encoder ask it before they run
    pub(crate) fn here() -> &'static Encoders {
        static FOUND: std::sync::OnceLock<Encoders> = std::sync::OnceLock::new();
        FOUND.get_or_init(|| probe(&program().expect("ffmpeg's program beside the tests: build with FFMPEG_DIR set")))
    }

    /// the probe finds the encoders every ffmpeg of ours has, hap among them (the mac's is built with snappy), and says
    /// what this machine has besides. what it found is printed, for adr 0011: `cargo test the_probe_finds -- --nocapture`
    #[test]
    fn the_probe_finds_what_opens_here() {
        let started = Instant::now();
        let found = here();
        println!("probe: {} in {} ms · {}", found.working.join(" "), started.elapsed().as_millis(), key(&program().unwrap()).unwrap());
        for always in ["prores_ks", "png", "pcm_s24le", "hap"] {
            assert!(found.working.iter().any(|w| w == always), "{always}: {found:?}");
        }
        // an encoder this ffmpeg does not have is not found
        assert!(!works(&program().unwrap(), "no_such_encoder"));
    }

    /// ffmpeg's program dies with the player that started it, however the player ends (the owner's ask, 2026-11-27):
    /// an export's ffmpeg runs at idle priority on windows: at below-normal, a prores or hap q encode beside a 4k prores
    /// clip playing doubled its late frames, and at idle they were as with no export at all (measured 2026-11-28)
    #[cfg(windows)]
    #[test]
    fn an_exports_ffmpeg_runs_at_idle_priority() {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{GetPriorityClass, OpenProcess, IDLE_PRIORITY_CLASS, PROCESS_QUERY_LIMITED_INFORMATION};
        let endless = ["-hide_banner", "-nostdin", "-loglevel", "error", "-f", "lavfi", "-i", "nullsrc=s=16x16:r=1", "-f", "null", "-"];
        let mut ffmpeg = spawnable(&program().unwrap()).args(endless).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let class = unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, ffmpeg.id()).unwrap();
            let class = GetPriorityClass(handle);
            let _ = CloseHandle(handle);
            class
        };
        ffmpeg.kill().unwrap();
        ffmpeg.wait().unwrap();
        assert_eq!(class, IDLE_PRIORITY_CLASS.0);
    }

    /// a copy of these tests stands for the player, starts an encode that would run on, reads its progress as an export
    /// does, and is killed; its ffmpeg is gone within two seconds
    #[test]
    fn ffmpeg_dies_with_its_player() {
        use std::io::{BufRead, BufReader};
        // a word in the program's arguments, by which a mac finds it and its watch: the pid it was given is the watch's
        if let Some(mark) = std::env::var_os("EYEPIECE_TEST_PLAYER") {
            let mark = format!("comment={}", mark.to_string_lossy());
            let endless = ["-hide_banner", "-nostdin", "-loglevel", "error", "-nostats", "-progress", "pipe:1", "-filter_complex", "testsrc2=s=640x360:r=30[v]", "-map", "[v]", "-metadata", &mark, "-c:v", "png", "-f", "null", "-"];
            let mut ffmpeg = spawn(spawnable(&program().unwrap()).args(endless).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())).unwrap();
            println!("ffmpeg {}", ffmpeg.id());
            for _ in BufReader::new(ffmpeg.stdout.take().unwrap()).lines() {}
            return;
        }
        let mark = format!("eyepiece-test-player-{}", std::process::id());
        let mut player = Command::new(std::env::current_exe().unwrap()).args(["--exact", "export::probe::tests::ffmpeg_dies_with_its_player", "--nocapture"]).env("EYEPIECE_TEST_PLAYER", &mark).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let said = BufReader::new(player.stdout.take().unwrap());
        let pid: u32 = said.lines().map_while(Result::ok).find_map(|line| line.strip_prefix("ffmpeg ").and_then(|pid| pid.trim().parse().ok())).expect("the player names its ffmpeg");
        // its encode under way
        std::thread::sleep(Duration::from_millis(500));
        assert!(alive(pid, &mark), "ffmpeg runs");
        player.kill().unwrap();
        player.wait().unwrap();
        let killed = Instant::now();
        while alive(pid, &mark) && killed.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let (lasted, outlived) = (killed.elapsed(), alive(pid, &mark));
        if outlived {
            end(pid, &mark);
        }
        println!("ffmpeg after its player was killed: {} for {} ms", if outlived { "still running" } else { "gone" }, lasted.as_millis());
        assert!(!outlived, "ffmpeg outlived its player");
    }

    /// whether the program runs: on windows, as its exit code says (259, still active); on a mac, whether any process
    /// has `mark` among its arguments, the program or its watch
    #[cfg(windows)]
    fn alive(pid: u32, _mark: &str) -> bool {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
        unsafe {
            let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
            let mut code = 0;
            let running = GetExitCodeProcess(process, &mut code).is_ok() && code == 259;
            let _ = CloseHandle(process);
            running
        }
    }

    #[cfg(not(windows))]
    fn alive(_pid: u32, mark: &str) -> bool {
        Command::new("pgrep").args(["-f", mark]).stdout(Stdio::null()).status().unwrap().success()
    }

    /// ends what a failed case left running
    fn end(pid: u32, mark: &str) {
        let _ = if cfg!(windows) { Command::new("taskkill").args(["/PID", &pid.to_string(), "/F"]).output() } else { Command::new("pkill").args(["-9", "-f", mark]).output() };
    }

    /// the cache's key names ffmpeg's version and how it was configured, so a build of the same version made another
    /// way (the mac's, once snappy was added for hap) is probed again
    #[test]
    fn the_key_names_how_ffmpeg_was_built() {
        let key = key(&program().unwrap()).unwrap();
        assert!(key.starts_with("ffmpeg version ") && key.contains(" · configuration: ") && key.contains("--enable-shared"), "{key}");
    }

    /// the cache keeps the key and the answer, and a file it did not write reads as none
    #[test]
    fn the_cache_keeps_its_key_and_answer() {
        let dir = std::env::temp_dir().join(format!("eyepiece-probe-{}", std::process::id()));
        let file = dir.join("encoders.txt");
        let found = Encoders { working: vec!["h264_nvenc".into(), "aac_mf".into()] };
        write(&file, "ffmpeg version n9 · a card 1.2", &found).unwrap();
        assert_eq!(read(&file), Some(("ffmpeg version n9 · a card 1.2".to_string(), found)));
        std::fs::write(&file, "someone's\n").unwrap();
        assert_eq!(read(&file), None);
        std::fs::remove_file(&file).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }
}
