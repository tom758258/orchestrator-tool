"""Focused checks for the generated Desktop and CLI offline Help."""

import tempfile
import unittest
from pathlib import Path
from unittest import mock

import generate_help

from generate_help import (
    LOCALES, TOPICS, Links, filename, generate,
    lightweight_markdown, render, sidebar, slice_chapters, source_parts,
)


class HelpGenerationTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        from generate_help import ROOT
        cls.template = (ROOT / "docs/help/template.html").read_text(encoding="utf-8")

    def test_bilingual_chapters_are_complete_and_renderable(self):
        for lang in LOCALES:
            with self.subTest(lang=lang):
                intro, landing, chapters = source_parts(lang)
                self.assertEqual(len(chapters), len(TOPICS))
                self.assertTrue(intro.startswith("# "))
                self.assertIn("Guide Chapters" if lang == "en" else "使用指南章節", landing)
                for stem in ("steps/serial", "guide/background-streaming"):
                    chapter = next(i for i, topic in enumerate(TOPICS) if topic[0] == stem)
                    self.assertIn(f"]({filename('steps/background', lang)})", chapters[chapter])
                main, fragments = slice_chapters(intro, chapters)
                self.assertIn("<h1 ", main)
                self.assertEqual(len(fragments), len(chapters))
                self.assertTrue(all(fragment.startswith("<h2 ") for fragment in fragments))
                for stem, _, _ in TOPICS:
                    suffix = ".zh-TW.md" if lang == "zh-TW" else ".md"
                    self.assertIn(f"]({stem}{suffix})", landing)

    def test_local_links_and_language_are_validated(self):
        for lang in LOCALES:
            with self.subTest(lang=lang):
                navigation = sidebar(lang, "index")
                self.assertIn(filename("desktop", lang), navigation)
                self.assertNotIn("hreflang", navigation)
                self.assertNotIn("help-languages", navigation)
                sample = render(self.template, lang, "Guide", '<h1 id="topic">Topic</h1>', navigation)
                links = Links({filename("desktop", lang)})
                # Topic navigation intentionally points to more pages; test the isolated page.
                isolated = render(self.template, lang, "Guide", '<h1 id="topic">Topic</h1>', "")
                links.feed(isolated)
                links.verify(lang)
                self.assertIn('id="toc"', sample)

        for bad in (
            '<a href="missing.html">Bad</a>',
            '<a href="../README.md">Local Markdown</a>',
            '<a href="file:///tmp/private">File</a>',
        ):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                links = Links({"desktop.html"})
                links.feed(render(self.template, "en", "Guide", bad, ""))

    def test_landing_and_cli_markdown_features(self):
        tick = chr(96) * 3
        sample = (
            "# Guide\n\n"
            "| Program | Purpose |\n| --- | --- |\n| tool.exe | CLI |\n\n"
            "- [Details](guide/getting-started.md)\n\n"
            + tick + "powershell\n.\\tool.exe --help\n" + tick
        )
        html = lightweight_markdown(sample, "en")
        self.assertIn("<table>", html)
        self.assertIn('href="guide-getting-started.html"', html)
        self.assertIn('class="language-powershell"', html)

    def test_offline_bundle_is_complete_for_both_locales(self):
        with tempfile.TemporaryDirectory(prefix="orchestrator-help-test-") as tmp:
            base = Path(tmp)
            desktop, cli = base / "desktop", base / "cli"
            generate(desktop, cli)
            self.assertEqual(len(list(desktop.glob("*.html"))), len(LOCALES) * (1 + len(TOPICS)))
            self.assertEqual(len(list(cli.glob("*.html"))), 2)
            self.assertTrue((desktop / "help.css").is_file())
            self.assertTrue((cli / "help.css").is_file())
            for lang in LOCALES:
                name = filename("desktop", lang)
                page = (desktop / name).read_text(encoding="utf-8")
                self.assertIn('<html lang="' + lang + '">', page)
                self.assertNotIn("help-languages", page)
                self.assertIn("help-page", page)
                self.assertIn("theme", page)


class CommandLineTests(unittest.TestCase):
    def count_files(self, base):
        return sum(1 for path in base.rglob("*") if path.is_file())

    def test_default_and_output_dir_generate_preview_only(self):
        with tempfile.TemporaryDirectory(prefix="orchestrator-help-cli-") as tmp:
            root = Path(tmp)
            with mock.patch.object(generate_help, "PREVIEW", root / ".tmp_tests/generated_help"):
                generate_help.main([])
            preview = root / ".tmp_tests/generated_help"
            self.assertEqual(self.count_files(preview), len(LOCALES) * (2 + len(TOPICS)) + 2)
            self.assertEqual(len(list((preview / "desktop").glob("*.html"))), len(LOCALES) * (1 + len(TOPICS)))
            self.assertEqual(len(list((preview / "cli").glob("*.html"))), 2)
            # A stale page from an earlier run must not survive regeneration.
            stale = preview / "desktop" / "stale.html"
            stale.write_text("stale", encoding="utf-8")
            with mock.patch.object(generate_help, "PREVIEW", root / ".tmp_tests/generated_help"):
                generate_help.main([])
            self.assertFalse(stale.exists())
            self.assertEqual(self.count_files(preview), len(LOCALES) * (2 + len(TOPICS)) + 2)

            spaced = root / "output dir"
            generate_help.main(["--output-dir", str(spaced)])
            self.assertEqual(self.count_files(spaced), len(LOCALES) * (2 + len(TOPICS)) + 2)

    def test_output_dir_preserves_existing_files(self):
        with tempfile.TemporaryDirectory(prefix="orchestrator-help-cli-") as tmp:
            base = Path(tmp)
            note = base / "desktop" / "src" / "important.txt"
            note.parent.mkdir(parents=True)
            note.write_text("keep", encoding="utf-8")
            keep = base / "cli" / "keep.txt"
            keep.parent.mkdir(parents=True)
            keep.write_text("keep", encoding="utf-8")
            generate_help.main(["--output-dir", str(base)])
            self.assertEqual(note.read_text(encoding="utf-8"), "keep")
            self.assertEqual(keep.read_text(encoding="utf-8"), "keep")
            self.assertEqual(len(list((base / "desktop").glob("*.html"))), len(LOCALES) * (1 + len(TOPICS)))

    def test_failed_preview_keeps_previous_output(self):
        with tempfile.TemporaryDirectory(prefix="orchestrator-help-cli-") as tmp:
            preview = Path(tmp) / ".tmp_tests/generated_help"
            with mock.patch.object(generate_help, "PREVIEW", preview):
                generate_help.main([])
                before = {
                    path.relative_to(preview): path.read_bytes()
                    for path in preview.rglob("*") if path.is_file()
                }
                with mock.patch.object(
                    generate_help, "generate", side_effect=ValueError("boom")
                ):
                    with self.assertRaises(SystemExit) as caught:
                        generate_help.main([])
                self.assertEqual(caught.exception.code, 1)
                after = {
                    path.relative_to(preview): path.read_bytes()
                    for path in preview.rglob("*") if path.is_file()
                }
            self.assertEqual(after, before)

    def test_symlinked_preview_target_is_preserved(self):
        with tempfile.TemporaryDirectory(prefix="orchestrator-help-cli-") as tmp:
            root = Path(tmp)
            for link_parent in (False, True):
                with self.subTest(link_parent=link_parent):
                    target = root / ("target-parent" if link_parent else "target")
                    note = target / "generated_help" / "desktop" / "src" / "important.txt" \
                        if link_parent else target / "desktop" / "src" / "important.txt"
                    note.parent.mkdir(parents=True)
                    note.write_text("keep", encoding="utf-8")
                    keep = note.parents[2] / "cli" / "keep.txt"
                    keep.parent.mkdir(parents=True)
                    keep.write_text("keep", encoding="utf-8")
                    preview_parent = root / ("linked-parent" if link_parent else "plain")
                    preview_parent.mkdir()
                    if link_parent:
                        (preview_parent / ".tmp_tests").symlink_to(
                            target, target_is_directory=True)
                    else:
                        (preview_parent / ".tmp_tests").mkdir()
                        (preview_parent / ".tmp_tests" / "generated_help").symlink_to(
                            target, target_is_directory=True)
                    preview = preview_parent / ".tmp_tests" / "generated_help"
                    with mock.patch.object(generate_help, "PREVIEW", preview):
                        generate_help.main([])
                    self.assertEqual(note.read_text(encoding="utf-8"), "keep")
                    self.assertEqual(keep.read_text(encoding="utf-8"), "keep")

    def test_write_updates_tracked_locations(self):
        with tempfile.TemporaryDirectory(prefix="orchestrator-help-cli-") as tmp:
            base = Path(tmp)
            desktop, cli = base / "desktop", base / "cli"
            with mock.patch.object(generate_help, "DESKTOP", desktop), \
                    mock.patch.object(generate_help, "CLI", cli):
                generate_help.main(["--write"])
                generate_help.main(["--check"])
            self.assertEqual(len(list(desktop.glob("*.html"))), len(LOCALES) * (1 + len(TOPICS)))
            self.assertEqual(len(list(cli.glob("*.html"))), 2)

    def test_check_rejects_out_of_sync_help(self):
        with tempfile.TemporaryDirectory(prefix="orchestrator-help-cli-") as tmp:
            base = Path(tmp)
            desktop, cli = base / "desktop", base / "cli"
            desktop.mkdir()
            cli.mkdir()
            with mock.patch.object(generate_help, "DESKTOP", desktop), \
                    mock.patch.object(generate_help, "CLI", cli):
                with self.assertRaises(SystemExit) as caught:
                    generate_help.main(["--check"])
            self.assertEqual(caught.exception.code, 1)

    def test_operations_are_mutually_exclusive(self):
        for argv in (
            ["--write", "--check"],
            ["--write", "--output-dir", "somewhere"],
            ["--check", "--output-dir", "somewhere"],
        ):
            with self.subTest(argv=argv), self.assertRaises(SystemExit) as caught:
                generate_help.main(argv)
            self.assertEqual(caught.exception.code, 2)


if __name__ == "__main__":
    unittest.main()
