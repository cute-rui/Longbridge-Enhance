"""Validate the bundled skill against the same protocol as the app."""

from copy import deepcopy
import json
from pathlib import Path
import re
import unittest
from jsonschema import Draft202012Validator

SKILL = Path(".agents/skills/longbridge-enhance")


def validator(name):
    schema = json.loads(Path(f"schemas/{name}.schema.json").read_text())
    Draft202012Validator.check_schema(schema)
    return Draft202012Validator(schema)


class SkillTests(unittest.TestCase):
    def test_skill_metadata_and_resources(self):
        content = (SKILL / "SKILL.md").read_text()
        header, body = content.split("---\n", 2)[1:]
        self.assertEqual(header.splitlines()[0], "name: longbridge-enhance")
        self.assertIn("description: ", header)
        self.assertIn("$longbridge-enhance", (SKILL / "agents/openai.yaml").read_text())
        for doc in [SKILL / "SKILL.md", *(SKILL / "references").glob("*.md")]:
            self.assertNotIn("TODO", doc.read_text())
            for link in re.findall(r"\]\((.*?)\)", doc.read_text()):
                target = (doc.parent / link).resolve()
                self.assertTrue(target.is_relative_to(SKILL.resolve()) and target.is_file())
        for page in (SKILL / "references").glob("*.md"):
            self.assertIn("references/" + page.name, body)

    def test_shared_schemas(self):
        for kind in ("response", "chart", "strategy"):
            source = Path(f"schemas/{kind}.schema.json")
            self.assertEqual(source.read_bytes(), (SKILL / "assets" / source.name).read_bytes())
            validator(kind)

    def test_strategy_cannot_request_execution_or_look_ahead(self):
        schema = validator("strategy")
        draft = json.loads(Path("strategies/vix_risk_control.json").read_text())
        schema.validate(draft)
        for key, value in [("mode", "live"), ("enabled", True), ("exec", "demo")]:
            self.assertFalse(schema.is_valid({**draft, key: value}))
        future = deepcopy(draft)
        future["indicators"]["ma60"]["period"] = -2
        self.assertFalse(schema.is_valid(future))

    def test_structured_outputs_have_no_execution_or_account_values(self):
        block = dict(kind="CALCULATION", component="metric", dataset="risk.drawdown", comment="")
        valid = dict(snapshot="synthetic", blocks=[block])
        schema = validator("response")
        schema.validate(valid)
        for key, value in [("amount", 42), ("dataset", "trade.submit_order"), ("component", "html")]:
            self.assertFalse(schema.is_valid({**valid, "blocks": [{**block, key: value}]}))
