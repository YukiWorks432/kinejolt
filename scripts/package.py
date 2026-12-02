"""現在のホスト向けに、検証済みのプラグイン形式へ梱包する。"""

import argparse
import ctypes
import json
import os
import plistlib
import re
import shutil
import subprocess
import sys
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile


def tool(*args: str) -> str:
    return subprocess.check_output(args, text=True)


def verify_windows(binary: Path) -> None:
    installer = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer"
    install = tool(str(installer / "vswhere.exe"), "-latest", "-products", "*", "-requires",
                   "Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "-property",
                   "installationPath").strip()
    if not install:
        raise RuntimeError("Visual Studio の x64 C++ ツールが見つかりません。")
    vc = Path(install) / "VC"
    version = (vc / "Auxiliary/Build/Microsoft.VCToolsVersion.default.txt").read_text().strip()
    dumpbin = vc / "Tools/MSVC" / version / "bin/Hostx64/x64/dumpbin.exe"
    report = tool(str(dumpbin), "/headers", "/exports", str(binary))
    names = ("PluginMain", "EffectMain", "PluginDataEntryFunction2", "xGPUFilterEntry")
    if not re.search(r"(?m)^\s*8664 machine", report) or not all(
        re.search(rf"(?m)^\s*\d+\s+[0-9A-Fa-f]+\s+[0-9A-Fa-f]+\s+{name}\b", report)
        for name in names
    ):
        raise RuntimeError("Windows x64 用の Adobe / CUDA エントリーを確認できません。")

    # リソースとして開き、DLL のコードを実行せず PiPL を照合する。
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    ptr = ctypes.c_void_p
    kernel.LoadLibraryExW.argtypes = [ctypes.c_wchar_p, ptr, ctypes.c_uint32]
    kernel.LoadLibraryExW.restype = ptr
    kernel.FindResourceW.argtypes = [ptr, ptr, ctypes.c_wchar_p]
    kernel.FindResourceW.restype = ptr
    kernel.SizeofResource.argtypes = [ptr, ptr]
    kernel.SizeofResource.restype = ctypes.c_uint32
    kernel.LoadResource.argtypes = [ptr, ptr]
    kernel.LoadResource.restype = ptr
    kernel.LockResource.argtypes = [ptr]
    kernel.LockResource.restype = ptr
    kernel.FreeLibrary.argtypes = [ptr]
    module = kernel.LoadLibraryExW(str(binary), None, 2)
    if not module:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        resource = kernel.FindResourceW(module, 16000, "PiPL")
        size = kernel.SizeofResource(module, resource) if resource else 0
        data = kernel.LockResource(kernel.LoadResource(module, resource)) if size else None
        contents = ctypes.string_at(data, size) if data else b""
        if b"Kinejolt" not in contents or b"PluginMain" not in contents:
            raise RuntimeError("Kinejolt の PiPL が見つかりません。")
    finally:
        kernel.FreeLibrary(module)


def package_macos(library: Path, pipl_dir: Path, destination: Path) -> Path:
    bundle = destination / "Kinejolt.plugin"
    contents = bundle / "Contents"
    binary = contents / "MacOS/Kinejolt"
    resources = contents / "Resources"
    binary.parent.mkdir(parents=True, exist_ok=True)
    resources.mkdir(exist_ok=True)
    shutil.copy2(library, binary)
    resource = resources / "Kinejolt.rsrc"
    shutil.copy2(pipl_dir / "kinejolt-adobe.rsrc", resource)
    shutil.copy2(pipl_dir / "kinejolt-adobe_PkgInfo", contents / "PkgInfo")

    defaults = plistlib.loads((pipl_dir / "kinejolt-adobe_Info.plist").read_bytes())
    defaults.update(CFBundleIdentifier="com.hanayuki.kinejolt", CFBundleExecutable="Kinejolt",
                    LSMinimumSystemVersion="15.0")
    (contents / "Info.plist").write_bytes(plistlib.dumps(defaults))
    if tool("lipo", "-archs", str(binary)).strip() != "arm64":
        raise RuntimeError("Apple Silicon 用の Mach-O が必要です。")
    symbols = tool("nm", "-gU", str(binary)).splitlines()
    for name in ("_PluginMain", "_EffectMain", "_PluginDataEntryFunction2"):
        if not any(line.split()[-1:] == [name] for line in symbols):
            raise RuntimeError(f"Adobe エントリー {name} が見つかりません。")
    load = tool("otool", "-l", str(binary))
    if not re.search(r"(?m)^\s+minos 15\.0$", load):
        raise RuntimeError("macOS 15.0 の最低対応版を確認できません。")
    data = resource.read_bytes()
    if b"Kinejolt" not in data or b"PluginMain" not in data:
        raise RuntimeError("Kinejolt の PiPL が見つかりません。")
    subprocess.run(["codesign", "--force", "--sign", "-", str(bundle)], check=True)
    subprocess.run(["codesign", "--verify", "--strict", str(bundle)], check=True)
    return bundle


def archive_package(package: Path, root: Path, windows: bool) -> Path:
    target = "x86_64-pc-windows-msvc" if windows else "aarch64-apple-darwin"
    notices = package.parent / "THIRD-PARTY-LICENSES.txt"
    command = ["cargo", "about", "generate", "--locked", "--fail", "--target", target,
               "--manifest-path", "crates/adobe/Cargo.toml", "--config", "scripts/about.toml",
               "--output-file", str(notices)]
    if windows:
        command.extend(["--features", "cuda"])
    subprocess.run([*command, "scripts/about.hbs"], cwd=root, check=True)

    sysroot = subprocess.check_output(["rustc", "--print", "sysroot"], cwd=root, text=True)
    rust_copyright = Path(sysroot.strip()) / "share/doc/rust/COPYRIGHT-library.html"
    platform = "windows-x64" if windows else "macos-arm64"
    archive = package.parent / f"Kinejolt-{platform}.zip"
    with ZipFile(archive, "w", compression=ZIP_DEFLATED) as output:
        for license_file in (root / "LICENSE-MIT", root / "LICENSE-APACHE", notices, rust_copyright):
            output.write(license_file, license_file.name)
        output.write(package, package.name)
        if package.is_dir():
            for member in sorted(package.rglob("*")):
                output.write(member, member.relative_to(package.parent).as_posix())
    return archive


def main() -> None:
    parser = argparse.ArgumentParser()
    output = parser.add_mutually_exclusive_group()
    output.add_argument("--release", action="store_true", help="ライセンス告知入りの配布 ZIP も作ります。")
    output.add_argument("--benchmark", action="store_true", help="Premiere の計測用 Windows プラグインをビルドします。")
    args = parser.parse_args()
    root = Path(__file__).resolve().parent.parent
    if sys.platform not in ("win32", "darwin"):
        raise RuntimeError("梱包は Windows と macOS に対応しています。")
    windows = sys.platform == "win32"
    if args.benchmark and not windows:
        parser.error("--benchmark は Windows 専用です。")
    command = ["cargo", "build", "--locked", "--release", "-p", "kinejolt-adobe",
               "--message-format=json-render-diagnostics"]
    if windows:
        command.extend(["--features", "cuda,benchmark" if args.benchmark else "cuda"])
    lines = subprocess.check_output(command, cwd=root, encoding="utf-8").splitlines()
    events = [json.loads(line) for line in lines if line.startswith("{")]
    artifact = next(event for event in events if event["reason"] == "compiler-artifact"
                    and event["target"]["name"] == "kinejolt_adobe"
                    and "cdylib" in event["target"]["crate_types"])
    suffix = ".dll" if windows else ".dylib"
    library = next(Path(path) for path in artifact["filenames"] if Path(path).suffix == suffix)

    destination = root / "dist"
    if args.benchmark:
        destination = destination / "benchmark"
    destination.mkdir(parents=True, exist_ok=True)
    if windows:
        verify_windows(library)
        package = destination / "Kinejolt.aex"
        shutil.copy2(library, package)
    else:
        executed = next(event for event in events if event["reason"] == "build-script-executed"
                        and event["package_id"] == artifact["package_id"])
        # 固定版の PiPL ビルド処理は OUT_DIR から3階層上へ補助ファイルを書き出す。
        pipl_dir = Path(executed["out_dir"]).parents[2]
        package = package_macos(library, pipl_dir, destination)
    print(package)
    if args.release:
        print(archive_package(package, root, windows))


if __name__ == "__main__":
    main()
