#!/usr/bin/env python3
"""Check that workspace crates respect the layers in `.config/layers.toml`.

Run from anywhere in the repository: `python3 checks/run.py`. Exits non-zero
and prints one line per violation when a crate sits outside every layer,
depends on a layer it may not, or depends on a forbidden third-party crate.
"""

from __future__ import annotations

import json
import subprocess
import sys
import tomllib
from fnmatch import fnmatchcase
from pathlib import Path, PurePosixPath

REPO_ROOT = Path(__file__).resolve().parent.parent
LAYERS_FILE = REPO_ROOT / ".config" / "layers.toml"


def path_matches(pattern: str, path: str) -> bool:
    """Match `path` against `pattern`, where `*` stays inside one directory."""
    pattern_parts = PurePosixPath(pattern).parts
    path_parts = PurePosixPath(path).parts

    if len(pattern_parts) != len(path_parts):
        return False

    return all(fnmatchcase(part, glob) for part, glob in zip(path_parts, pattern_parts))


def layer_of(crate_dir: str, layers: list[dict]) -> str | None:
    """The name of the first layer whose paths match `crate_dir`."""
    for layer in layers:
        if any(path_matches(pattern, crate_dir) for pattern in layer["paths"]):
            return layer["name"]

    return None


def find_violations(config: dict, metadata: dict, repo_root: Path) -> list[str]:
    """Every layering violation among the workspace packages in `metadata`."""
    layers = config["layer"]
    layers_by_name = {layer["name"]: layer for layer in layers}
    ignored_dirs = set(config.get("ignore", []))

    def crate_dir(manifest_path: str) -> str:
        return Path(manifest_path).parent.relative_to(repo_root).as_posix()

    dir_by_package = {
        package["name"]: crate_dir(package["manifest_path"])
        for package in metadata["packages"]
    }

    violations = []

    for package in sorted(metadata["packages"], key=lambda package: package["name"]):
        name = package["name"]
        directory = dir_by_package[name]

        if directory in ignored_dirs:
            continue

        layer_name = layer_of(directory, layers)

        if layer_name is None:
            violations.append(
                f"{name} ({directory}) matches no layer in .config/layers.toml"
            )
            continue

        layer = layers_by_name[layer_name]
        allowed_layers = set(layer["may_depend_on"])
        forbidden_packages = set(layer.get("forbid_packages", []))

        for dependency in package["dependencies"]:
            # Tests may wire real adapters together.
            if dependency.get("kind") == "dev":
                continue

            dependency_name = dependency["name"]
            dependency_dir = dir_by_package.get(dependency_name)

            # Not a workspace crate: only the forbidden list applies.
            if dependency_dir is None:
                if dependency_name in forbidden_packages:
                    violations.append(
                        f"{name} ({layer_name}) depends on {dependency_name}, "
                        f"which the {layer_name} layer forbids"
                    )
                continue

            if dependency_dir in ignored_dirs:
                continue

            dependency_layer = layer_of(dependency_dir, layers)

            if dependency_layer not in allowed_layers:
                violations.append(
                    f"{name} ({layer_name}) depends on {dependency_name} "
                    f"({dependency_layer}); {layer_name} may depend only on: "
                    f"{', '.join(sorted(allowed_layers))}"
                )

    return violations


def main() -> int:
    config = tomllib.loads(LAYERS_FILE.read_text())
    metadata = json.loads(
        subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--no-deps"],
            cwd=REPO_ROOT,
            check=True,
            capture_output=True,
            text=True,
        ).stdout
    )

    violations = find_violations(config, metadata, REPO_ROOT)

    for violation in violations:
        print(f"layers: {violation}", file=sys.stderr)

    if violations:
        return 1

    print(f"layers: {len(metadata['packages'])} crates checked, no violations")
    return 0


if __name__ == "__main__":
    sys.exit(main())
