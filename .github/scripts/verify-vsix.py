import argparse
import json
import os
from pathlib import Path
import re
import stat
import subprocess
from tempfile import TemporaryDirectory
from xml.etree import ElementTree
from zipfile import ZipFile


# Rocky Linux 8.10 image index for native amd64 and arm64.
ROCKY8_IMAGE = (
    "rockylinux/rockylinux:8.10"
    "@sha256:e8a49c5403b687db05d4d67333fa45808fbe74f36e683cec7abb1f7d0f2338c6"
)


def smoke_server(binary, target):
    command = [str(binary)]
    env = os.environ | {"PATH": ""}
    if target.startswith("linux-"):
        elf = subprocess.check_output(
            ["readelf", "-W", "-l", "-d", "-V", binary], text=True
        )
        assert not re.search(r"\bINTERP\b|\(NEEDED\)|\bGLIBC_", elf), (
            f"Expected a static executable without glibc dependencies:\n{elf}"
        )
        getconf = [
            "docker", "run", "--rm", "--entrypoint", "/usr/bin/getconf",
            ROCKY8_IMAGE, "GNU_LIBC_VERSION",
        ]
        glibc = subprocess.check_output(
            getconf, text=True, timeout=180
        ).strip()
        assert glibc == "glibc 2.28", f"Unexpected smoke-test userspace: {glibc}"
        command = [
            "docker", "run", "--rm", "-i",
            "--mount", f"type=bind,src={binary},dst=/egglog-language-server,readonly",
            "--entrypoint", "/usr/bin/env", ROCKY8_IMAGE,
            "-i", "PATH=", "/egglog-language-server",
        ]
        env = None

    request = json.dumps({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {"processId": None, "capabilities": {}},
    }).encode()
    frame = f"Content-Length: {len(request)}\r\n\r\n".encode() + request
    response = subprocess.run(command, input=frame, capture_output=True, env=env, timeout=30)
    assert response.returncode == 0, response.stderr.decode(errors="replace")
    headers, _, body = response.stdout.partition(b"\r\n\r\n")
    length = re.search(rb"(?im)^Content-Length:\s*(\d+)\r?$", headers)
    assert length and int(length[1]) == len(body), (
        f"Invalid LSP response: {response.stdout!r}\n{response.stderr!r}"
    )
    message = json.loads(body)
    capabilities = message.get("result", {}).get("capabilities", {})
    assert message.get("id") == 1 and "semanticTokensProvider" in capabilities, (
        f"Unexpected initialize response: {message}"
    )
    print(f"Initialized the {target} language server with an empty PATH")


def verify_vsix(path, target, built_binary):
    with ZipFile(path) as archive:
        manifest = ElementTree.fromstring(archive.read("extension.vsixmanifest"))
        identity = manifest.find("./{*}Metadata/{*}Identity")
        assert identity is not None, "Missing VSIX identity"
        assert identity.get("TargetPlatform") == target, (
            f"Expected target {target!r}, got {identity.get('TargetPlatform')!r}"
        )
        files = archive.namelist()
        server_files = [name for name in files if name.startswith("extension/server/")]
        for name in (
            "extension/package.json",
            "extension/extension.js",
            "extension/executable.js",
            "extension/node_modules/vscode-languageclient/package.json",
        ):
            assert name in files, f"Missing extension file: {name}"

        if target is None:
            assert not server_files, f"Unexpected native files in universal VSIX: {server_files}"
            for name in (
                "extension/Cargo.toml",
                "extension/Cargo.lock",
                "extension/egglog-language-server/Cargo.toml",
                "extension/egglog-language-server/src/main.rs",
                "extension/tree-sitter-egglog/Cargo.toml",
                "extension/tree-sitter-egglog/bindings/rust/build.rs",
                "extension/tree-sitter-egglog/bindings/rust/lib.rs",
                "extension/tree-sitter-egglog/src/parser.c",
            ):
                assert name in files, f"Missing source-build input: {name}"
            print(f"Verified the universal source VSIX {path}")
            return

        is_windows = target.startswith("win32-")
        server_name = "egglog-language-server.exe" if is_windows else "egglog-language-server"
        archive_path = f"extension/server/{server_name}"
        assert server_files == [archive_path], f"Unexpected native files: {server_files}"
        sources = [name for name in files if name.endswith(("Cargo.toml", "Cargo.lock", ".rs"))]
        assert not sources, f"Unexpected Rust sources in the native VSIX: {sources}"

        contents = archive.read(archive_path)
        mode = archive.getinfo(archive_path).external_attr >> 16

    assert contents == built_binary.read_bytes(), "Packaged server differs from the release build"
    with TemporaryDirectory() as temp_dir:
        binary = Path(temp_dir, server_name).resolve()
        binary.write_bytes(contents)
        if not is_windows:
            assert stat.S_ISREG(mode) and stat.S_IMODE(mode) == 0o755, (
                f"Expected a regular executable with mode 0755 in the VSIX, got mode {mode:o}"
            )
            binary.chmod(stat.S_IMODE(mode))
        smoke_server(binary, target)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Verify a native or universal Egglog VSIX")
    parser.add_argument("path", type=Path)
    parser.add_argument("--target")
    parser.add_argument("--binary", type=Path, help="Native server before packaging")
    args = parser.parse_args()
    if bool(args.target) != bool(args.binary):
        parser.error("--target and --binary must be supplied together")
    verify_vsix(args.path, args.target, args.binary)
