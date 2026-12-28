"""Release a version: bump it, have GitLab CI test and build it, and publish CI's files on GitLab and GitHub.

    python scripts/release.py 0.5.0

Runs on Windows and Linux with git, cargo, glab (signed in to both GitLabs) and gh. Nothing is built here.
The version goes to `dev` as a commit. The tag, `main` and the releases follow only once CI has tested and built
that commit, so push nothing else to `dev` until then: a newer push cancels CI's work on it.

Run again with the same version after it stopped: it goes on from there and publishes only what is missing.
"""

import argparse
import datetime
import json
import os
import re
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

GITLAB = "gitlab.roste.org"
PROJECT = "claude/voice-roundtable"
GITHUB = "Darknetzz/voice-roundtable"
# Where CI runs: a mirror of `origin`.
CI = "gitlab.kriss.li"
CI_PROJECT = "projects/kriss%2Fvoice-roundtable"

# CI's job, the file it makes, and the end of its name in a release. The apps update themselves from the files with
# these names (src/update.rs, Update.kt): do not rename them.
BUILDS = [
    ("build:windows", "roundtable-dev-windows-x64.exe", "windows-x64.exe"),
    ("build:linux", "roundtable-dev-linux-x64", "linux-x64"),
    ("build:android", "roundtable-dev-android.apk", "android.apk"),
]
# What each kind of program begins with.
BEGINS = {"windows-x64.exe": b"MZ", "linux-x64": b"\x7fELF", "android.apk": b"PK"}

# src/update.rs and Update.kt leave this line out of the notes they show, by how it begins.
FOOT = (
    "Windows x64. Needs the models in `models/` and eSpeak NG on PATH: see the README's Build section. "
    "So does the Linux one (x64), which needs WebKitGTK 4.1 and Vulkan's loader as well."
)


def run(*command, **options):
    """Run a command and return what it printed. One that fails ends the script."""
    done = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, encoding="utf-8", **options)
    if done.returncode:
        sys.exit(f"Failed: {' '.join(map(str, command[:4]))} ...")
    return done.stdout.strip()


def attempt(*command):
    """What a command printed, or None if it failed."""
    done = subprocess.run(command, cwd=ROOT, capture_output=True, encoding="utf-8")
    return done.stdout.strip() if done.returncode == 0 else None


def answer(text):
    """JSON as an object, or None for no answer or one that is no JSON."""
    try:
        return json.loads(text) if text else None
    except ValueError:
        return None


def ask_ci(path):
    return answer(attempt("glab", "api", "--hostname", CI, f"{CI_PROJECT}/{path}"))


def read(path):
    return (ROOT / path).read_text(encoding="utf-8")


def write(path, text):
    (ROOT / path).write_text(text, encoding="utf-8", newline="\n")


# The changelog


def section(log, name):
    """Where the lines of a version, or of Unreleased, are in the changelog."""
    return re.search(rf"^## \[{re.escape(name)}\][^\n]*\n(.*?)(?=^## |^\[|\Z)", log, re.M | re.S)


def has_lines(found):
    return bool(found and re.search(r"^- ", found[1], re.M))


def released(log, version, date):
    """The changelog with what is under Unreleased put under a version."""
    found = section(log, "Unreleased")
    if not has_lines(found):
        sys.exit("Nothing under Unreleased in CHANGELOG.md")
    # Its sections (### Added, ### Fixed, ...) go along, but not one left empty.
    body = re.sub(r"^### [^\n]*\n\s*(?=^### |\Z)", "", found[1], flags=re.M).strip()
    log = f"{log[: found.start()]}## [Unreleased]\n\n## [{version}] - {date}\n\n{body}\n\n{log[found.end() :]}"
    links = (
        f"[Unreleased]: https://{GITLAB}/{PROJECT}/-/compare/v{version}...dev\n"
        f"[{version}]: https://{GITLAB}/{PROJECT}/-/releases/v{version}"
    )
    log, count = re.subn(r"^\[Unreleased\]: .*$", lambda _: links, log, flags=re.M)
    if count != 1:
        sys.exit("CHANGELOG.md has no [Unreleased] link at its end")
    return log


# The commit


def bump(version):
    """Put the version in the manifests and the changelog."""
    for path, pattern in [
        ("Cargo.toml", r'^(version = ")[^"]*'),
        ("tauri/Cargo.toml", r'^(version = ")[^"]*'),
        ("tauri/tauri.conf.json", r'("version": ")[^"]*'),
    ]:
        # The first one in each file is its package's.
        text, count = re.subn(pattern, rf"\g<1>{version}", read(path), count=1, flags=re.M)
        if not count:
            sys.exit(f"{path} has no version")
        write(path, text)
    write("CHANGELOG.md", released(read("CHANGELOG.md"), version, datetime.date.today().isoformat()))
    # CI builds with --locked. This changes the versions of the app's own packages alone.
    run("cargo", "update", "--workspace")


def version_at(commit):
    return re.search(r'^version = "([^"]*)"', run("git", "show", f"{commit}:Cargo.toml"), re.M)[1]


def built(commit):
    """Whether CI has tested and built a commit already."""
    jobs = jobs_of(commit)
    return bool(jobs) and all(job["status"] == "success" for job in jobs.values())


def commit_of(version):
    """The commit to release, made and pushed if there is none yet."""
    tag = f"v{version}"
    if run("git", "ls-remote", "origin", f"refs/tags/{tag}"):
        run("git", "fetch", "--quiet", "origin", f"refs/tags/{tag}:refs/tags/{tag}")
        return run("git", "rev-parse", f"{tag}^{{commit}}")

    if run("git", "status", "--porcelain"):
        sys.exit("The working tree has changes: commit or stash them first")
    if run("git", "branch", "--show-current") != "dev":
        sys.exit("Release from the dev branch")
    run("git", "fetch", "--quiet", "origin", "dev")
    head = run("git", "rev-parse", "HEAD")
    remote = run("git", "rev-parse", "origin/dev")

    if version_at(head) != version:
        if head != remote:
            sys.exit("dev is not what origin has: pull or push first")
        bump(version)
        run("git", "add", "Cargo.toml", "Cargo.lock", "tauri/Cargo.toml", "tauri/tauri.conf.json", "CHANGELOG.md")
        run("git", "commit", "--quiet", "-m", version, "-m", "Co-Authored-By: Claude Code <noreply@anthropic.com>")
        head = run("git", "rev-parse", "HEAD")
        run("git", "push", "--quiet", "origin", "dev")
        return head

    # Bumped before, and stopped since.
    if head != remote:
        if run("git", "merge-base", head, remote) != remote:
            sys.exit("dev is not what origin has: pull first")
        run("git", "push", "--quiet", "origin", "dev")
    bumped = run("git", "log", "-1", "--format=%H", f"--grep=^{re.escape(version)}$", "HEAD")
    if not bumped or bumped == head or built(bumped):
        return bumped or head
    # What came after it, such as a fix of what failed, is released too, so the notes must have it.
    if has_lines(section(read("CHANGELOG.md"), "Unreleased")):
        sys.exit(f"dev has moved on since {version}: move what is under Unreleased in CHANGELOG.md to {version}, and push")
    return head


# CI


def jobs_of(commit):
    """CI's tests and builds of a commit by name, or None while there is no answer or no pipeline."""
    pipelines = ask_ci(f"pipelines?sha={commit}&ref=dev")
    jobs = ask_ci(f"pipelines/{pipelines[0]['id']}/jobs?per_page=100") if pipelines else None
    return {job["name"]: job for job in jobs if job["stage"] in ("test", "build")} if jobs else None


def wait_for_ci(commit):
    """CI's jobs, once all have passed."""
    deadline = time.monotonic() + 5 * 3600
    said = None
    while True:
        # An answer that fails is asked for again.
        jobs = jobs_of(commit)
        if jobs:
            for job in jobs.values():
                if job["status"] in ("failed", "canceled", "skipped"):
                    sys.exit(
                        f"{job['name']} is {job['status']}: {job['web_url']}\n"
                        "Nothing is tagged or published by this run. Run the job again or push a fix, then this script"
                    )
            left = [name for name, job in jobs.items() if job["status"] != "success"]
            missing = [name for name, _, _ in BUILDS if name not in jobs]
            if missing:
                sys.exit(f"CI has no job {', '.join(missing)}: see .gitlab-ci.yml")
            if not left:
                return jobs
            now = f"CI: waiting for {', '.join(sorted(left))}"
        else:
            now = f"CI: no pipeline of {commit[:7]} yet"
        if now != said:
            print(now, flush=True)
            said = now
        if time.monotonic() > deadline:
            sys.exit("CI is not done after five hours: run this again later")
        time.sleep(30)


def download(jobs, version, folder):
    """CI's files under the names they have in a release."""
    files = []
    for name, file, ending in BUILDS:
        path = Path(folder) / f"roundtable-{version}-{ending}"
        where = f"{CI_PROJECT}/jobs/{jobs[name]['id']}/artifacts/dist/{file}"
        with path.open("wb") as out:
            done = subprocess.run(["glab", "api", "--hostname", CI, where], stdout=out)
        if done.returncode:
            sys.exit(f"{file} could not be downloaded. CI keeps it for 3 days: after that, run {name} again")
        with path.open("rb") as begun:
            if not begun.read(4).startswith(BEGINS[ending]):
                sys.exit(f"{path} is not the program it should be")
        print(f"{path.name}: {path.stat().st_size:,} bytes")
        files.append(path)
    return files


# The key of the Android app


def pieces(data):
    """The parts of a sequence in an APK's signature, each with its length before it."""
    at = 0
    while at < len(data):
        (size,) = struct.unpack_from("<I", data, at)
        yield data[at + 4 : at + 4 + size]
        at += 4 + size


def signers(apk):
    """The certificates an APK is signed with (its v2 or v3 signature), empty if it has none.

    https://source.android.com/docs/security/features/apksigning/v2
    """
    data = Path(apk).read_bytes()
    end = data.rfind(b"PK\x05\x06")
    if end < 0:
        return set()
    (directory,) = struct.unpack_from("<I", data, end + 16)
    if data[directory - 16 : directory] != b"APK Sig Block 42":
        return set()
    (size,) = struct.unpack_from("<Q", data, directory - 24)
    at, stop = directory - size, directory - 24
    found = set()
    while at < stop:
        length, kind = struct.unpack_from("<QI", data, at)
        if kind in (0x7109871A, 0xF05368C0):
            for signer in pieces(next(pieces(data[at + 12 : at + 8 + length]))):
                # Of what is signed: the digests, then the certificates, of which the first is the signer's.
                signed = pieces(next(pieces(signer)))
                next(signed)
                found.add(next(pieces(next(signed))))
        at += 8 + length
    return found


def check_key(apk, folder):
    """Android refuses an update signed with another key than the app that is installed."""
    now = signers(apk)
    if not now:
        sys.exit("The Android app is not signed: see the ANDROID_ variables in .gitlab-ci.yml")
    listed = json.loads(run("gh", "api", f"repos/{GITHUB}/releases?per_page=100"))
    for release in listed:
        names = [asset["name"] for asset in release["assets"] if asset["name"].endswith("-android.apk")]
        if release["draft"] or release["prerelease"] or not names:
            continue
        before = Path(folder) / "before"
        run("gh", "release", "download", release["tag_name"], "-R", GITHUB, "-p", names[0], "-D", str(before), "--clobber")
        if signers(before / names[0]) != now:
            sys.exit(f"The Android app is signed with another key than {release['name']}: phones could not update to it")
        print(f"The Android app has the key of {release['name']}")
        return
    print("No release with an Android app to compare the key with")


# The releases


def tag_it(version, commit):
    """Put the tag on origin and move `main` up to it."""
    tag = f"v{version}"
    if run("git", "ls-remote", "origin", f"refs/tags/{tag}"):
        return
    here = attempt("git", "rev-parse", "--verify", "--quiet", f"refs/tags/{tag}^{{commit}}")
    if here and here != commit:
        sys.exit(f"{tag} is here at {here[:7]}, not {commit[:7]}, and not on origin: delete it with git tag -d {tag}")
    if not here:
        run("git", "tag", "-a", tag, "-m", version, commit)
    run("git", "push", "--quiet", "--atomic", "origin", f"{commit}:refs/heads/main", f"refs/tags/{tag}")


def on_gitlab(tag):
    """The names of the files in GitLab's release, or None without one."""
    where = f"projects/{PROJECT.replace('/', '%2F')}/releases"
    listed = json.loads(run("glab", "api", "--hostname", GITLAB, f"{where}?per_page=100"))
    release = next((each for each in listed if each["tag_name"] == tag), None)
    return release and {link["name"] for link in release["assets"]["links"]}


def on_github(tag):
    """The names of the files in GitHub's release, or None without one."""
    listed = json.loads(run("gh", "api", f"repos/{GITHUB}/releases?per_page=100"))
    release = next((each for each in listed if each["tag_name"] == tag and not each["draft"]), None)
    return release and {asset["name"] for asset in release["assets"]}


def wait_for_mirror(tag):
    """GitHub gets the tag from GitLab's mirror, asked once to hurry."""
    where = f"projects/{PROJECT.replace('/', '%2F')}/remote_mirrors"
    for mirror in json.loads(run("glab", "api", "--hostname", GITLAB, where)):
        if "github.com" in mirror["url"]:
            attempt("glab", "api", "--hostname", GITLAB, "-X", "POST", f"{where}/{mirror['id']}/sync")
    deadline = time.monotonic() + 15 * 60
    while attempt("gh", "api", f"repos/{GITHUB}/git/ref/tags/{tag}") is None:
        if time.monotonic() > deadline:
            sys.exit(f"{tag} has not reached GitHub after 15 minutes: run this again later")
        time.sleep(20)


def publish(version, files, notes):
    """Make the two releases, or add the files that one of them lacks."""
    tag = f"v{version}"
    gitlab = {**os.environ, "GITLAB_HOST": GITLAB}
    there = on_gitlab(tag)
    if there is None:
        run("glab", "release", "create", tag, "-R", PROJECT, "--name", version, "-F", str(notes), *map(str, files), env=gitlab)
    elif missing := [str(file) for file in files if file.name not in there]:
        run("glab", "release", "upload", tag, "-R", PROJECT, *missing, env=gitlab)
    print(f"https://{GITLAB}/{PROJECT}/-/releases/{tag}")

    there = on_github(tag)
    if there is None:
        wait_for_mirror(tag)
        run("gh", "release", "create", tag, "-R", GITHUB, "--verify-tag", "--title", version, "-F", str(notes), *map(str, files))
    elif missing := [str(file) for file in files if file.name not in there]:
        run("gh", "release", "upload", tag, "-R", GITHUB, *missing)
    print(f"https://github.com/{GITHUB}/releases/tag/{tag}")


def main():
    parser = argparse.ArgumentParser(description="Release a version, with the files GitLab CI builds of it.")
    parser.add_argument("version", help="such as 0.5.0")
    version = parser.parse_args().version
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        parser.error("a version is three numbers, such as 0.5.0")

    # Before anything is changed: whether each host answers, signed in.
    for command in (
        ("glab", "api", "--hostname", GITLAB, "user"),
        ("glab", "api", "--hostname", CI, "user"),
        ("gh", "api", "user"),
    ):
        run(*command)

    commit = commit_of(version)
    found = section(run("git", "show", f"{commit}:CHANGELOG.md"), version)
    if not has_lines(found):
        sys.exit(f"CHANGELOG.md has nothing for {version}")
    print(f"{version} is {commit[:7]}")

    names = {f"roundtable-{version}-{ending}" for _, _, ending in BUILDS}
    if all(names <= (there or set()) for there in (on_gitlab(f"v{version}"), on_github(f"v{version}"))):
        print("Both releases have all files already")
        return

    jobs = wait_for_ci(commit)
    with tempfile.TemporaryDirectory(prefix="roundtable-") as folder:
        files = download(jobs, version, folder)
        check_key(files[-1], folder)
        notes = Path(folder) / "notes.md"
        notes.write_text(f"{found[1].strip()}\n\n{FOOT}\n", encoding="utf-8", newline="\n")
        tag_it(version, commit)
        publish(version, files, notes)


if __name__ == "__main__":
    main()
