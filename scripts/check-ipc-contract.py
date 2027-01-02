"""Decode today's compatible replies with the actual historical Rust readers.

Requires git history for the pinned revisions: the development history, which
the public repository does not carry, so this runs in a clone that has it. Sources
are materialized only under target; no historical production program is run.
A protocol that ships adds its revision to REVISIONS, and a reply shape that
changes adds a case to scripts/ipc-contract/samples.py. A release adds its
revision to SHIPPED, at least the first and the last of each protocol: its tool
processes outlive their node's change of program, and read the new node's
replies, in the shapes they read, with the types they were built with
(`world-versions.md`).
"""

import io
import json
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
WORK = TARGET / "ipc-contract"
REVISIONS = {
    5: "5534ed866e19c931f469c51e0f434ac2e3b4ea2e",
    6: "f00f76c68d27d74204110c876860e4ab61a7f85f",
    7: "bd905f697fbf793f9f755561f36b0758fb08e383",
    8: "52d3e985cace21aab0ec8b01f824f45fc187d60f",
    9: "287bacbb4e59cf755eb0d2fdf4840705e1ebff61",
    10: "11b480d9efbaf949b3dad14e0fc9a80b1cbb22d2",
}
SHIPPED = {
    "v13_beta1": "e297a8acb7428bf8b81e2ddbad1be4f4ab579831",
    "v13_beta2": "6ba482b78ebcf9789a07a2087db75ec4f917f90d",
    "v13_beta11": "dfa5ca6929b7f91fcd46ec5fd47d9e3028bd20d4",
    "v13_beta12": "f4592f9d29e4e3b31d41d0a9d0355aa82286bc7f",
    "v13_beta13": "c12a8937722b4a7192616d0d14021bd67164b643",
    "v13_beta14": "2fafa042ff329b1f9c5c3581b481356e3e8f264c",
    "v13_beta15": "82cbb8be5694c314d42b9b6d74a47c0e6fbb5cf3",
    "v13_beta16": "b07538f7ddf1c8d469949ff2dd4ee7610840d85f",
    "v13_beta17": "e51805890c3deb6d0228cb6bd072a06f042cbfb6",
    "v13_beta25": "b38f7d21a53926e880672093e18959eff9b06b33",
    "v13_beta29": "bfb833a6839aed5762cd66d90b68252b92dd0b7f",
    "v13_beta31": "7a6941161ffc165cb509e239d9e2744c0559cdce",
    "v13_beta32": "6a3732b8ff885b7b303e3c8c0074595fdf37b062",
    "v13_beta33": "fec6c96595e0af961cb84c746528a1bb04a11112",
    "v13_beta36": "e2815b6b4a4bed8e58d61ce174e6425660d67dac",
    "v13_beta37": "b4c851089d3a080c7ee24cb9fc0953476b5d5df2",
    "v13_beta38": "56bbf491cbc162454b709f39d3827db76b6b2009",
}


def git(*args):
    return subprocess.check_output(["git", *args], cwd=ROOT)


def shapes_of(revision):
    """The reply shapes an interface of the release at `revision` says it reads."""
    source = git("show", f"{revision}:crates/fastctx-types/src/ipc.rs").decode()
    found = re.search(r"pub const SHAPES: u32 = (\d+);", source)
    return int(found.group(1)) if found else 0


# The dependencies every reader takes as the workspace gave them; the rest a
# revision's type crate names itself.
WORKSPACE = (
    'serde = { version = "1", features = ["derive"] }\n'
    'serde_json = "1"\n'
    'jiff = { version = "0.2", features = ["serde"] }\n'
    'thiserror = "2"\n'
)


def own_dependencies(revision):
    """The type crate's dependencies at `revision` beyond the workspace's."""
    manifest = git("show", f"{revision}:crates/fastctx-types/Cargo.toml").decode()
    section = manifest.split("[dependencies]", 1)[1].split("\n[", 1)[0]
    taken = {line.split("=", 1)[0].strip() for line in WORKSPACE.splitlines()}
    lines = [line.strip() for line in section.splitlines()]
    own = [line for line in lines if line and not line.startswith("#") and line.split("=", 1)[0].split(".", 1)[0].strip() not in taken]
    return "".join(f"{line}\n" for line in own)


def write_changed(path, body):
    if not path.is_file() or path.read_bytes() != body:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(body)


def sources(revision):
    # Read the original, unfiltered blobs in one process per revision.
    entries = git("ls-tree", "-r", "-z", revision, "crates/fastctx-types/src").split(b"\0")
    files = {}
    for entry in filter(None, entries):
        header, path = entry.split(b"\t", 1)
        files[path.decode().removeprefix("crates/fastctx-types/")] = header.split()[2]
    data = subprocess.check_output(["git", "cat-file", "--batch"], cwd=ROOT,
                                   input=b"".join(oid + b"\n" for oid in files.values()))
    stream = io.BytesIO(data)
    for path, oid in files.items():
        found, kind, size = stream.readline().split()
        if found != oid or kind != b"blob":
            raise RuntimeError(f"missing historical source {revision}:{path}")
        body = stream.read(int(size))
        if stream.read(1) != b"\n":
            raise RuntimeError(f"incomplete historical source {revision}:{path}")
        yield path, body


def prepare():
    WORK.mkdir(parents=True, exist_ok=True)
    dependencies = []
    readers = {f"v{protocol}": revision for protocol, revision in REVISIONS.items()} | SHIPPED
    for reader, revision in readers.items():
        directory = WORK / reader
        # Keep the decoder beside each unmodified set of types. Write it
        # together with lib.rs so unchanged readers stay fresh for Cargo.
        decoder = b"""\npub fn contract_frame(value: serde_json::Value, request: bool) -> serde_json::Value {
    if request {
        serde_json::to_value(serde_json::from_value::<ipc::ClientFrame>(value).unwrap()).unwrap()
    } else {
        serde_json::to_value(serde_json::from_value::<ipc::NodeFrame>(value).unwrap()).unwrap()
    }
}
pub fn contract_welcome(value: serde_json::Value) -> serde_json::Value {
    serde_json::to_value(serde_json::from_value::<ipc::Welcome>(value).unwrap()).unwrap()
}
"""
        for name, content in sources(revision):
            write_changed(directory / name, content + decoder if name == "src/lib.rs" else content)
        reader_manifest = f'''[package]
name = "ipc-reader-{reader}"
version = "0.0.0"
edition = "2024"
[dependencies]
{WORKSPACE}{own_dependencies(revision)}'''
        write_changed(directory / "Cargo.toml", reader_manifest.encode())
        dependencies.append(f'{reader} = {{ package = "ipc-reader-{reader}", path = "{reader}" }}')
    manifest = '''[package]
name = "ipc-historical-readers"
version = "0.0.0"
edition = "2024"
[workspace]
[dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"
jiff = { version = "0.2", features = ["serde"] }
'''
    manifest += f'fastctx-types = {{ path = {json.dumps((ROOT / "crates/fastctx-types").as_posix())} }}\n'
    manifest += "\n".join(dependencies) + "\n"
    write_changed(WORK / "Cargo.toml", manifest.encode())
    source = (ROOT / "scripts/ipc-contract/readers.rs").read_text(encoding="utf-8")
    source = source.replace("COMPAT_PATH", (ROOT / "crates/fastctx-node/src/renewal_legacy.rs").as_posix())
    # Every shipped release reads with its own types: its arms come from SHIPPED,
    # so a release added there is checked without another list to keep.
    for placeholder, call in (("// SHIPPED_DECODE", "read"), ("// SHIPPED_WELCOME", "welcome")):
        assert source.count(placeholder) == 1, placeholder
        source = source.replace(placeholder, " ".join(f'"{reader}" => {call}!({reader}),' for reader in SHIPPED))
    write_changed(WORK / "src/main.rs", source.encode())
    (WORK / "Cargo.lock").write_bytes((ROOT / "Cargo.lock").read_bytes())
    env = {key: value for key, value in os.environ.items() if not key.upper().startswith("CLAUDE")}
    env["CARGO_TARGET_DIR"] = str(TARGET)
    # Selecting readers separately changes dependency features and
    # makes Cargo rebuild them in parallel when linking the final driver.
    # Resolve once and hold only one full set of serde derives in memory.
    build = ["cargo", "build", "--offline", "-j", "1", "--manifest-path", str(WORK / "Cargo.toml")]
    subprocess.run(build, cwd=ROOT, env=env, check=True)
    return TARGET / "debug" / ("ipc-historical-readers.exe" if os.name == "nt" else "ipc-historical-readers")


def verify(reader):
    sys.path.insert(0, str(ROOT / "scripts/ipc-contract"))
    from samples import samples
    corpus = list(samples(ROOT, {reader: shapes_of(revision) for reader, revision in SHIPPED.items()}))
    process = subprocess.run([str(reader)], input="".join(json.dumps(case) + "\n" for case in corpus),
                             encoding="utf-8", capture_output=True)
    if process.returncode:
        completed = len(process.stdout.splitlines())
        print(f"Failed case {completed}: {json.dumps(corpus[completed])}", file=sys.stderr)
        print(process.stderr, file=sys.stderr)
        process.check_returncode()
    answers = [json.loads(line) for line in process.stdout.splitlines()]
    assert len(answers) == len(corpus), (len(answers), len(corpus))
    for case, answer in zip(corpus, answers):
        if case["mode"] == "native_composer":
            assert answer["unnegotiated"] is False, (case, answer)
            assert answer["read"] == case["value"], (case, answer)
        elif case["mode"] in ("request", "current_request"):
            assert answer["admitted"] == case["admitted"], (case, answer)
        elif case["mode"] == "additive_request":
            assert answer["read"]["call"]["call"] == case["value"]["call"]["call"], (case, answer)
        elif case["mode"] == "watched":
            # A viewer of that release reads the event a live piece carries,
            # whatever else the piece says of it.
            assert answer["read"]["watched"]["event"] == case["value"]["watched"]["event"], (case, answer)
        elif case["mode"] == "world":
            # An interface of that release reads the whole World it is sent.
            assert answer["read"]["world"]["here"] == case["value"]["here"], (case, answer)
        elif case["mode"] == "welcome":
            # Each field a reader knows reads as the node sent it; the node's
            # lifetime is read from protocol 8 on, and older readers drop it.
            read, wire = answer["read"], answer["wire"]
            assert all(wire.get(key) == value for key, value in read.items()), (case, answer)
            assert {"kind", "machine", "version"} <= read.keys(), (case, answer)
            assert ("node_lifetime" in read) == ("node_lifetime" in case["value"] and case["protocol"] >= 8), (case, answer)
        else:
            wire = answer["wire"]
            if case.get("text_result"):
                assert "The call completed." in wire["reply"]["Err"]["message"], (case, answer)
            else:
                assert "Err" not in wire["reply"] or "Err" in case["value"]["reply"], (case, answer)
            if case.get("encodings"):
                for encoding in case["encodings"]:
                    assert encoding in json.dumps(answer["read"]), (case, answer)
            # Protocols 7 and 8 read today's replies as they are, but for those said as text.
            if case.get("sentinel"):
                told = wire["reply"]["Ok"]["notices"][0]["notice"]
                assert told["kind"] == "words" and told["from"] == {"kind": "world"}, (case, answer)
                assert "sentinel s-0123456789abcdef on desktop" in told["text"], (case, answer)
            elif case.get("world"):
                told = wire["reply"]["Ok"]["notices"][0]["notice"]
                assert told == {"kind": "words", "from": {"kind": "world"}, "text": "the World's words"}, (case, answer)
            elif case["protocol"] >= 7 and not case.get("text_result"):
                expected = json.loads(json.dumps(answer["current"]))
                if case.get("receipts"):
                    expected["reply"]["Ok"].pop("consumed")
                if case.get("collaboration"):
                    expected["reply"]["Ok"].pop("collab")
                if case.get("turn_facts"):
                    expected["reply"]["Ok"]["notices"][0]["notice"]["end"].pop("facts")
                assert wire == expected, (case, answer)
            if case.get("turn_facts"):
                assert "facts" not in wire["reply"]["Ok"]["notices"][0]["notice"]["end"], (case, answer)
            if case.get("attached") and case["protocol"] >= 6:
                assert wire["reply"]["Ok"]["notices"] == case["value"]["reply"]["Ok"]["notices"]
    print(f"PASS: {len(corpus)} historical request/reply checks against protocols {', '.join(map(str, REVISIONS))} and the readers of {', '.join(SHIPPED)}")


if __name__ == "__main__":
    verify(prepare())
