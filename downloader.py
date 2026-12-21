"""Download the official NVEncC x64 release into the user's local tools folder."""
import hashlib
import json
import os
from pathlib import Path, PurePosixPath, PureWindowsPath
import shutil
import tempfile
import urllib.request


API = "https://api.github.com/repos/rigaya/NVEnc/releases/latest"


def request(url):
    return urllib.request.Request(url, headers={"User-Agent": "VSR-Studio",
                                                "Accept": "application/vnd.github+json" if url == API else "*/*"})


def release():
    with urllib.request.urlopen(request(API), timeout=30) as response:
        data = json.load(response)
    assets = [a for a in data.get("assets", [])
              if a["name"].startswith("NVEncC_") and a["name"].endswith("_x64.7z")]
    if len(assets) != 1:
        raise RuntimeError("The latest official release has no unique NVEncC x64 archive.")
    asset = assets[0]
    url = asset["browser_download_url"]
    digest = asset.get("digest") or ""
    if not url.startswith("https://github.com/rigaya/NVEnc/releases/download/"):
        raise RuntimeError("Unexpected release download URL.")
    if not digest.startswith("sha256:") or len(digest) != 71:
        raise RuntimeError("GitHub did not provide a SHA-256 digest for this release.")
    return dict(name=asset["name"], url=url, digest=digest[7:],
                size=asset["size"], tag=data["tag_name"])


def tools_root():
    return Path(os.environ.get("LOCALAPPDATA", str(Path.home()))) / "VSR Studio" / "tools"


def install(asset, progress=lambda value: None, cancelled=lambda: False):
    import py7zr
    root = tools_root()
    root.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="nvencc-", dir=root) as temp:
        archive = Path(temp) / "release.7z"
        digest = hashlib.sha256()
        count = 0
        with urllib.request.urlopen(request(asset["url"]), timeout=45) as response, archive.open("wb") as out:
            while chunk := response.read(1024 * 1024):
                if cancelled():
                    raise RuntimeError("Download cancelled.")
                out.write(chunk)
                digest.update(chunk)
                count += len(chunk)
                progress(min(99, int(count * 100 / max(1, asset["size"]))))
        if count != asset["size"] or digest.hexdigest() != asset["digest"]:
            raise RuntimeError("Download size or SHA-256 checksum did not match GitHub's release metadata.")
        if cancelled():
            raise RuntimeError("Download cancelled.")
        unpack = Path(temp) / "unpacked"
        progress(-1)
        with py7zr.SevenZipFile(archive, mode="r") as z:
            for name in z.getnames():
                normalized = name.replace("\\", "/")
                if (PurePosixPath(normalized).is_absolute() or PureWindowsPath(name).drive
                        or ".." in PurePosixPath(normalized).parts):
                    raise RuntimeError("Unsafe archive path.")
            z.extractall(path=unpack)
        executables = list(unpack.rglob("NVEncC64.exe"))
        if len(executables) != 1:
            raise RuntimeError("Archive does not contain exactly one NVEncC64.exe.")
        if cancelled():
            raise RuntimeError("Installation cancelled.")
        # Keep the whole extracted tree, including the runtime DLLs.
        tag = "".join(c for c in asset["tag"] if c.isalnum() or c in ".-_")
        dest = root / ("NVEncC-" + (tag or "release"))
        if dest.exists():
            dest = root / ("NVEncC-" + (tag or "release") + "-" + os.urandom(4).hex())
        relative = executables[0].relative_to(unpack)
        shutil.move(str(unpack), str(dest))
        return str(dest / relative)
