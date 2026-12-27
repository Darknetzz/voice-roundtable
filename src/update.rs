//! A newer version of the app: looked for among its releases on GitHub, downloaded beside the
//! exe, checked, and put in its place. No window: `tauri/src/update.rs` tells the page.
//!
//! What is trusted is GitHub, over HTTPS: the file must be one of this repository's releases and
//! have the SHA-256 GitHub lists for it.

use crate::api;
use crate::config::Channel;
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const RELEASES: &str = "https://api.github.com/repos/Darknetzz/voice-roundtable/releases?per_page=50";
/// Where every file of a release is, whatever the list says.
const FILES: &str = "https://github.com/Darknetzz/voice-roundtable/releases/download/";
/// How `scripts/release.ps1` ends the notes it publishes: the same for each version.
const FOOT: &str = "\n\nWindows x64. Needs the models";
/// The release with the latest build of `dev`, as `scripts/ci/publish-dev.sh` puts it there.
const ROLLING: &str = "dev-rolling";
/// How the name of the app's file ends, for the system this one is built for. There is one for x64 alone:
/// another processor finds no update.
const SYSTEM: &str = match (cfg!(windows), cfg!(target_arch = "x86_64")) {
    (true, _) => "windows-x64.exe",
    (false, true) => "linux-x64",
    (false, false) => "linux-other",
};
/// Where its notes begin to say what is new.
const SINCE: &str = "## Since ";
/// How long GitHub has to answer with the list, and to send the exe.
const ANSWER: Duration = Duration::from_secs(15);
const DOWNLOAD: Duration = Duration::from_secs(60 * 60);
/// Larger than any release: a size past it is a mistake.
const MAX_SIZE: u64 = 1 << 30;

/// The version that runs now.
const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// When the commit it was built from was made. Empty if that was not known.
const COMMITTED: &str = env!("BUILD_COMMITTED");

/// A version to update to.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    /// What it and the versions since the current one brought, newest first, in markdown.
    pub notes: String,
    url: String,
    size: u64,
    /// As GitHub writes it: lowercase hex.
    sha256: String,
}

#[derive(Deserialize)]
struct Listed {
    tag_name: String,
    name: Option<String>,
    /// When the commit its tag is on was made, not when it was published.
    created_at: String,
    draft: bool,
    prerelease: bool,
    body: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
}

/// The app's file in a release, by its version or `dev`.
fn file(version: &str) -> String {
    format!("roundtable-{version}-{SYSTEM}")
}

/// `v0.18.0` or `0.18.0` as numbers, to compare. None for any other tag.
fn number(version: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> =
        version.strip_prefix('v').unwrap_or(version).split('.').map(|part| part.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
}

/// Whether a commit was made after another, by their times as GitHub writes them, such as
/// `2026-12-21T21:50:09Z`: in that form the later one is the greater text.
fn later(time: &str, than: &str) -> bool {
    let written = |time: &str| time.len() == 20 && time.ends_with('Z');
    written(time) && written(than) && time > than
}

/// A release's file, once what GitHub says of it can be right.
fn checked(version: String, notes: String, asset: &Asset) -> Result<Release> {
    let sha256 = asset.digest.as_deref().and_then(|digest| digest.strip_prefix("sha256:")).unwrap_or_default();
    ensure!(
        sha256.len() == 64 && sha256.bytes().all(|b| b.is_ascii_hexdigit()),
        "GitHub lists no checksum for {version}: download it by hand"
    );
    ensure!(asset.browser_download_url.starts_with(FILES), "{version} is not where the app's releases are");
    ensure!((1..=MAX_SIZE).contains(&asset.size), "{version} has a size that cannot be right");
    let (url, sha256) = (asset.browser_download_url.clone(), sha256.to_ascii_lowercase());
    Ok(Release { version, notes, url, size: asset.size, sha256 })
}

/// What in GitHub's list is newer than `current`, built from a commit made at `committed`, and has
/// the app in it. Numbered versions go by their number. A development build has the number of the
/// version before it, so it goes by its commit; where none is newer, a numbered version may be.
fn newest(list: &str, current: &str, committed: &str, channel: Channel) -> Result<Option<Release>> {
    let listed: Vec<Listed> = serde_json::from_str(list).context("GitHub's list of releases cannot be read")?;
    let now = number(current).context("this version has no number")?;
    let (rolling, numbered): (Vec<_>, Vec<_>) =
        listed.into_iter().filter(|release| !release.draft).partition(|release| release.tag_name == ROLLING);
    let mut newer: Vec<([u32; 3], Listed)> = numbered
        .into_iter()
        .filter(|release| !release.prerelease)
        .filter_map(|release| Some((number(&release.tag_name)?, release)))
        .filter(|(number, _)| *number > now)
        .collect();
    newer.sort_by_key(|(number, _)| std::cmp::Reverse(*number));
    let named = |[a, b, c]: [u32; 3]| format!("{a}.{b}.{c}");
    let body = |release: &Listed| release.body.as_deref().unwrap_or_default().replace("\r\n", "\n");
    let notes = |newer: &[([u32; 3], Listed)]| -> Vec<String> {
        let each = newer.iter().map(|(number, release)| {
            format!("## {}\n\n{}", named(*number), body(release).split(FOOT).next().unwrap_or_default().trim())
        });
        each.collect()
    };
    if channel == Channel::Dev {
        let build = rolling.iter().find(|release| later(&release.created_at, committed));
        let exe = |release: &&Listed| release.assets.iter().position(|asset| asset.name == file("dev"));
        if let Some((release, at)) = build.and_then(|release| Some((release, exe(&release)?))) {
            let version = release.name.clone().filter(|name| !name.is_empty()).unwrap_or_else(|| ROLLING.into());
            let body = body(release);
            let since = body.find(SINCE).map_or("", |at| body[at..].trim());
            let all: Vec<String> = [since.to_string()].into_iter().chain(notes(&newer)).collect();
            return checked(version, all.join("\n\n").trim().to_string(), &release.assets[at]).map(Some);
        }
    }
    // The name `scripts/release.ps1` gives the exe.
    let exe = |(number, release): &([u32; 3], Listed)| {
        let name = file(&named(*number));
        release.assets.iter().position(|asset| asset.name == name)
    };
    let Some((at, asset)) = newer.iter().enumerate().find_map(|(at, release)| Some((at, exe(release)?))) else {
        return Ok(None);
    };
    let newer = &newer[at..];
    let (number, release) = &newer[0];
    checked(named(*number), notes(newer).join("\n\n"), &release.assets[asset]).map(Some)
}

/// Ask GitHub for a version newer than this one.
pub fn check(channel: Channel) -> Result<Option<Release>> {
    let mut answer = api::agent(ANSWER)
        .get(RELEASES)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(api::plain)
        .context("GitHub could not be asked")?;
    let status = answer.status().as_u16();
    ensure!(status == 200, "GitHub answered with {status}: try again later");
    newest(&answer.body_mut().read_to_string().map_err(api::plain)?, CURRENT, COMMITTED, channel)
}

/// `roundtable.exe` with more after it: a file of the update, beside the exe.
fn beside(exe: &Path, end: &str) -> PathBuf {
    let mut name = exe.as_os_str().to_owned();
    name.push(end);
    name.into()
}

/// Download a release beside `exe` and check it. `progress` is told the percent as it grows.
/// Nothing is left of one that failed.
pub fn download(release: &Release, exe: &Path, progress: impl FnMut(u32)) -> Result<()> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(DOWNLOAD))
        .timeout_connect(Some(ANSWER))
        .http_status_as_error(false)
        .https_only(true)
        .build()
        .into();
    fetch(&agent, release, exe, progress)
}

fn fetch(agent: &ureq::Agent, release: &Release, exe: &Path, progress: impl FnMut(u32)) -> Result<()> {
    let to = beside(exe, ".new");
    // Before anything is asked for: the folder may not be ours to write in.
    let file = held(&to).with_context(|| format!("{} cannot be written", to.display()))?;
    let done = receive(agent, release, file, progress);
    if done.is_err() {
        let _ = fs::remove_file(&to);
    }
    done
}

/// A new file that no other instance of the app can write or delete meanwhile.
fn held(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 1); // FILE_SHARE_READ
    options.open(path)
}

fn receive(agent: &ureq::Agent, release: &Release, mut file: File, mut progress: impl FnMut(u32)) -> Result<()> {
    let answer = agent.get(&release.url).call().map_err(api::plain).context("the download did not start")?;
    let status = answer.status().as_u16();
    ensure!(status == 200, "the download was answered with {status}");
    // One byte past the limit is an error of the reader's own, so it is told apart here.
    let mut body = answer.into_body().into_with_config().limit(release.size + 2).reader();
    let (mut hash, mut got, mut told) = (Sha256::new(), 0, None);
    let mut buffer = vec![0; 1 << 16];
    loop {
        let n = body.read(&mut buffer).context("the download broke off")?;
        if n == 0 {
            break;
        }
        got += n as u64;
        ensure!(got <= release.size, "the download is larger than it should be");
        hash.update(&buffer[..n]);
        file.write_all(&buffer[..n]).context("the download cannot be written")?;
        let percent = (got * 100 / release.size) as u32;
        if told != Some(percent) {
            told = Some(percent);
            progress(percent);
        }
    }
    ensure!(got == release.size, "the download broke off");
    let sum: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    if sum != release.sha256 {
        bail!("the download is not the file GitHub lists: its checksum differs");
    }
    file.sync_all().context("the download cannot be written")
}

/// Put the downloaded exe in the place of `exe`, which may be running: Windows lets a running exe
/// be renamed, not replaced. What runs goes on as it is, and the next start is the new version.
pub fn swap(exe: &Path) -> Result<()> {
    let new = beside(exe, ".new");
    ensure!(new.is_file(), "the download is gone");
    // One from an update before may still run in another instance: it keeps its name.
    let old = (0..100)
        .map(|n| beside(exe, &if n == 0 { ".old".into() } else { format!(".old{n}") }))
        .find(|old| !old.exists() || fs::remove_file(old).is_ok())
        .context("the versions before could not be removed")?;
    // A download may not be run on Linux until it is said that it may.
    #[cfg(unix)]
    fs::metadata(exe)
        .and_then(|now| fs::set_permissions(&new, now.permissions()))
        .context("the download cannot be made a program")?;
    fs::rename(exe, &old).with_context(|| format!("{} cannot be replaced", exe.display()))?;
    if let Err(e) = fs::rename(&new, exe) {
        fs::rename(&old, exe).with_context(|| format!("the app is now {}: rename it back", old.display()))?;
        return Err(e).with_context(|| format!("{} cannot be replaced", exe.display()));
    }
    Ok(())
}

/// Delete what updates left beside `exe`. True once nothing is left: the version before may still
/// be closing.
pub fn tidy(exe: &Path) -> bool {
    let Some((folder, name)) = exe.parent().zip(exe.file_name().and_then(|name| name.to_str())) else { return true };
    let Ok(files) = fs::read_dir(folder) else { return true };
    let mut clean = true;
    for file in files.flatten() {
        let found = file.file_name();
        let Some(end) = found.to_str().and_then(|found| found.strip_prefix(name)) else { continue };
        let old = end.strip_prefix(".old").is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()));
        if old || end == ".new" {
            clean &= fs::remove_file(file.path()).is_ok();
        }
    }
    clean
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn release(version: &str) -> Value {
        let exe = file(version);
        json!({
            "tag_name": format!("v{version}"), "name": version, "created_at": "2026-12-01T00:00:00Z", "draft": false, "prerelease": false,
            "body": format!("- News of {version}\r\n\r\nWindows x64. Needs the models in `models/`."),
            "assets": [
                { "name": "roundtable-android.apk", "browser_download_url": "x", "size": 1, "digest": null },
                {
                    "name": exe, "browser_download_url": format!("{FILES}v{version}/{exe}"),
                    "size": 5, "digest": format!("sha256:{}", "a".repeat(64)),
                },
            ],
        })
    }

    /// The build of `dev`, of a commit made at this time.
    fn rolling(committed: &str) -> Value {
        json!({
            "tag_name": ROLLING, "name": "0.9.0-dev+abc1234", "created_at": committed, "draft": false, "prerelease": true,
            "body": "The latest build of `dev`.\r\n\r\n## Since 0.9.0\r\n\r\n### Added\r\n\r\n- More\r\n",
            "assets": [{
                "name": file("dev"), "browser_download_url": format!("{FILES}{ROLLING}/{}", file("dev")),
                "size": 5, "digest": format!("sha256:{}", "b".repeat(64)),
            }],
        })
    }

    const THEN: &str = "2026-12-21T21:50:09Z";
    const NEXT: &str = "2026-12-21T21:50:10Z";

    fn found(list: Value, current: &str) -> Option<Release> {
        newest(&list.to_string(), current, THEN, Channel::Stable).unwrap()
    }

    fn found_dev(list: Value, current: &str, committed: &str) -> Option<Release> {
        newest(&list.to_string(), current, committed, Channel::Dev).unwrap()
    }

    #[test]
    fn a_development_build_is_found_by_its_commit_where_those_are_wanted() {
        let list = json!([rolling(NEXT), release("0.9.0"), release("0.8.0")]);
        assert_eq!(found(list.clone(), "0.9.0"), None);
        let new = found_dev(list.clone(), "0.9.0", THEN).unwrap();
        assert_eq!(
            (new.version.as_str(), new.notes.as_str()),
            ("0.9.0-dev+abc1234", "## Since 0.9.0\n\n### Added\n\n- More")
        );
        assert_eq!(new.sha256, "b".repeat(64));
        // From an older version, with what that one lacks as well.
        let new = found_dev(list.clone(), "0.8.0", THEN).unwrap();
        assert!(new.notes.ends_with("- More\n\n## 0.9.0\n\n- News of 0.9.0"), "{}", new.notes);
        // This very build, one made after it, and one that does not know its commit.
        for committed in [NEXT, "2027-01-01T00:00:00Z", ""] {
            assert_eq!(found_dev(list.clone(), "0.9.0", committed), None, "{committed}");
        }
    }

    #[test]
    fn a_numbered_version_is_found_where_no_development_build_is_newer() {
        let (mut draft, mut bare) = (rolling(NEXT), rolling(NEXT));
        draft["draft"] = true.into();
        bare["assets"] = json!([]);
        for build in [rolling(THEN), draft, bare] {
            assert_eq!(found_dev(json!([build, release("0.10.0")]), "0.9.0", THEN).unwrap().version, "0.10.0");
        }
    }

    #[test]
    fn the_newest_version_is_found_by_number_with_all_that_is_new() {
        let list = json!([release("0.9.0"), release("0.10.0"), release("0.8.0")]);
        let new = found(list.clone(), "0.8.0").unwrap();
        assert_eq!(new.version, "0.10.0");
        assert_eq!(new.notes, "## 0.10.0\n\n- News of 0.10.0\n\n## 0.9.0\n\n- News of 0.9.0");
        assert_eq!(found(list.clone(), "0.10.0"), None);
        assert_eq!(found(list, "1.0.0"), None);
        assert_eq!(found(json!([]), "0.1.0"), None);
    }

    #[test]
    fn a_release_without_the_app_or_not_out_yet_is_passed_over() {
        let (mut draft, mut early, mut bare, mut rolling) =
            (release("0.9.0"), release("0.8.0"), release("0.7.0"), release("0.6.0"));
        draft["draft"] = true.into();
        early["prerelease"] = true.into();
        bare["assets"] = json!([]);
        rolling["tag_name"] = "dev-rolling".into();
        let new = found(json!([draft, early, bare, rolling, release("0.5.0")]), "0.4.0").unwrap();
        assert_eq!((new.version.as_str(), new.notes.as_str()), ("0.5.0", "## 0.5.0\n\n- News of 0.5.0"));
    }

    #[test]
    fn a_file_that_cannot_be_checked_or_is_from_elsewhere_is_refused() {
        for (field, value) in [
            ("digest", Value::Null),
            ("digest", "sha256:abc".into()),
            ("digest", format!("md5:{}", "a".repeat(64)).into()),
            ("browser_download_url", "https://github.com/someone/else/releases/download/v0.9.0/x.exe".into()),
            ("size", 0.into()),
        ] {
            let (mut bad, mut build) = (release("0.9.0"), rolling(NEXT));
            bad["assets"][1][field] = value.clone();
            build["assets"][0][field] = value;
            for list in [json!([bad]), json!([build])] {
                assert!(newest(&list.to_string(), "0.8.0", THEN, Channel::Dev).is_err(), "{field}");
            }
        }
        assert!(newest("{}", "0.8.0", THEN, Channel::Stable).is_err());
    }

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("roundtable-update-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// What a download of `sent` comes to, where the list has `size` and the checksum of `promised`.
    fn downloaded(exe: &Path, sent: &'static [u8], size: u64, promised: &[u8]) -> (Result<()>, Vec<u32>) {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/app.exe", server.local_addr().unwrap());
        let serving = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let (mut asked, mut buffer) = (Vec::new(), [0; 1024]);
            while !asked.ends_with(b"\r\n\r\n") {
                let n = stream.read(&mut buffer).unwrap();
                assert!(n > 0, "the request ended early");
                asked.extend_from_slice(&buffer[..n]);
            }
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", sent.len()).unwrap();
            stream.write_all(sent).unwrap();
        });
        let sha256 = Sha256::digest(promised).iter().map(|byte| format!("{byte:02x}")).collect();
        let release = Release { version: "9.9.9".into(), notes: String::new(), url, size, sha256 };
        let mut percents = Vec::new();
        let done = fetch(&api::agent(ANSWER), &release, exe, |percent| percents.push(percent));
        serving.join().unwrap();
        (done, percents)
    }

    #[test]
    fn only_the_file_that_was_promised_is_kept() {
        let folder = folder("download");
        let (exe, new) = (folder.join("app.exe"), folder.join("app.exe.new"));
        for (sent, size, why) in
            [(&b"other"[..], 5, "checksum"), (b"hello", 4, "larger than it should"), (b"hello", 6, "broke off")]
        {
            let error = format!("{:#}", downloaded(&exe, sent, size, b"hello").0.unwrap_err());
            assert!(error.contains(why), "{error}");
            assert!(!new.exists());
        }
        let (done, percents) = downloaded(&exe, b"hello", 5, b"hello");
        done.unwrap();
        assert_eq!(fs::read(&new).unwrap(), b"hello");
        assert_eq!(percents.last(), Some(&100));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_download_goes_only_over_https() {
        let folder = folder("https");
        let url = "http://127.0.0.1:9/app.exe".into();
        let release = Release { version: "9.9.9".into(), notes: String::new(), url, size: 1, sha256: "a".repeat(64) };
        let error = format!("{:#}", download(&release, &folder.join("app.exe"), |_| ()).unwrap_err());
        assert!(error.contains("https"), "{error}");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_new_exe_takes_the_place_of_the_old_one() {
        let folder = folder("swap");
        let exe = folder.join("app.exe");
        fs::write(&exe, "one").unwrap();
        assert!(swap(&exe).is_err(), "nothing was downloaded");
        assert_eq!(fs::read_to_string(&exe).unwrap(), "one");
        fs::write(folder.join("app.exe.new"), "two").unwrap();
        // One that cannot be removed, as an exe that runs: here a folder.
        fs::create_dir_all(folder.join("app.exe.old")).unwrap();
        swap(&exe).unwrap();
        assert_eq!(fs::read_to_string(&exe).unwrap(), "two");
        assert_eq!(fs::read_to_string(folder.join("app.exe.old1")).unwrap(), "one");
        fs::write(folder.join("app.exe.older"), "mine").unwrap();
        assert!(!tidy(&exe), "one is held");
        fs::remove_dir_all(folder.join("app.exe.old")).unwrap();
        assert!(tidy(&exe));
        assert!(!folder.join("app.exe.old1").exists());
        assert!(folder.join("app.exe.older").exists() && exe.exists());
        fs::remove_dir_all(folder).unwrap();
    }

    /// It may be run as the one before could.
    #[cfg(unix)]
    #[test]
    fn the_new_exe_is_a_program() {
        use std::os::unix::fs::PermissionsExt;
        let folder = folder("mode");
        let exe = folder.join("app");
        fs::write(&exe, "one").unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(folder.join("app.new"), "two").unwrap();
        swap(&exe).unwrap();
        assert_eq!(fs::metadata(&exe).unwrap().permissions().mode() & 0o777, 0o755);
        fs::remove_dir_all(folder).unwrap();
    }

    /// The new exe cannot be moved while something else, such as a virus scanner, holds it.
    #[cfg(windows)]
    #[test]
    fn an_exe_that_cannot_be_replaced_stays() {
        let folder = folder("undo");
        let exe = folder.join("app.exe");
        fs::write(&exe, "one").unwrap();
        let open = held(&folder.join("app.exe.new")).unwrap();
        assert!(swap(&exe).is_err());
        assert_eq!(fs::read_to_string(&exe).unwrap(), "one");
        drop(open);
        fs::remove_dir_all(folder).unwrap();
    }
}
