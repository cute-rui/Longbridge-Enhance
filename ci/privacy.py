"""Repository policy for text sources and synthetic examples. Run on CI only."""

import json
from pathlib import Path
import re
import subprocess
import sys

SOURCE_TYPES = {".md", ".rs", ".py", ".tsx", ".ts", ".toml", ".json", ".yaml", ".yml"}
SPECIAL_NAMES = {"Cargo.lock", ".gitignore", ".gitattributes"}
RULES = {
    "user directory": re.compile(
        r"(?i)(?:/(?:users|home|root)/|[a-z]:[\\/]+users[\\/]+)[^/\\\s]+"
    ),
    "email address": re.compile(r"[\w.+-]+@[\w.-]+\.[a-zA-Z]{2,}"),
    "account identifier": re.compile(
        r"""(?i)(?:account[ _-]?(?:id|no|number)|user[ _-]?id|账户号|账号|客户号)"""
        r"""["']?\s*[:=：]\s*["']?[\w-]{4,}"""
    ),
    "personal greeting": re.compile(r"(?:早上好|上午好|下午好|晚上好)[，,]\s*\w+"),
    "local session": re.compile(
        r"(?:本机|本地)(?:账户.{0,20}(?:权限|具有)| CLI 已确认)|实测(?:状态)|实际(?:查询).{0,40}返回"
    ),
    "sensitive field": re.compile(
        r"""(?i)["'](?:access_token|refresh_token|app_secret|api_key|password)["']\s*:"""
    ),
}


def violations(path: Path, content: bytes) -> list[str]:
    problems = []
    if (path.as_posix() != "ci/install-nsh.sh" and path.name not in SPECIAL_NAMES
            and path.suffix.lower() not in SOURCE_TYPES):
        problems.append("unsupported file type")
    try:
        text = content.decode("utf-8")
    except UnicodeDecodeError:
        return problems + ["non-text content"]
    if "\0" in text:
        problems.append("binary content")
    for category, pattern in RULES.items():
        if pattern.search(text) or pattern.search(path.as_posix()):
            problems.append(category)
    if path.suffix == ".json":
        try:
            json.loads(text)
        except ValueError:
            problems.append("invalid JSON")
    if path.name == "PLAN.md":
        snippets = re.findall(r"^```json\n(.*?)^```", text, re.M | re.S)
        if not snippets:
            problems.append("missing JSON examples")
        for snippet in snippets:
            try:
                json.loads(snippet)
            except ValueError:
                problems.append("invalid JSON example")
    return problems


def main() -> int:
    ignored = subprocess.check_output(["git", "ls-files", "-ci", "--exclude-standard", "-z"])
    if ignored:
        print("Tracked files match local-only ignore rules.")
        return 1
    files = subprocess.check_output(["git", "ls-files", "-z"]).split(b"\0")
    count = 0
    for index, name in enumerate(filter(None, files), 1):
        path = Path(name.decode("utf-8"))
        if path.is_symlink() or not path.is_file():
            print(f"Entry {index}: only regular files are allowed.")
            return 1
        for issue in violations(path, path.read_bytes()):
            # git ls-files order is reproducible. Never echo a private path or line.
            print(f"Entry {index}: {issue}")
            count += 1
    return int(count > 0)


if __name__ == "__main__":
    sys.exit(main())
