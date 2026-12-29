#!/usr/bin/env python3
"""Builds rWrite.

`python build.py` compiles the program and puts it, the setup and the portable zip into
`dist/`. `--test` and `--lint` run the tests and Clippy instead.

Cargo is the build system. On Windows it uses Rust's LLVM toolchain, which brings its own
linker and libraries, so no Visual Studio or Windows SDK is needed. The setup is the program
itself with the documents appended (`src/setup/mod.rs` reads them).
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parent
DIST = ROOT / "dist"
# Rust with the LLVM linker and MinGW-w64's libraries instead of Microsoft's.
WINDOWS_TOOLCHAIN = "stable-x86_64-pc-windows-gnullvm"
# Old versions of the dependencies stay in the build folder until it is cleaned.
LARGE_BUILD_FOLDER = 2 * 1024**3


def default_toolchain() -> str | None:
    if os.name != "nt":
        return None
    listed = subprocess.run(["rustup", "toolchain", "list"], capture_output=True, text=True)
    if WINDOWS_TOOLCHAIN in listed.stdout:
        return WINDOWS_TOOLCHAIN
    raise SystemExit(
        f"error: the Rust toolchain {WINDOWS_TOOLCHAIN} is not installed. Install it with\n"
        f"  rustup toolchain install {WINDOWS_TOOLCHAIN} --profile minimal --force-non-host\n"
        "or choose another one with --toolchain."
    )


def warn_about_build_folder() -> None:
    size = sum(path.stat().st_size for path in (ROOT / "target").rglob("*") if path.is_file())
    if size > LARGE_BUILD_FOLDER:
        print(f"note: target/ has {size / 1024**3:.1f} GB; `cargo clean` removes old build files")


def run(cmd: list[str], *, env: dict[str, str] | None = None) -> None:
    print("+", " ".join(str(part) for part in cmd), flush=True)
    subprocess.run([str(part) for part in cmd], cwd=ROOT, check=True, env=env)


def find_cargo() -> tuple[Path, Path]:
    """Locate cargo without relying on an up-to-date shell PATH."""
    names = ("cargo.exe", "cargo") if os.name == "nt" else ("cargo", "cargo.exe")

    def usable(path: Path) -> bool:
        # Rustup proxies share one binary; a plain "cargo" must behave as cargo.
        try:
            probe = subprocess.run(
                [str(path), "--version"], capture_output=True, text=True, timeout=20,
            )
        except (OSError, subprocess.TimeoutExpired):
            return False
        return probe.returncode == 0 and probe.stdout.strip().startswith("cargo ")

    for name in names:
        found = shutil.which(name)
        if found:
            resolved = Path(found).resolve()
            if usable(resolved):
                return resolved, resolved.parent
    # rustup installs into %USERPROFILE%\.cargo\bin; terminals opened before an
    # installation or with a trimmed PATH may not contain it.
    fallback_dir = Path(os.environ.get("USERPROFILE", str(Path.home()))) / ".cargo" / "bin"
    for name in names:
        candidate = fallback_dir / name
        if candidate.is_file() and usable(candidate):
            return candidate, fallback_dir
    raise SystemExit(
        "error: cargo not found.\n"
        "Install Rust via https://rustup.rs, then reopen your terminal or make\n"
        f"sure {fallback_dir} exists and is on PATH."
    )


def cargo_home(env: dict[str, str]) -> Path:
    return Path(env.get("CARGO_HOME") or Path.home() / ".cargo").resolve()


def remap_flags(env: dict[str, str]) -> list[str]:
    """Keeps local directories, and with them the user name, out of the binary."""
    return [
        f"--remap-path-prefix={cargo_home(env)}=cargo",
        f"--remap-path-prefix={ROOT}=rwrite",
    ]


def host_triple(cargo_bin: Path, toolchain: str | None, env: dict[str, str]) -> str:
    cmd = [str(cargo_bin)] + ([f"+{toolchain}"] if toolchain else []) + ["-vV"]
    output = subprocess.run(cmd, capture_output=True, text=True, check=True, env=env).stdout
    for line in output.splitlines():
        if line.startswith("host: "):
            return line.removeprefix("host: ").strip()
    raise SystemExit("error: cargo did not report its host target")


def check_no_local_paths(path: Path) -> None:
    """Refuses to package a file that contains folders or the user name of the builder."""
    data = path.read_bytes().lower()
    user = Path.home().name
    private = {
        "the path of your home directory": str(Path.home()),
        "the path of this project": str(ROOT),
        "the path of your Cargo directory": str(cargo_home(os.environ.copy())),
        "a path with your user name": f"\\{user}\\",
    }
    for what, text in private.items():
        text = text.lower()
        for form in {text, text.replace("\\", "/"), text.replace("\\", "\\\\")}:
            if form.encode() in data or form.encode("utf-16-le") in data:
                raise SystemExit(
                    f"error: {path.name} contains {what}.\n"
                    "Unset RUSTFLAGS if it is set: it overrides the path remapping of this script."
                )


def write_checksum(path: Path) -> None:
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    target = path.with_name(path.name + ".sha256")
    target.write_text(f"{digest}  {path.name}\n", encoding="utf-8", newline="\n")
    print(f"wrote {path.relative_to(ROOT)}, {path.stat().st_size / 1024**2:.2f} MB")


def cargo(args: argparse.Namespace, *command: str) -> None:
    cargo_bin, cargo_dir = find_cargo()
    env = os.environ.copy()
    env["PATH"] = str(cargo_dir) + os.pathsep + env.get("PATH", "")
    cmd = [str(cargo_bin)] + ([f"+{args.toolchain}"] if args.toolchain else [])
    split = command.index("--") if "--" in command else len(command)
    cmd += command[:split]
    # Passed as --config and not as RUSTFLAGS: that variable would replace the flags in
    # .cargo/config.toml instead of adding to them.
    triple = host_triple(cargo_bin, args.toolchain, env)
    quoted = ", ".join(f"'{flag}'" for flag in remap_flags(env))
    cmd += ["--config", f"target.{triple}.rustflags=[{quoted}]"]
    cmd += command[split:]
    run(cmd, env=env)


# Licences that an MIT-licensed program may include. A dependency that offers none of
# them stops the packaging.
ACCEPTED_LICENSES = {
    "0BSD", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "BSL-1.0", "ISC", "MIT",
    "OFL-1.1", "Ubuntu-font-1.0", "Unicode-3.0", "Unlicense", "Zlib",
}
LICENSES_NAME = "THIRD-PARTY-LICENSES.txt"
LICENSE_FILE_PREFIXES = ("licen", "copying", "notice", "unlicen")


def license_accepted(expression: str) -> bool:
    """Every part joined by AND must offer an accepted licence."""
    return all(
        any(name.strip(" ()") in ACCEPTED_LICENSES for name in part.replace("/", " OR ").split(" OR "))
        for part in expression.split(" AND ")
    )


def linked_packages(args: argparse.Namespace) -> list[dict]:
    """The packages compiled into the executable, without build tools and tests."""
    cargo_bin, _ = find_cargo()
    triple = host_triple(cargo_bin, args.toolchain, os.environ.copy())
    cmd = [str(cargo_bin)] + ([f"+{args.toolchain}"] if args.toolchain else [])
    cmd += ["metadata", "--format-version", "1", "--locked", "--filter-platform", triple]
    output = subprocess.run(cmd, cwd=ROOT, capture_output=True, check=True).stdout
    metadata = json.loads(output)
    packages = {package["id"]: package for package in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    root = metadata["resolve"]["root"]
    seen, pending = {root}, [root]
    while pending:
        for dependency in nodes[pending.pop()]["deps"]:
            linked = any(kind["kind"] is None for kind in dependency["dep_kinds"])
            if linked and dependency["pkg"] not in seen:
                seen.add(dependency["pkg"])
                pending.append(dependency["pkg"])
    found = [packages[package] for package in seen - {root}]
    return sorted(found, key=lambda package: (package["name"], package["version"]))


def license_files(package: dict) -> list[Path]:
    """Licence files of a package, or of the repository it is a part of."""
    folder = Path(package["manifest_path"]).parent
    fonts = sorted((folder / "fonts").glob("*.txt"))
    for candidate in (folder, folder.parent, folder.parent.parent):
        files = sorted(
            path
            for path in candidate.iterdir()
            if path.is_file() and path.name.lower().startswith(LICENSE_FILE_PREFIXES)
        )
        if files or not (package["source"] or "").startswith("git+"):
            return files + fonts
    return fonts


def rust_license(args: argparse.Namespace) -> str:
    """The Apache licence of the standard library, which comes with the toolchain."""
    cmd = ["rustc"] + ([f"+{args.toolchain}"] if args.toolchain else []) + ["--print", "sysroot"]
    sysroot = subprocess.run(cmd, capture_output=True, text=True, check=True).stdout.strip()
    path = Path(sysroot) / "share/doc/rust/licenses/Apache-2.0.txt"
    if not path.is_file():
        raise SystemExit(f"error: {path} is missing; install the rust-docs component of the toolchain")
    return path.read_text(encoding="utf-8").replace("\r\n", "\n").strip()


def write_licenses(target: Path, args: argparse.Namespace) -> None:
    """Collects the notices that the licences of the dependencies ask to be passed on."""
    texts: dict[str, list[str]] = {}
    lines = ["Software included in rWrite", "", "Package, version, licence, source:", ""]
    refused = []
    for package in linked_packages(args):
        label = f"{package['name']} {package['version']}"
        expression = package["license"] or "unknown"
        if not license_accepted(expression):
            refused.append(f"{label}: {expression}")
        lines.append(f"- {label}, {expression}, {package['repository'] or 'crates.io'}")
        for path in license_files(package):
            text = path.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n").strip()
            texts.setdefault(text, []).append(f"{label} ({path.name})")
    if refused:
        raise SystemExit("error: licences to review before publishing:\n  " + "\n  ".join(refused))
    if "gnullvm" in (args.toolchain or ""):
        lines.append("- MinGW-w64 runtime, see below, https://www.mingw-w64.org")
        lines.append("- LLVM libunwind, Apache-2.0 WITH LLVM-exception, https://llvm.org")
        runtime = (ROOT / "licenses/MinGW-w64-runtime.txt").read_text(encoding="utf-8").strip()
        texts.setdefault(runtime, []).append("MinGW-w64 runtime")
    lines.append("- Rust standard library, MIT OR Apache-2.0, https://github.com/rust-lang/rust")
    texts.setdefault(rust_license(args), []).append("Rust standard library, Copyright (c) The Rust Project Contributors")
    for text, users in texts.items():
        lines += ["", "=" * 80, *users, "=" * 80, "", text]
    target.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")


def write_setup(target: Path, exe: Path, documents: list[Path]) -> None:
    """The program, the documents, their sizes and a mark; `src/setup/mod.rs` reads it."""
    contents = [path.read_bytes() for path in (exe, *documents)]
    sizes = struct.pack(f"<{len(contents)}Q", *map(len, contents))
    target.write_bytes(b"".join(contents) + sizes + b"rWrite setup 001")


def package(args: argparse.Namespace) -> None:
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
    DIST.mkdir(exist_ok=True)
    exe = DIST / "rwrite.exe"
    shutil.copy2(ROOT / "target/release/rwrite.exe", exe)
    documents = [DIST / name for name in ("README.md", "LICENSE", LICENSES_NAME)]
    for document in documents[:-1]:
        shutil.copy2(ROOT / document.name, document)
    write_licenses(documents[-1], args)
    for path in (exe, *documents):
        check_no_local_paths(path)

    for old in DIST.glob("rwrite-*"):
        old.unlink()
    portable = DIST / f"rwrite-{version}-windows-x64-portable.zip"
    with zipfile.ZipFile(portable, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as file:
        for path in (exe, *documents):
            file.write(path, path.name)
        # The program keeps its settings next to itself if this file exists.
        file.writestr("portable.txt", "rWrite keeps its settings in this folder as long as this file exists.\n")
    setup = DIST / f"rwrite-{version}-windows-x64-setup.exe"
    write_setup(setup, exe, documents)
    for path in (setup, portable):
        write_checksum(path)


def main() -> int:
    parser = argparse.ArgumentParser(description="Builds rWrite with its setup and portable zip.")
    parser.add_argument("--test", action="store_true", help="run the tests instead")
    parser.add_argument("--lint", action="store_true", help="run rustfmt and Clippy instead")
    parser.add_argument("--no-package", action="store_true", help="only compile")
    parser.add_argument("--toolchain", help=f"rustup toolchain; on Windows {WINDOWS_TOOLCHAIN} by default")
    parser.add_argument("rest", nargs="*", help="with --test: passed on to the tests")
    args = parser.parse_args()
    args.toolchain = args.toolchain or default_toolchain()

    if args.test:
        cargo(args, "test", "--locked", *(["--", *args.rest] if args.rest else []))
    elif args.lint:
        run(["cargo", *([f"+{args.toolchain}"] if args.toolchain else []), "fmt", "--check"])
        cargo(args, "clippy", "--locked", "--all-targets", "--", "-D", "warnings")
    else:
        cargo(args, "build", "--release", "--locked")
        if os.name == "nt" and not args.no_package:
            package(args)
        warn_about_build_folder()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
