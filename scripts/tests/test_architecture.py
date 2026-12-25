"""Exercise guard inputs that occur in analyzer and core module imports."""
import importlib.util
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location("architecture", Path(__file__).resolve().parents[1] / "check_architecture.py")
architecture = importlib.util.module_from_spec(spec)
spec.loader.exec_module(architecture)


class ArchitectureGuardTests(unittest.TestCase):
    def test_grouped_module_imports_expose_cycles(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "left.rs").write_text("use crate::{right::item};\n")
            (root / "right.rs").write_text("use crate::left::other;\n")
            edges = architecture.dependency_edges(root)
            self.assertIn("left", architecture.reachable(edges, "left"))
            self.assertIn("right", architecture.reachable(edges, "right"))

    def test_facade_imports_point_to_owned_types_without_false_cycle(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "model.rs").write_text("pub struct Evidence;\n")
            (root / "consumer.rs").write_text("use crate::{Evidence};\n")
            edges = architecture.dependency_edges(root)
            self.assertEqual(edges["consumer"], {"model"})
            self.assertEqual(architecture.reachable(edges, "model"), set())
