"""Tests for the layer check. Run with `python3 -m unittest discover checks`."""

import unittest
from pathlib import Path

from run import find_violations, path_matches

ROOT = Path("/repo")

CONFIG = {
    "ignore": ["crates/platform/workspace_hack"],
    "layer": [
        {"name": "db", "paths": ["crates/gyre_db/*"], "may_depend_on": ["db"]},
        {
            "name": "core",
            "paths": ["crates/*/*/core"],
            "may_depend_on": ["core"],
            "forbid_packages": ["axum", "sqlx"],
        },
        {"name": "inbound", "paths": ["crates/*/*/inbound"], "may_depend_on": ["core"]},
        {
            "name": "outbound",
            "paths": ["crates/*/*/outbound"],
            "may_depend_on": ["core", "db"],
        },
    ],
}


def package(name: str, directory: str, *dependencies: dict) -> dict:
    return {
        "name": name,
        "manifest_path": str(ROOT / directory / "Cargo.toml"),
        "dependencies": list(dependencies),
    }


def dependency(name: str, kind: str | None = None) -> dict:
    return {"name": name, "kind": kind}


NOTES_CORE = package("notes_core", "crates/notes/notes/core", dependency("uuid"))
DB_CLIENT = package("gyre_db_client", "crates/gyre_db/gyre_db_client")
HACK = package("workspace_hack", "crates/platform/workspace_hack", dependency("sqlx"))


def violations(*packages: dict) -> list[str]:
    return find_violations(CONFIG, {"packages": list(packages)}, ROOT)


class PathMatching(unittest.TestCase):
    def test_star_matches_exactly_one_directory(self):
        self.assertTrue(path_matches("crates/*/*/core", "crates/notes/notes/core"))
        self.assertFalse(path_matches("crates/*/*/core", "crates/notes/core"))
        self.assertFalse(path_matches("crates/gyre_db/*", "crates/gyre_db"))


class Layering(unittest.TestCase):
    def test_adapters_depending_inward_pass(self):
        inbound = package(
            "notes_inbound",
            "crates/notes/notes/inbound",
            dependency("notes_core"),
            dependency("axum"),
            dependency("workspace_hack"),
        )
        outbound = package(
            "notes_outbound",
            "crates/notes/notes/outbound",
            dependency("notes_core"),
            dependency("gyre_db_client"),
            dependency("sqlx"),
        )

        self.assertEqual(violations(NOTES_CORE, DB_CLIENT, HACK, inbound, outbound), [])

    def test_core_depending_on_a_forbidden_package_fails(self):
        core = package("notes_core", "crates/notes/notes/core", dependency("sqlx"))

        self.assertEqual(
            violations(core),
            ["notes_core (core) depends on sqlx, which the core layer forbids"],
        )

    def test_core_depending_on_an_adapter_fails(self):
        outbound = package("notes_outbound", "crates/notes/notes/outbound")
        core = package(
            "notes_core", "crates/notes/notes/core", dependency("notes_outbound")
        )

        self.assertEqual(
            violations(core, outbound),
            [
                "notes_core (core) depends on notes_outbound (outbound); "
                "core may depend only on: core"
            ],
        )

    def test_inbound_depending_on_outbound_fails(self):
        outbound = package("notes_outbound", "crates/notes/notes/outbound")
        inbound = package(
            "notes_inbound", "crates/notes/notes/inbound", dependency("notes_outbound")
        )

        self.assertEqual(len(violations(NOTES_CORE, inbound, outbound)), 1)

    def test_dev_dependencies_are_exempt(self):
        inbound = package(
            "notes_inbound",
            "crates/notes/notes/inbound",
            dependency("notes_outbound", kind="dev"),
        )
        outbound = package("notes_outbound", "crates/notes/notes/outbound")

        self.assertEqual(violations(inbound, outbound), [])

    def test_a_crate_outside_every_layer_fails(self):
        stray = package("stray", "crates/stray")

        self.assertEqual(
            violations(stray),
            ["stray (crates/stray) matches no layer in .config/layers.toml"],
        )


if __name__ == "__main__":
    unittest.main()
