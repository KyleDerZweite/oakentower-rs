"""Print the slowest tests of a nextest JUnit report as a Markdown table."""

import sys
import xml.etree.ElementTree as ET

LIMIT = 10


def main() -> None:
    cases = ET.parse(sys.argv[1]).getroot().iter("testcase")
    timed = sorted(
        ((float(case.get("time", 0)), case.get("classname"), case.get("name")) for case in cases),
        reverse=True,
    )
    print(f"### Slowest of {len(timed)} tests\n")
    print("| Time | Binary | Test |")
    print("| ---: | --- | --- |")
    for seconds, binary, name in timed[:LIMIT]:
        print(f"| {seconds:.2f} s | `{binary}` | `{name}` |")


if __name__ == "__main__":
    main()
