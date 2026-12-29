#!/usr/bin/env python3
"""Writes THIRD-PARTY-LICENSES.txt: the licences of everything that is inside
the program, which most of them ask to go along with it. One list serves the
program for Linux, the one for Windows and the one for macOS.

    python3 packaging/third-party-licences.py           writes the file
    python3 packaging/third-party-licences.py --check   fails if it is old

Run it again after every change of Cargo.lock. The crates and their texts are
found by cargo. Texts that no crate brings along are in packaging/licences:
those of the C++ libraries inside sherpa-onnx, and of crates that were
published without their licence. The C++ ones have to be looked at by hand when
sherpa-onnx gets a new version: its folder cmake/ names them.
"""

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TEXTS = ROOT / "packaging/licences"
OUTPUT = ROOT / "THIRD-PARTY-LICENSES.txt"
TARGETS = ["x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc", "aarch64-apple-darwin"]
RULE = "=" * 78

# Inside the speech library, which sherpa-onnx-sys links in: name, licence, and
# the files in packaging/licences.
NATIVE = [
    ("ONNX Runtime 1.28.2", "MIT", ["onnxruntime", "onnxruntime-notices"]),
    ("kaldi-native-fbank 1.23.3", "Apache-2.0", ["kaldi-native-fbank"]),
    ("kaldi-decoder 0.6.5", "Apache-2.0", ["kaldi-decoder"]),
    ("kaldifst 1.9.2", "Apache-2.0", ["kaldifst"]),
    ("kaldi_native_io 1.23.2", "Apache-2.0", ["kaldi-native-io"]),
    ("kaldi-hmm-gmm 1.4.0", "Apache-2.0", ["kaldi-hmm-gmm"]),
    ("OpenFst 1.8.5", "Apache-2.0", ["openfst"]),
    ("simple-sentencepiece 0.7", "Apache-2.0", ["simple-sentencepiece"]),
    ("utf8proc 2.12.0", "MIT", ["utf8proc"]),
    ("KISS FFT", "BSD-3-Clause", ["kissfft"]),
    ("hclust-cpp", "BSD-2-Clause", ["hclust-cpp"]),
    ("JSON for Modern C++ 3.12.0", "MIT", ["json"]),
    ("Eigen 5.0.1 (source: https://gitlab.com/libeigen/eigen)", "MPL-2.0", ["eigen"]),
]
# Crates without a licence file, by the beginning of their name.
WITHOUT_FILE = {
    "iced_layershell": "exwlshelleventloop",
    "iced_exdevtools": "exwlshelleventloop",
    "layershellev": "exwlshelleventloop",
    "waycrate_xkbkeycode": "exwlshelleventloop",
    "iced_": "crate:iced",
    "clipboard-win": "crate:error-code",
    "lyon": "lyon",
    "profiling": "profiling",
    "dasp_sample": "dasp_sample",
    "hexf-parse": "hexf-parse",
    "svg_fmt": "svg_fmt",
    # The bridge to macOS. The text is LICENSE.txt of an older version of the
    # project objc2, which only names the licence now; the crates name the other authors.
    "objc": "objc2",
    "block2": "objc2",
    "dispatch": "objc2",
}
LICENCE_FILE = re.compile(r"^(licen[cs]e|copying|copyright|unlicense|notice)", re.I)


def cargo(*arguments):
    command = ["cargo", *arguments, "--locked"]
    return subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True).stdout


def files_of(folder):
    found = []
    for path in sorted(folder.iterdir()):
        if LICENCE_FILE.match(path.name):
            found += sorted(p for p in path.iterdir() if p.is_file()) if path.is_dir() else [path]
    return found


def crates():
    """(name, licence, files) of every crate that is built into the program."""
    used = set()
    for target in TARGETS:
        tree = cargo("tree", "-e", "normal", "--prefix", "none", "--target", target, "-f", "{p}")
        used |= {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    packages = json.loads(cargo("metadata", "--format-version", "1"))["packages"]
    folders = {p["name"]: Path(p["manifest_path"]).parent for p in packages}
    for package in sorted(packages, key=lambda p: (p["name"], p["version"])):
        name, version = package["name"], package["version"]
        if name == "micfloat" or (name, "v" + version) not in used:
            continue
        files = files_of(Path(package["manifest_path"]).parent)
        if not files:
            known = next((t for start, t in WITHOUT_FILE.items() if name.startswith(start)), None)
            if known is None:
                sys.exit(f"{name} {version} has no licence file: add its text to {TEXTS} and WITHOUT_FILE.")
            if known.startswith("crate:"):
                files = files_of(folders[known.removeprefix("crate:")])
            else:
                files = [TEXTS / f"{known}.txt"]
        yield f"{name} {version}", package["license"] or "see below", files


def everything():
    yield "Silero VAD", "MIT", [ROOT / "assets/silero-vad/LICENSE"]
    for name, licence, texts in NATIVE:
        yield name, licence, [TEXTS / f"{text}.txt" for text in texts]
    yield from crates()


def document():
    parts, texts = [], {}
    for name, licence, files in everything():
        parts.append(f"- {name}: {licence}")
        for file in files:
            text = file.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n")
            text = "\n".join(line.rstrip() for line in text.splitlines()).strip("\n")
            # The same text is written once, whatever its lines are broken like.
            _, names = texts.setdefault(" ".join(text.split()), (text, []))
            if name not in names:
                names.append(name)
    lines = [
        "MicFloat is under the MIT licence: see LICENSE. The program also holds the",
        "work of others, listed here. Their licences follow the list. Some of it is",
        "only in the program for one of Linux, Windows and macOS.",
        "",
        *parts,
    ]
    for text, names in texts.values():
        lines += ["", RULE, "For: " + ", ".join(names), RULE, "", text]
    return "\n".join(lines) + "\n"


def main():
    new = document()
    if sys.argv[1:] == ["--check"]:
        if not OUTPUT.is_file() or OUTPUT.read_text(encoding="utf-8") != new:
            sys.exit(f"{OUTPUT.name} is old. Run: python3 packaging/third-party-licences.py")
        print(f"{OUTPUT.name} is up to date.")
    elif sys.argv[1:]:
        sys.exit(__doc__)
    else:
        OUTPUT.write_text(new, encoding="utf-8")
        print(f"Wrote {OUTPUT.name}.")


main()
