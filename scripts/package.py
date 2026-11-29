"""現在のホスト向けに、検証済みのプラグイン形式へ梱包する。"""

import ctypes
import json
import os
import plistlib
import re
import shutil
import subprocess
import sys
from pathlib import Path


def tool(*args: str) -> str:
    return subprocess.check_output(args, text=True)


def verify_windows(binary: Path) -> None:
    installer = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer"
    binaries = tool(str(installer / "vswhere.exe"), "-latest", "-products", "*", "-find",
                    r"VC\Tools\MSVC\**\bin\Hostx64\x64\dumpbin.exe").splitlines()
    if len(binaries) != 1:
        raise RuntimeError("Visual Studio の dumpbin.exe が見つかりません。")
    report = tool(binaries[0], "/headers", "/exports", str(binary))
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


def package_macos(profile: Path, destination: Path) -> Path:
    bundle = destination / "Kinejolt.plugin"
    contents = bundle / "Contents"
    binary = contents / "MacOS/Kinejolt"
    resources = contents / "Resources"
    binary.parent.mkdir(parents=True, exist_ok=True)
    resources.mkdir(exist_ok=True)
    shutil.copy2(profile / "libkinejolt_adobe.dylib", binary)
    resource = resources / "Kinejolt.rsrc"
    shutil.copy2(profile / "kinejolt-adobe.rsrc", resource)
    shutil.copy2(profile / "kinejolt-adobe_PkgInfo", contents / "PkgInfo")

    defaults = plistlib.loads((profile / "kinejolt-adobe_Info.plist").read_bytes())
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


def main() -> None:
    root = Path(__file__).resolve().parent.parent
    metadata = json.loads(tool("cargo", "metadata", "--no-deps", "--locked", "--format-version=1",
                               "--manifest-path", str(root / "Cargo.toml")))
    profile = Path(metadata["target_directory"]) / "release"
    destination = root / "dist"
    destination.mkdir(exist_ok=True)
    if sys.platform == "win32":
        source = profile / "kinejolt_adobe.dll"
        verify_windows(source)
        package = destination / "Kinejolt.aex"
        shutil.copy2(source, package)
    elif sys.platform == "darwin":
        package = package_macos(profile, destination)
    else:
        raise RuntimeError("梱包は Windows と macOS に対応しています。")
    print(package)


if __name__ == "__main__":
    main()
