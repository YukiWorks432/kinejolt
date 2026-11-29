"""NVRTC 12.8 で Windows x64 用の PTX を生成する。SDK DLL は配布物に含めない。"""

import ctypes as c
import importlib.metadata
import os
import sys
from pathlib import Path


def compiler_directory() -> Path:
    if override := os.getenv("KINEJOLT_NVRTC_DIR"):
        return Path(override).resolve()
    package = importlib.metadata.distribution("nvidia-cuda-nvrtc-cu12")
    if package.version != "12.8.93":
        raise RuntimeError("nvidia-cuda-nvrtc-cu12==12.8.93 が必要です。")
    for file in package.files or []:
        if file.name == "nvrtc64_120_0.dll":
            return Path(package.locate_file(file)).parent
    raise RuntimeError("NVRTC の Windows x64 DLL が見つかりません。")


def compile_ptx(source: Path) -> bytes:
    folder = compiler_directory()
    with os.add_dll_directory(str(folder)):
        # Windows の遅延ロードでカーネル組み込み関数を見つけられるよう先にロードする。
        _builtins = c.WinDLL(str(folder / "nvrtc-builtins64_128.dll"))
        library = c.WinDLL(str(folder / "nvrtc64_120_0.dll"))
        return invoke(library, source)


def invoke(library: c.WinDLL, source: Path) -> bytes:
    program = c.c_void_p()
    ptr = c.c_void_p
    size = c.c_size_t
    char = c.c_char_p
    pointer = c.POINTER
    library.nvrtcCreateProgram.argtypes = [pointer(ptr), char, char, c.c_int, pointer(char), pointer(char)]
    library.nvrtcCompileProgram.argtypes = [ptr, c.c_int, pointer(char)]
    library.nvrtcGetProgramLogSize.argtypes = [ptr, pointer(size)]
    library.nvrtcGetProgramLog.argtypes = [ptr, ptr]
    library.nvrtcGetPTXSize.argtypes = [ptr, pointer(size)]
    library.nvrtcGetPTX.argtypes = [ptr, ptr]
    library.nvrtcDestroyProgram.argtypes = [pointer(ptr)]

    def check(status: int, name: str) -> None:
        if status:
            raise RuntimeError(f"{name}: NVRTC error {status}")

    check(library.nvrtcCreateProgram(c.byref(program), source.read_bytes(), source.name.encode(), 0, None, None), "nvrtcCreateProgram")
    try:
        options = (char * 3)(b"--gpu-architecture=compute_75", b"--std=c++17", b"--fmad=false")
        status = library.nvrtcCompileProgram(program, len(options), options)
        if status:
            length = size()
            if library.nvrtcGetProgramLogSize(program, c.byref(length)) == 0:
                log = c.create_string_buffer(length.value)
                if library.nvrtcGetProgramLog(program, log) == 0:
                    print(log.value.decode(errors="replace"), file=sys.stderr)
        check(status, "nvrtcCompileProgram")
        length = size()
        check(library.nvrtcGetPTXSize(program, c.byref(length)), "nvrtcGetPTXSize")
        output = c.create_string_buffer(length.value)
        check(library.nvrtcGetPTX(program, output), "nvrtcGetPTX")
        return output.raw
    finally:
        library.nvrtcDestroyProgram(c.byref(program))


if __name__ == "__main__":
    Path(sys.argv[2]).write_bytes(compile_ptx(Path(sys.argv[1])))
