//! names the build for about (the short commit and the day, as EYEPIECE_COMMIT and EYEPIECE_BUILT), links the
//! program's icon into the exe, and copies the ffmpeg dlls and ffmpeg's program beside the built program and its
//! tests, so `cargo run` and `cargo test` start without a path set and can export.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let git = |args: &[&str]| Command::new("git").args(args).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    // built again whenever the checkout moves to another commit: git logs every move of HEAD
    if let Some(log) = git(&["rev-parse", "--path-format=absolute", "--git-path", "logs/HEAD"]) {
        println!("cargo:rerun-if-changed={log}");
    }
    println!("cargo:rustc-env=EYEPIECE_COMMIT={}", git(&["rev-parse", "--short", "HEAD"]).unwrap_or_else(|| "unknown".into()));
    println!("cargo:rustc-env=EYEPIECE_BUILT={}", today());
    let windows = std::env::var("CARGO_CFG_WINDOWS").is_ok();
    if windows {
        // the icon as scripts\icon.ps1 compiled it: the linker takes a resource file as it is. the program only, not
        // its tests
        let icon = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets").join("icon").join("eyepiece.res");
        println!("cargo:rerun-if-changed={}", icon.display());
        println!("cargo:rustc-link-arg-bins={}", icon.display());
    }
    let Ok(ffmpeg) = std::env::var("FFMPEG_DIR") else { return };
    // OUT_DIR is under target/<profile>/build (build/<pkg>-<hash>/out, or build/<pkg>/<hash>/out from cargo 1.100): the
    // program lands in the profile's folder, its tests in deps beside it
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let Some(profile) = out.ancestors().find(|dir| dir.file_name().is_some_and(|name| name == "build")).and_then(|build| build.parent()) else { return };
    // from cargo 1.100 a test runs from a folder of its own: cargo puts a search path under target on the path of what
    // it runs, so the tests find the dlls by this
    println!("cargo:rustc-link-search=native={}", profile.display());
    let Ok(files) = std::fs::read_dir(PathBuf::from(ffmpeg).join("bin")) else { return };
    // the dlls on windows, and on every system ffmpeg's program, which export runs (adr 0011)
    let program = if windows { "ffmpeg.exe" } else { "ffmpeg" };
    for file in files.flatten().map(|e| e.path()).filter(|p| (windows && p.extension().is_some_and(|e| e == "dll")) || p.file_name().is_some_and(|n| n == program)) {
        // copied again when ffmpeg is built again in place (spike/mac/setup.sh): a copy kept from before ran the old
        // program. one in use by a player running from here is left as it is
        println!("cargo:rerun-if-changed={}", file.display());
        for dir in [profile.to_path_buf(), profile.join("deps")] {
            let _ = std::fs::copy(&file, dir.join(file.file_name().unwrap()));
        }
    }
}

/// the day, in utc, as YYYY-MM-DD (howard hinnant's days-to-civil)
fn today() -> String {
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    let year = year_of_era + era * 400 + (month <= 2) as i64;
    format!("{year:04}-{month:02}-{day:02}")
}
