"""doc_xml.py LOG XML: what `cargo test --doc` printed, as the xml that compare.py reads.

Exit 1 if no example ran: then the log says nothing."""
import re, sys
import xml.etree.ElementTree as ET

log = open(sys.argv[1], encoding="utf-8", errors="replace").read()
found = re.findall(r"^test (.+?) \.\.\. (ok|FAILED|ignored)\b", log, re.M)
said = {name: text for name, text in re.findall(r"^---- (.+?) stdout ----\n(.*?)(?=^---- |^failures:|\Z)", log, re.M | re.S)}
suite = ET.SubElement(ET.Element("testsuites"), "testsuite", name="docs")
ran = 0
for name, result in found:
    if result == "ignored":
        continue
    ran += 1
    case = ET.SubElement(suite, "testcase", name=name, time="0")
    if result == "FAILED":
        text = re.sub(r"[^\t\n\x20-\ud7ff\ue000-\ufffd]", "?", said.get(name, ""))
        ET.SubElement(case, "failure", type="fail").text = text
root = ET.Element("testsuites")
root.append(suite)
ET.ElementTree(root).write(sys.argv[2])
print(f"{ran} examples")
sys.exit(0 if ran else 1)
