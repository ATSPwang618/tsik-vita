#!/usr/bin/env python3
"""Compile and verify the optional Tsukihime Normal/Multiply offline GXP."""
import argparse
import importlib.util
import re
from pathlib import Path
from tempfile import TemporaryDirectory

compiler_spec = importlib.util.spec_from_file_location(
    "offline_shaders", Path(__file__).with_name("compile-vita-offline-shaders.py")
)
offline = importlib.util.module_from_spec(compiler_spec)
compiler_spec.loader.exec_module(offline)
SOURCE = offline.SOURCE.with_name("normal_multiply.cg")
HEADER = offline.HEADER.with_name("normal_multiply.h")
IDS = range(58, 64)


def programs(compiler):
    with TemporaryDirectory() as directory:
        out = Path(directory) / "normal_multiply.gxp"
        for shader in IDS:
            defines = ["KNIFE_RUNTIME_NATIVE_FETCH=1"]
            if shader % 2:
                defines.append("KNIFE_NORMAL_MULTIPLY_DUAL=1")
            if shader >= 60:
                defines.append(f"KNIFE_NORMAL_MULTIPLY_PACKED={(shader - 58) // 2}")
            spec = dict(name=f"normal_multiply_{shader}", entry="fs_ps_normal_multiply",
                        shader=shader, defines=defines)
            data, _ = offline.compile_one(compiler, spec, SOURCE, out)
            repeated, _ = offline.compile_one(compiler, spec, SOURCE, out)
            if data != repeated:
                raise ValueError(f"non-deterministic GXP for shader {shader}")
            yield shader, data


def header(programs):
    parts = [f'/* normal_multiply.cg SHA256 {offline.digest(SOURCE.read_bytes())} */\n']
    for shader, data in programs:
        reflection = offline.reflect(data, native=True)
        samplers = {(p["name"], p["resource"]) for p in reflection["parameters"] if p["category"] == 2}
        expected = {("tex0", 0), ("tex2", 2)} if shader % 2 else {("tex0", 0)}
        if samplers != expected or not any(p["name"] == "tu.params2" for p in reflection["parameters"]):
            raise ValueError(f"normal/multiply shader parameter mismatch: {shader}")
        parts.append(f"/* shader {shader} SHA256 {offline.digest(data)} */\n")
        parts.append(offline.emit_array(f"knife_normal_multiply_{shader}", data))
    parts.append("static inline const void *knife_offline_normal_multiply(unsigned int shader) {\n")
    parts.append("    switch (shader) {\n")
    parts.extend(f"    case {shader}: return knife_normal_multiply_{shader};\n" for shader in IDS)
    parts.append("    default: return 0;\n    }\n}\n")
    return "".join(parts)


def check():
    text = HEADER.read_text(encoding="utf-8")
    arrays = re.findall(r"knife_normal_multiply_(\d+)\[\] = \{(.*?)\};", text, re.S)
    data = [(int(shader), bytes.fromhex(" ".join(re.findall(r"0x([0-9a-f]{2})", code))))
            for shader, code in arrays]
    if [shader for shader, _ in data] != list(IDS) or text != header(data):
        raise ValueError("stale or corrupt Normal/Multiply GXP inventory")
    print("PASS: six offline Normal/Multiply programs match their source and GXP ABI")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--compiler", type=Path)
    mode.add_argument("--check", action="store_true")
    args = parser.parse_args()
    if args.compiler:
        HEADER.write_bytes(header(programs(args.compiler.resolve(strict=True))).encode("utf-8"))
    check()
