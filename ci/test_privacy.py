from pathlib import Path
import unittest

from privacy import violations


class PrivacyTests(unittest.TestCase):
    def test_rejects_identifiers_and_local_context(self):
        samples = [
            "demo" + "@example.invalid",
            "/home" + "/demo-user/config",
            "C:" + r"\Users\demo-user\data",
            "account_id" + " = DEMO-ONLY",
            "下午好" + "，示例用户",
            '{"refresh_token"' + ': "example"}',
        ]
        for index, sample in enumerate(samples):
            with self.subTest(index=index):
                self.assertTrue(violations(Path("fixture.md"), sample.encode()))

    def test_rejects_private_formats_and_disguised_binaries(self):
        self.assertTrue(violations(Path("fixture.sqlite"), b""))
        self.assertTrue(violations(Path("fixture.md"), b"\x00"))
        self.assertTrue(violations(Path("fixture.md"), b"\xff"))

    def test_parses_plan_examples(self):
        example = b'```json\n{"type":"demo"}\n```'
        self.assertEqual(violations(Path("PLAN.md"), example), [])
        self.assertTrue(violations(Path("PLAN.md"), example.replace(b"}", b",")))


if __name__ == "__main__":
    unittest.main()
