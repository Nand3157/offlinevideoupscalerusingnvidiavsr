"""Print the changelog section for a GitHub release tag."""
import re
import sys
from pathlib import Path


def main() -> int:
    if len(sys.argv) != 2:
        print("Usage: python scripts/release_notes.py <tag>", file=sys.stderr)
        return 2
    tag = sys.argv[1]
    version = tag[1:] if re.fullmatch(r"v\d+\.\d+\.\d+", tag) else tag
    changelog = (Path(__file__).resolve().parent.parent / "CHANGELOG.md").read_text(encoding="utf-8")
    sections = re.split(r"(?m)^## \[([^\]]+)\][^\n]*\n", changelog)
    for heading, body in zip(sections[1::2], sections[2::2]):
        if heading == version and body.strip():
            print(body.strip())
            return 0
    print(f"No changelog entry for {tag}", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main())
