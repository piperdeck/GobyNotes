"""Downloads Qt for Windows from download.qt.io, checks each archive's SHA-1, and unpacks it.

    python -I get-qt.py <version> <arch> <host> <out> [module ...]
    python -I get-qt.py 6.12.1 win64_msvc2022_64 windows_x86 C:\\Qt\\6.12.1\\msvc2022_64 qtimageformats

Our own because aqtinstall 3.3.0 can't find x64 packages since Qt moved them into
per-compiler folders (qt6_6121/qt6_6121_msvc2022_64/); ARM64 is still in the old one.
Unpacks with Windows' tar (libarchive reads 7z).
"""
import hashlib
import os
import subprocess
import sys
import tempfile
import urllib.error
import urllib.request
import xml.etree.ElementTree as ET

BASE = "https://download.qt.io/online/qtsdkrepository"


def get(url):
    with urllib.request.urlopen(url, timeout=300) as response:
        return response.read()


def package_list(host, version, arch):
    tag = "qt6_" + version.replace(".", "")
    for folder in (f"{tag}_{arch.removeprefix('win64_')}", tag):
        url = f"{BASE}/{host}/desktop/{tag}/{folder}/"
        try:
            return url, ET.fromstring(get(url + "Updates.xml"))
        except urllib.error.HTTPError as error:
            if error.code != 404:
                raise
    sys.exit(f"Qt {version} for {arch} isn't on {host}")


def main():
    version, arch, host, out, *modules = sys.argv[1:]
    url, updates = package_list(host, version, arch)
    packages = {p.findtext("Name"): p for p in updates.findall("PackageUpdate")}
    tag = version.replace(".", "")
    names = [f"qt.qt6.{tag}.{arch}"] + [f"qt.qt6.{tag}.addons.{m}.{arch}" for m in modules]
    os.makedirs(out, exist_ok=True)
    for name in names:
        if name not in packages:
            sys.exit(f"No package {name} at {url}")
        package = packages[name]
        for archive in package.findtext("DownloadableArchives").split(", "):
            file_url = f"{url}{name}/{package.findtext('Version')}{archive}"
            expected = get(file_url + ".sha1").decode().split()[0]
            data = get(file_url)
            if hashlib.sha1(data).hexdigest() != expected:
                sys.exit(f"{archive}: checksum doesn't match")
            with tempfile.TemporaryDirectory() as folder:
                path = os.path.join(folder, archive)
                with open(path, "wb") as file:
                    file.write(data)
                subprocess.run(["tar", "-xf", path, "-C", out], check=True)
            print(f"{archive}: {len(data) // 1_000_000} MB")
    # Qt's tools look for their own folder relative to themselves.
    with open(os.path.join(out, "bin", "qt.conf"), "w") as file:
        file.write("[Paths]\nPrefix=..\n")


main()
