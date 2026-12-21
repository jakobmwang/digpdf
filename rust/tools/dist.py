"""digpdf built for release: the program for each platform with the pdfium it reads with, as an archive to download
and as a Python wheel, in rust/target/dist/.

    python3 rust/tools/dist.py VERSION [PLATFORM ...]
    python3 rust/tools/dist.py pdfium                  only fetch pdfium for this machine, for a build with cargo

The platforms are PLATFORMS' keys (all by default). The program is built with cargo-zigbuild (zig as the linker, so
every platform is built on this Linux machine: Linux against glibc 2.17 and against musl (Alpine), macOS 13 and
Windows), in the dist profile
(no debug information, the build machine's paths and the names of digpdf's own source files left out: remaps), and linked against pdfium-binaries' package of PDFIUM
for the platform - the version PDFIUM pins - downloaded once into rust/target/pdfium/, where
a plain `cargo build` on this machine finds its own (rust/build.rs).

An archive holds a folder digpdf-VERSION-PLATFORM with the program, pdfium beside it, README.md, LICENSE-MIT,
LICENSE-APACHE and THIRD-PARTY-NOTICES.txt (README.md and the licences are the repository's, at its root). A wheel
(py3-none-TAG: no Python code is compiled) holds the package rust/python/digpdf with the program and pdfium in
digpdf/bin/, the licences in its .dist-info, and installs the command `digpdf` (digpdf:main).

The platform wasm is digpdf in WebAssembly (src/web.rs), for a browser, a Web Worker or Node: digpdf.wasm, pdfium-
binaries' WebAssembly build of pdfium (pdfium.wasm and its glue pdfium.js) and the module that runs them
(rust/web/digpdf.mjs) and the command digpdf as the program is (rust/web/cli.mjs, `npx digpdf`), with README.md, LICENSE-MIT, LICENSE-APACHE and THIRD-PARTY-NOTICES.txt; as an archive, and in place of a
wheel as the npm package digpdf-VERSION.tgz (package/, with its package.json), for `npm publish`.

VERSION is the version the program says it is: rust/Cargo.toml's, which every document it writes names in
<meta name="generator">. A VERSION that is not it is refused."""
import base64, hashlib, io, json, os, pathlib, subprocess, sys, tarfile, time, tomllib, urllib.error, urllib.request, zipfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
RUST = ROOT / "rust"
DIST = RUST / "target" / "dist"
PDFIUM = "chromium/7999"
# name: (Rust target as cargo-zigbuild takes it, pdfium-binaries package, wheel platform tags, archive)
PLATFORMS = {
    "linux-x64": ("x86_64-unknown-linux-gnu.2.17", "linux-x64", ["manylinux_2_17_x86_64", "manylinux2014_x86_64"], "tar.gz"),
    "linux-arm64": ("aarch64-unknown-linux-gnu.2.17", "linux-arm64", ["manylinux_2_17_aarch64", "manylinux2014_aarch64"], "tar.gz"),
    "linux-musl-x64": ("x86_64-unknown-linux-musl", "linux-musl-x64", ["musllinux_1_2_x86_64"], "tar.gz"),
    "linux-musl-arm64": ("aarch64-unknown-linux-musl", "linux-musl-arm64", ["musllinux_1_2_aarch64"], "tar.gz"),
    "mac-x64": ("x86_64-apple-darwin", "mac-x64", ["macosx_13_0_x86_64"], "tar.gz"),
    "mac-arm64": ("aarch64-apple-darwin", "mac-arm64", ["macosx_13_0_arm64"], "tar.gz"),
    "win-x64": ("x86_64-pc-windows-gnu", "win-x64", ["win_amd64"], "zip"),
    "win-arm64": ("aarch64-pc-windows-gnullvm", "win-arm64", ["win_arm64"], "zip"),
    "wasm": ("wasm32-unknown-unknown", "wasm", [], "tar.gz"),
}
LIBRARY = {"linux": "libpdfium.so", "mac": "libpdfium.dylib", "win": "pdfium.dll"}
SUMMARY = "PDF to HTML for AI agents and ingestion pipelines"


def pdfium_package(name):
    """pdfium-binaries' package for the platform, unpacked in rust/target/pdfium/ (downloaded once, through GitHub's
    API, which serves release files where the download address is slow)."""
    where = RUST / "target" / "pdfium" / PDFIUM.replace("/", "-") / name
    if (where / "VERSION").exists():
        return where
    api = "https://api.github.com/repos/bblanchon/pdfium-binaries/releases/tags/" + PDFIUM.replace("/", "%2F")
    release = json.loads(fetched(api, {}))
    asset = next(a for a in release["assets"] if a["name"] == "pdfium-%s.tgz" % name)
    data = fetched(asset["url"], {"Accept": "application/octet-stream"})
    where.mkdir(parents=True, exist_ok=True)
    tarfile.open(fileobj=io.BytesIO(data)).extractall(where, filter="data")
    return where


def fetched(url, headers, tries=5):
    """The bytes at url, asked again a few times where GitHub is busy (502, 503, 504)."""
    for k in range(tries):
        try:
            return urllib.request.urlopen(urllib.request.Request(url, headers=dict(headers, **{"User-Agent": "digpdf-dist"}))).read()
        except urllib.error.HTTPError as e:
            if e.code not in (502, 503, 504) or k == tries - 1:
                raise
            time.sleep(10 * (k + 1))


def zig_path():
    """cargo-zigbuild and the zig it runs, as uv installs them (uv tool install cargo-zigbuild --with ziglang)."""
    tool = pathlib.Path.home() / ".local" / "share" / "uv" / "tools" / "cargo-zigbuild" / "bin"
    return os.pathsep.join([str(tool), str(pathlib.Path.home() / ".cargo" / "bin"), os.environ.get("PATH", "")])


def remaps():
    """The paths the program is built from, as it names them where it names any (a panic's place): each of digpdf's own
    source files by a number of its own, digpdf/N - the program names no file that is not published -, the crates as
    »cargo«. Not the crates' roots (lib.rs, main.rs), which rustc finds the modules beside by the name it is given;
    each file a name of its own, as rustc tells files by their names."""
    roots = {RUST / "src" / "lib.rs", RUST / "src" / "main.rs"}
    own = sorted(f for f in (RUST / "src").glob("*.rs") if f not in roots)
    # cargo names the package's own files relative to it (src/tables.rs), and both ways are mapped
    return " ".join(["--remap-path-prefix=%s=digpdf" % RUST, "--remap-path-prefix=%s=cargo" % (pathlib.Path.home() / ".cargo")]
                    + ["--remap-path-prefix=%s=digpdf/%d" % (x, k) for k, f in enumerate(own, 1) for x in (f, f.relative_to(RUST))])


def build(platform):
    """The program built for platform: its path."""
    target, package, _, _ = PLATFORMS[platform]
    pdfium = pdfium_package(package)
    env = dict(os.environ, PATH=zig_path(), DIGPDF_PDFIUM_DIR=str(pdfium), CARGO_TARGET_DIR=str(RUST / "target" / "dist-build"),
               MACOSX_DEPLOYMENT_TARGET="13.0",
               RUSTFLAGS=remaps()
               # musl links its C library statically by default, and a static program cannot load pdfium
               + (" -C target-feature=-crt-static" if "musl" in target else ""))
    subprocess.run(["cargo-zigbuild", "zigbuild", "--profile", "dist", "--target", target, "--bin", "digpdf"], cwd=RUST, env=env, check=True)
    exe = "digpdf.exe" if platform.startswith("win") else "digpdf"
    return RUST / "target" / "dist-build" / target.split(".")[0] / "dist" / exe, pdfium


def build_wasm():
    """digpdf built for WebAssembly (src/web.rs; how it is linked, rust/build.rs): its path, and pdfium's package."""
    target, package, _, _ = PLATFORMS["wasm"]
    pdfium = pdfium_package(package)
    env = dict(os.environ, DIGPDF_PDFIUM_DIR=str(pdfium), CARGO_TARGET_DIR=str(RUST / "target" / "dist-build"),
               # RUSTFLAGS stands in for .cargo/config.toml's, so it says what that says: getrandom's custom backend
               RUSTFLAGS=remaps() + " --cfg getrandom_backend=\"custom\"")
    subprocess.run(["cargo", "rustc", "--profile", "dist", "--lib", "--target", target, "--crate-type", "cdylib"], cwd=RUST, env=env, check=True)
    return RUST / "target" / "dist-build" / target / "dist" / "digpdf.wasm", pdfium


def package_json(version):
    """The npm package's package.json."""
    return json.dumps({
        "name": "digpdf",
        "version": version,
        "description": SUMMARY,
        "type": "module",
        "main": "./digpdf.mjs",
        "exports": {".": "./digpdf.mjs"},
        "bin": {"digpdf": "cli.mjs"},
        "files": ["digpdf.mjs", "cli.mjs", "digpdf.wasm", "pdfium.wasm", "pdfium.js", "README.md", "LICENSE-MIT", "LICENSE-APACHE",
                  "THIRD-PARTY-NOTICES.txt"],
        "license": "MIT OR Apache-2.0",
        "homepage": "https://digpdf.com",
        "repository": {"type": "git", "url": "git+https://github.com/jakobmwang/digpdf.git"},
        "keywords": ["pdf", "html", "parser", "llm", "agent", "rag", "webassembly"],
        "engines": {"node": ">=20"},
    }, indent=2).encode("utf-8") + b"\n"


def npm_package(version, files):
    """The npm package as `npm pack` makes one: the files in package/, gzipped."""
    path = DIST / ("digpdf-%s.tgz" % version)
    with tarfile.open(path, "w:gz") as t:
        for name, (data, x) in sorted(files.items()):
            info = tarfile.TarInfo("package/" + name)
            info.size, info.mode, info.mtime = len(data), 0o755 if x else 0o644, 1767225600
            t.addfile(info, io.BytesIO(data))
    return path


def library_of(platform, pdfium):
    lib = LIBRARY[platform.split("-")[0]]
    return next(p for p in [pdfium / "lib" / lib, pdfium / "bin" / lib] if p.exists())


def notices(platform, pdfium):
    """THIRD-PARTY-NOTICES.txt: pdfium's licence and those of what it holds, and each Rust crate in the program with
    its licence as the crate ships it."""
    target = PLATFORMS[platform][0].split(".")[0]
    meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--filter-platform", target],
                                     cwd=RUST, env=dict(os.environ, PATH=zig_path()), capture_output=True, check=True).stdout)
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    packages = {p["id"]: p for p in meta["packages"]}
    root = meta["resolve"]["root"]
    # the crates the program is built of: normal dependencies, followed from digpdf
    seen, todo = set(), [root]
    while todo:
        i = todo.pop()
        for d in nodes[i]["deps"]:
            if any(k["kind"] is None for k in d["dep_kinds"]) and d["pkg"] not in seen:
                seen.add(d["pkg"])
                todo.append(d["pkg"])
    out = ["digpdf includes the following third-party software, each under its own licence.", ""]
    out += ["=" * 79, "PDFium %s (pdfium-binaries, %s)" % (PDFIUM, PLATFORMS[platform][1]), "=" * 79, ""]
    for f in [pdfium / "LICENSE"] + sorted((pdfium / "licenses").iterdir()):
        out += ["-" * 79, f.name, "-" * 79, f.read_text(encoding="utf-8", errors="replace"), ""]
    for i in sorted(seen, key=lambda i: packages[i]["name"]):
        p = packages[i]
        folder = pathlib.Path(p["manifest_path"]).parent
        texts = sorted(f for f in folder.iterdir() if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT")))
        out += ["=" * 79, "%s %s - %s" % (p["name"], p["version"], p.get("license") or "see below"), "=" * 79, ""]
        for f in texts:
            out += ["-" * 79, f.name, "-" * 79, f.read_text(encoding="utf-8", errors="replace"), ""]
    return "\n".join(out)


def repo_texts():
    """The repository's README.md and its two licences, which every package carries: {name: (bytes, executable)}."""
    return {name: ((ROOT / name).read_bytes(), False) for name in ("README.md", "LICENSE-MIT", "LICENSE-APACHE")}


def contents(platform, version):
    """What a release of platform holds: {name: (bytes, executable)} - the program, pdfium, and the texts."""
    if platform == "wasm":
        program, pdfium = build_wasm()
        return {
            "digpdf.mjs": ((RUST / "web" / "digpdf.mjs").read_bytes(), False),
            "cli.mjs": ((RUST / "web" / "cli.mjs").read_bytes(), True),
            "digpdf.wasm": (program.read_bytes(), False),
            "pdfium.wasm": ((pdfium / "lib" / "pdfium.wasm").read_bytes(), False),
            "pdfium.js": ((pdfium / "lib" / "pdfium.js").read_bytes(), False),
            **repo_texts(),
            "THIRD-PARTY-NOTICES.txt": (notices(platform, pdfium).encode("utf-8"), False),
            "package.json": (package_json(version), False),
        }
    program, pdfium = build(platform)
    lib = library_of(platform, pdfium)
    return {
        program.name: (program.read_bytes(), True),
        lib.name: (lib.read_bytes(), not platform.startswith("win")),
        **repo_texts(),
        "THIRD-PARTY-NOTICES.txt": (notices(platform, pdfium).encode("utf-8"), False),
    }


def archive(platform, version, files):
    folder = "digpdf-%s-%s" % (version, platform)
    kind = PLATFORMS[platform][3]
    path = DIST / ("%s.%s" % (folder, kind))
    if kind == "zip":
        with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
            for name, (data, x) in files.items():
                info = zipfile.ZipInfo("%s/%s" % (folder, name), date_time=(2026, 1, 1, 0, 0, 0))
                info.external_attr = (0o100755 if x else 0o100644) << 16  # a regular file: pip makes it executable only so
                info.compress_type = zipfile.ZIP_DEFLATED
                z.writestr(info, data)
    else:
        with tarfile.open(path, "w:gz") as t:
            for name, (data, x) in files.items():
                info = tarfile.TarInfo("%s/%s" % (folder, name))
                info.size, info.mode, info.mtime = len(data), 0o755 if x else 0o644, 1767225600
                t.addfile(info, io.BytesIO(data))
    return path


def wheel(platform, version, files):
    """The wheel: digpdf/ (the package, the program and pdfium in digpdf/bin/, the texts), and its .dist-info, which
    holds the licences."""
    tags = PLATFORMS[platform][2]
    name = "digpdf-%s-py3-none-%s.whl" % (version, ".".join(tags))
    info = "digpdf-%s.dist-info" % version
    readme = (ROOT / "README.md").read_text(encoding="utf-8")
    entries = {}
    for f in sorted((RUST / "python" / "digpdf").glob("*.py")):
        entries["digpdf/" + f.name] = (f.read_bytes(), False)
    for n, (data, x) in files.items():
        if n.startswith("LICENSE-"):
            entries[info + "/" + n] = (data, x)
        else:
            entries[("digpdf/bin/" if n.startswith(("digpdf", "libpdfium", "pdfium")) else "digpdf/") + n] = (data, x)
    entries[info + "/METADATA"] = (("Metadata-Version: 2.1\nName: digpdf\nVersion: %s\nSummary: %s\nHome-page: https://digpdf.com\n"
                                    "License: MIT OR Apache-2.0\nProject-URL: Source, https://github.com/jakobmwang/digpdf\n"
                                    "Requires-Python: >=3.8\n"
                                    "Description-Content-Type: text/markdown\n\n%s" % (version, SUMMARY, readme)).encode("utf-8"), False)
    entries[info + "/WHEEL"] = (("Wheel-Version: 1.0\nGenerator: digpdf dist.py\nRoot-Is-Purelib: false\n"
                                 + "".join("Tag: py3-none-%s\n" % t for t in tags)).encode(), False)
    entries[info + "/entry_points.txt"] = (b"[console_scripts]\ndigpdf = digpdf:main\n", False)
    record = []
    for n, (data, _) in entries.items():
        digest = base64.urlsafe_b64encode(hashlib.sha256(data).digest()).rstrip(b"=").decode()
        record.append("%s,sha256=%s,%d" % (n, digest, len(data)))
    record.append(info + "/RECORD,,")
    entries[info + "/RECORD"] = (("\n".join(record) + "\n").encode(), False)
    path = DIST / name
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        for n, (data, x) in entries.items():
            zi = zipfile.ZipInfo(n, date_time=(2026, 1, 1, 0, 0, 0))
            zi.external_attr = (0o100755 if x else 0o100644) << 16  # a regular file: pip makes it executable only so
            zi.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(zi, data)
    return path


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    if sys.argv[1:] == ["pdfium"]:
        machine = {"x86_64": "x64", "aarch64": "arm64"}[os.uname().machine]
        print(pdfium_package("linux-" + machine).relative_to(ROOT))
        return
    version, wanted = sys.argv[1], sys.argv[2:] or list(PLATFORMS)
    own = tomllib.loads((RUST / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
    if version != own:
        sys.exit("the version is %s, and the program says it is %s (rust/Cargo.toml): set it there, or build %s" % (version, own, own))
    DIST.mkdir(parents=True, exist_ok=True)
    for platform in wanted:
        files = contents(platform, version)
        print(archive(platform, version, files).relative_to(ROOT))
        print((npm_package(version, files) if platform == "wasm" else wheel(platform, version, files)).relative_to(ROOT))


if __name__ == "__main__":
    main()
