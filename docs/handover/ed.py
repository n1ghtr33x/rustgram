"""Exact replacements that keep the line ends of a file."""
import sys, io
ROOT = ""  # run from the root of the repository
def edit(name, *pairs):
    path = ROOT + name.replace("/", "\\")
    raw = open(path, "rb").read().decode("utf-8")
    crlf = "\r\n" in raw
    text = raw.replace("\r\n", "\n")
    for i, (old, new) in enumerate(pairs):
        n = text.count(old)
        if n != 1:
            sys.exit(f"{name}: pair {i} found {n} times: {old[:80]!r}")
        text = text.replace(old, new)
    if crlf:
        text = text.replace("\n", "\r\n")
    open(path, "wb").write(text.encode("utf-8"))
    print("ok", name, len(pairs))
def create(name, text):
    open(ROOT + name.replace("/", "\\"), "wb").write(text.lstrip("\n").replace("\r\n", "\n").replace("\n", "\r\n").encode("utf-8"))
    print("made", name)
def strings(ru, en):
    for lang, body in (("ru", ru), ("en", en)):
        path = ROOT + rf"assets\lang\own.{lang}.strings"
        raw = open(path, "rb").read().decode("utf-8")
        end = "" if raw.endswith("\n") else "\r\n"
        raw += end + body.strip("\n").replace("\n", "\r\n") + "\r\n"
        open(path, "wb").write(raw.encode("utf-8"))
    print("strings")
