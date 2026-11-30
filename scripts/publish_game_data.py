#!/usr/bin/env python3
"""Publish a verified resource revision and advance its independent channel.

Only used by the protected manual workflow. No app version/tag is changed.
"""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile


def run(*args):
    return subprocess.run(list(args), check=True, capture_output=True, text=True).stdout


def release(repository, tag):
    result = subprocess.run(["gh", "api", f"repos/{repository}/releases/tags/{tag}"],
                            capture_output=True, text=True)
    try:
        data = json.loads(result.stdout)
    except ValueError:
        raise ValueError("Cannot authenticate the release lookup result") from None
    if result.returncode:
        if str(data.get("status")) == "404":
            return None
        raise ValueError("Cannot query the resource release")
    return data


def publish(repository, channel, revision, directory, executable, commit):
    if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repository):
        raise ValueError("Invalid repository")
    if not re.fullmatch(r"game-data-[a-z0-9_-]+", channel):
        raise ValueError("Invalid independent resource channel")
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ValueError("An exact source commit is required")
    manifest = json.loads(run(executable, "verify-resources", str(directory)))
    if manifest["revision"] != int(revision) or int(revision) <= 0:
        raise ValueError("Reviewed revision differs from signed revision")
    files = [f["path"] for f in manifest["files"]]
    if any("/" in name or "\\" in name for name in files):
        raise ValueError("GitHub channel assets must use flat manifest paths")
    kinds = {f["kind"] for f in manifest["files"]}
    if not {"reader_profile", "notice"} <= kinds or not kinds & {"catalogue", "schema_set"}:
        raise ValueError("Publication requires reader capabilities, notices and usable data")
    active = release(repository, channel)
    if active:
        with tempfile.TemporaryDirectory(prefix="aetheris-resource-channel-") as previous:
            run("gh", "release", "download", channel, "--repo", repository,
                "--pattern", "resources.json", "--pattern", "resources.sig", "--dir", previous)
            old = json.loads(run(executable, "verify-resource-manifest", previous))
            if old["revision"] > manifest["revision"]:
                raise ValueError("Resource channel rollback rejected")
            if old["revision"] == manifest["revision"]:
                if Path(previous, "resources.json").read_bytes() != Path(directory, "resources.json").read_bytes():
                    raise ValueError("Resource revision reused with different content")
    version = f"{channel}-r{revision}"
    existing = release(repository, version)
    if existing and not existing["draft"]:
        # A published revision is immutable. Matching metadata permits recovery
        # of a failed channel update, never replacement of its public assets.
        with tempfile.TemporaryDirectory(prefix="aetheris-resource-revision-") as previous:
            run("gh", "release", "download", version, "--repo", repository,
                "--pattern", "resources.json", "--pattern", "resources.sig", "--dir", previous)
            run(executable, "verify-resource-manifest", previous)
            if Path(previous, "resources.json").read_bytes() != Path(directory, "resources.json").read_bytes():
                raise ValueError("Published resource revision is immutable")
    else:
        if not existing:
            run("gh", "release", "create", version, "--repo", repository, "--target", commit,
                "--draft", "--prerelease", "--latest=false", "--title", version,
                "--notes", f"Signed game-data revision {revision}; app release unchanged.")
        run("gh", "release", "upload", version, "--repo", repository, "--clobber",
            *[str(Path(directory, name)) for name in files + ["resources.json", "resources.sig"]])
        run("gh", "release", "edit", version, "--repo", repository, "--draft=false", "--latest=false")
    if not active:
        run("gh", "release", "create", channel, "--repo", repository, "--target", commit,
            "--draft", "--prerelease", "--latest=false", "--title", channel,
            "--notes", "Signed game-data channel; clients retain verified resources on failure.")
    # Publish payloads before metadata. An interrupted metadata update fails
    # signature/hash checks on clients and leaves their previous bundle active.
    run("gh", "release", "upload", channel, "--repo", repository, "--clobber",
        *[str(Path(directory, name)) for name in files])
    run("gh", "release", "upload", channel, "--repo", repository, "--clobber",
        str(Path(directory, "resources.json")), str(Path(directory, "resources.sig")))
    run("gh", "release", "edit", channel, "--repo", repository, "--draft=false", "--latest=false")


if __name__ == "__main__":
    try:
        publish(os.environ["GITHUB_REPOSITORY"], os.environ["RESOURCE_CHANNEL"],
                os.environ["RESOURCE_REVISION"], Path("bundle"),
                "target/release/aetheris-game-data", os.environ["GITHUB_SHA"])
    except (ValueError, OSError, KeyError, subprocess.CalledProcessError) as cause:
        raise SystemExit(str(cause))
