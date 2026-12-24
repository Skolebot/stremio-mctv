"""Fetches the newest optimized libmpv for Windows and pins mpv.lock.json to it.

The provider deletes its older releases, so the version pinned in the
repository stops being downloadable after some weeks. The workflow keeps what
this script leaves in mpv-sdk/, and so later builds use the same version.

The archive is checked against the SHA-256 that GitHub's API gives for it.
"""
import hashlib, json, os, pathlib, re, shutil, subprocess, urllib.request

REPO = "shinchiro/mpv-winbuild-cmake"
ARTIFACT = "windows-x86_64-v3-dynamic"
root = pathlib.Path(__file__).resolve().parent.parent
sdk = root / "mpv-sdk"
lock_path = root / "mpv.lock.json"


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def get(url, api=False):
    headers = {"User-Agent": "stremio-mctv-build"}
    if api and os.environ.get("GITHUB_TOKEN"):
        headers["Authorization"] = "Bearer " + os.environ["GITHUB_TOKEN"]
    return urllib.request.urlopen(urllib.request.Request(url, headers=headers), timeout=300).read()


kept = sdk / "mpv.lock.json"
if kept.is_file():
    shutil.copyfile(kept, lock_path)
    print("using the kept mpv:", json.loads(kept.read_text())["mpv"]["version"])
    raise SystemExit

name = re.compile(r"mpv-dev-x86_64-v3-(\d{8})-git-([0-9a-f]+)\.7z")
releases = json.loads(get(f"https://api.github.com/repos/{REPO}/releases?per_page=30", api=True))
release, asset, match = next(
    (release, asset, match)
    for release in releases
    for asset in release["assets"]
    if (match := name.fullmatch(asset["name"]))
)
print("newest mpv:", asset["name"])
algorithm, _, digest = (asset.get("digest") or "").partition(":")
if algorithm != "sha256":
    raise SystemExit("GitHub gives no SHA-256 for " + asset["name"])

shutil.rmtree(sdk, ignore_errors=True)
sdk.mkdir()
archive = sdk / asset["name"]
archive.write_bytes(get(asset["browser_download_url"]))
if sha256(archive) != digest:
    raise SystemExit("the downloaded mpv isn't the one GitHub describes")

unpacked = sdk / "unpacked"
subprocess.run(["7z", "x", "-y", f"-o{unpacked}", str(archive)], check=True, stdout=subprocess.DEVNULL)
header = (unpacked / "include/mpv/client.h").read_text(encoding="utf-8")
major, minor = map(int, re.search(r"MPV_CLIENT_API_VERSION MPV_MAKE_VERSION\((\d+), (\d+)\)", header).groups())
print(f"client API {major}.{minor}")
if major != 2 or minor < 5:
    raise SystemExit("this mpv's client API doesn't fit the app")

lock = json.loads(lock_path.read_text(encoding="utf-8"))
part = lock["artifacts"][ARTIFACT]
for key, source in (("runtimeLibrary", "libmpv-2.dll"), ("importLibrary", "libmpv.dll.a")):
    target = sdk / part[key]["file"]
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(unpacked / source, target)
    part[key]["sha256"] = sha256(target)
part.pop("sdkManifest", None)
part.pop("sourceNotice", None)
lock["release"] = match[1]
lock["mpv"]["version"] = f"git-{match[2]}"
lock["mpv"]["revision"] = match[2]
lock["distribution"].update(
    release=release["tag_name"], asset=asset["name"], url=asset["browser_download_url"], sha256=digest
)
lock.pop("headers", None)
lock["verifiedAt"] = f"{match[1][:4]}-{match[1][4:6]}-{match[1][6:]}"
text = json.dumps(lock, indent=2) + "\n"
lock_path.write_text(text, encoding="utf-8")
kept.write_text(text, encoding="utf-8")
shutil.rmtree(unpacked)
archive.unlink()
