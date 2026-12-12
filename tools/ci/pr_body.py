#!/usr/bin/env python3
"""A pull request's description and file list against what review kept asking for.

    python3 tools/ci/pr_body.py --event "$GITHUB_EVENT_PATH" --files-from <file>

  * pr-verified: the description has a `Verified:` line (how the change was run for real) and a
    `Not verified:` line (what wasn't: a system, a setup; "nothing left" is an answer).
  * pr-roadmap: a change users see (the app's crates, the browser add-on, the Android app; not
    their tests, examples or docs) moves its item in ROADMAP.md, or the description says why not
    in a line `Roadmap: none (<why>)`.
  * pr-changelog: the same for the changelog: an entry of its own in changes/ (`changes/<branch>.md`,
    tools/release/changelog.py; or a CHANGELOG.md edit, as a release's), or `Changelog: none
    (<why>)`; a warning only (many internal fixes have nothing to tell users).
  * pr-screenshots: a change to what people see (the interface's text, a window's painting, the
    add-on's popup, the website's pages, the Android screens; `visible()` says which files) shows
    it: the description embeds at least one image (an `![..](..)` or `<img src=..>` from the
    `pr-shots` branch or GitHub's own uploads), or says why not in a line `Screenshots: none
    (<why>)`.
  * pr-feature-issue: a new feature (a `changes/*.md` entry under `### Added`) from anyone but
    the maintainer, MDM's own agents and the dependency bots links the issue where its design
    was agreed, as a full `https://github.com/anefzaoui/misterdownloadmanager/issues/N` address
    in the entry or in the description (`#N` can't be told from a pull request offline).
  * pr-private-path: the description holds no local private path (the patterns of
    lint_rules.py's private-path rule, which reads the same file beside this one).
  * pr-refs: an agent's pull request (its description ends with Claude Code's footer) names
    issues with `Refs #N`, never GitHub's closing words (`Fixes #N`, `Closes #N`, `Resolves #N`
    and their forms), which close the issue at the merge, before the maintainer has checked the
    fix with the reporter; the maintainer closes issues himself after merging, with a note.

A pull request from this repository's own branches fails on the first two; one from a fork is
only warned on those (and on the changelog), but fails on pr-screenshots and pr-feature-issue as
well: forks are exactly where they were skipped, with a note (a maintainer finishes its description before
merging); a bot's (the dependency updates) is skipped, but not MDM's own agents' (`mdm-*[bot]`),
which are checked like anyone's. CI runs the BASE branch's copy of this file
(.github/workflows/pr-description.yml): a pull request can't loosen the check that judges it.
It reads the event's JSON and the file list only, never the pull request's code.
Standard library only. Tests: tools/ci/tests/test_pr_body.py.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
from dataclasses import dataclass

# lint_rules.py beside this file (CI copies both from the base branch; `python -I` leaves the
# script's own folder off the path).
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from lint_rules import private_paths  # noqa: E402

VERIFIED = re.compile(r"(?mi)^\W*Verified:[ \t]*\S")
NOT_VERIFIED = re.compile(r"(?mi)^\W*Not verified:[ \t]*\S")
NO_ROADMAP = re.compile(r"(?mi)^\W*Roadmap:\s*none\s*\(\s*[^)\s][^)]*\)")
NO_CHANGELOG = re.compile(r"(?mi)^\W*Changelog:\s*none\s*\(\s*[^)\s][^)]*\)")

# The changelog's entries: one file per change directly in changes/ (its README.md isn't one).
FRAGMENT = re.compile(r"^changes/(?!README\.md$)[^/]+\.md$")

# GitHub's closing keywords, then an issue in any of the forms GitHub links: #N, owner/repo#N,
# or the issue's address.
CLOSING = re.compile(
    r"(?i)\b(?:close[sd]?|fix(?:e[sd])?|resolve[sd]?)\b:?[ \t]+"
    r"(?:[\w.-]+/[\w.-]+#\d+|#\d+|https://github\.com/[\w.-]+/[\w.-]+/issues/\d+)")
AGENT_FOOTER = re.compile(r"Generated with \[Claude Code\]")

USER_FACING = re.compile(r"^(?:crates|extension|android)/")
NOT_USER_FACING = re.compile(
    r"(?:^|/)(?:tests?|benches|examples|fixtures)/|(?:^|/)tests\.rs$|_tests?\.rs$|\.md$"
    r"|^crates/labserver/|^extension/_locales/|^android/gradle/|(?:^|/)Cargo\.toml$")


NO_SHOTS = re.compile(r"(?mi)^\W*Screenshots:\s*none\s*\(\s*([^)\s][^)]*)\)")
# An image embedded from where this repository keeps its pull requests' pictures (the `pr-shots`
# branch), or from GitHub's own uploads (a picture dropped into the description).
SHOT_HOSTS = (r"https://raw\.githubusercontent\.com/anefzaoui/misterdownloadmanager/pr-shots/"
              r"|https://github\.com/user-attachments/"
              r"|https://user-images\.githubusercontent\.com/")
SHOT = re.compile(r"(?i)!\[[^\]]*\]\(\s*<?(?:" + SHOT_HOSTS + r")"
                  r"|<img\b[^>]*?\bsrc\s*=\s*[\"']?(?:" + SHOT_HOSTS + r")")
# A reason that says nothing doesn't excuse missing pictures.
EMPTY_REASONS = {"n/a", "na", "none", "no", "nothing", "todo", "tbd", "why", "reason", "-", "..."}

# What people see, from the changed files alone. Strict for the app (one pixel counts, the owner's
# rule): every source file of the app crate (crates/app/src, which paints every window), interface
# text (i18n/en.tsv), the add-on's pages, the website's pages and the Android screens. Tests, docs,
# generated catalogs (i18n/po, the other languages' i18n/*.tsv, extension/_locales) and CI never
# count. A change there with truly nothing on screen says why: `Screenshots: none (<why>)`.
APP_PAINTING = re.compile(r"^crates/app/src/.+\.rs$")
EXTENSION_PAGES = re.compile(r"^extension/(?:popup|options)[^/]*\.(?:html|css)$")
WEBSITE_PAGES = re.compile(r"^website/(?!vendor/)(?:[^/]+/)*[^/]+\.(?:html|css)$")
# Android: layouts, drawables, colours, strings and animations, and the screens' code.
ANDROID_SCREENS = re.compile(
    r"^android/app/src/main/(?:res/(?!xml/)[^/]+/[^/]+\.xml"
    r"|java/.+/(?:[A-Za-z]*Activity|[A-Za-z]*Ui|Browser|BrowserTabs|Picker)\.kt)$")


ISSUE_LINK = re.compile(r"https://github\.com/anefzaoui/misterdownloadmanager/issues/\d+")
ADDED = re.compile(r"(?m)^###[ \t]+Added[ \t]*$")
# Who may add a feature without an issue first: the maintainer, MDM's own agents (their issue
# is in the description they write) and the dependency updates.
NO_ISSUE_NEEDED = {"anefzaoui", "mdm-fixer[bot]", "mdm-reviewer[bot]", "mdm-triager[bot]",
                   "dependabot[bot]"}


@dataclass(frozen=True)
class Result:
    rule: str
    level: str  # "error", "warning" or "notice"
    message: str


def user_facing(files: list[str]) -> list[str]:
    return [f for f in files if USER_FACING.match(f) and not NOT_USER_FACING.search(f)]


def visible(files: list[str]) -> list[str]:
    """The changed files that change what people see (see APP_PAINTING's comment)."""
    return [f for f in files
            if f == "i18n/en.tsv" or EXTENSION_PAGES.match(f) or WEBSITE_PAGES.match(f)
            or ANDROID_SCREENS.match(f)
            or (APP_PAINTING.match(f) and not NOT_USER_FACING.search(f))]


def has_screenshots(body: str) -> bool:
    if SHOT.search(body):
        return True
    m = NO_SHOTS.search(body)
    if not m:
        return False
    reason = m.group(1).strip().strip(".").lower()
    return reason not in EMPTY_REASONS and len(reason.split()) >= 2


def has_changelog_entry(files: list[str]) -> bool:
    return "CHANGELOG.md" in files or any(FRAGMENT.match(f) for f in files)


def read_fragment(root: str, path: str) -> str:
    """A changelog entry of the pull request's merge commit; "" when gone or unreadable."""
    try:
        with open(os.path.join(root, path), encoding="utf-8") as f:
            return f.read()
    except OSError:
        return ""


def check(event: dict, files: list[str], read=lambda path: "") -> list[Result]:
    pr = event.get("pull_request") or {}
    body = pr.get("body") or ""
    user = pr.get("user") or {}
    login = user.get("login") or ""
    own_agent = login.startswith("mdm-") and login.endswith("[bot]")
    if not own_agent and (user.get("type") == "Bot" or login.endswith("[bot]")):
        return [Result("pr-body", "notice", f"{login}'s pull request: not checked (a bot's)")]
    repo = (event.get("repository") or {}).get("full_name")
    head_repo = ((pr.get("head") or {}).get("repo") or {}).get("full_name")
    fork = head_repo != repo
    strict = "warning" if fork else "error"
    out: list[Result] = []

    missing = [w for w, rx in (("Verified:", VERIFIED), ("Not verified:", NOT_VERIFIED))
               if not rx.search(body)]
    if missing:
        out.append(Result(
            "pr-verified", strict,
            f"the description has no {' and no '.join(f'`{m}`' for m in missing)} line. Why: a "
            "change is merged on evidence, and the description says how it was run for real and "
            "what wasn't checked. Fix: add `Verified: <how: real window, browser e2e, Linux test "
            "machine, tests only>` and `Not verified: <what wasn't>` lines (\"nothing left\" is "
            "an answer)."))

    seen = user_facing(files)
    if seen:
        sample = ", ".join(seen[:3]) + (f" and {len(seen) - 3} more" if len(seen) > 3 else "")
        if "ROADMAP.md" not in files and not NO_ROADMAP.search(body):
            out.append(Result(
                "pr-roadmap", strict,
                f"a change users see ({sample}) leaves ROADMAP.md alone. Why: the roadmap is the "
                "public list of what is done and coming, and every such change moves its item. "
                "Fix: add or move its ROADMAP.md line, or say why not in a description line "
                "`Roadmap: none (<why>)`."))
        if not has_changelog_entry(files) and not NO_CHANGELOG.search(body):
            out.append(Result(
                "pr-changelog", "warning",
                f"a change users see ({sample}) adds no changelog entry. Why: the changelog "
                "tells users what changed in their release. Fix: add a file changes/<branch>.md "
                "with its section's heading and the entry in public-safe words (`python "
                "tools/release/changelog.py new <Section>`; CONTRIBUTING.md), or say why not in "
                "a description line `Changelog: none (<why>)`."))
    shown = visible(files)
    if shown and not has_screenshots(body):
        sample = ", ".join(shown[:3]) + (f" and {len(shown) - 3} more" if len(shown) > 3 else "")
        out.append(Result(
            "pr-screenshots", "error",
            f"the change shows people something new ({sample}) and the description has no "
            "screenshot. Why: review checks what changed on screen, and a picture is the "
            "quickest proof. Fix: show each changed window or page, before and after, in light "
            "and dark, in a long language (de) and right to left (ar), phone width for the "
            "website: tools/shots/README.md says how to take them, CONTRIBUTING.md#screenshots how to show them; push them to the `pr-shots` "
            "branch as `<pr number>/<name>.png` and embed them as "
            "`![what it shows](https://raw.githubusercontent.com/anefzaoui/"
            "misterdownloadmanager/pr-shots/<pr number>/<name>.png)`, or drop the images into "
            "the description box on GitHub. A change with nothing to see (a text only the "
            "logs show, a hidden setting) says so in a line `Screenshots: none (<why>)`."))
    if login.lower() not in NO_ISSUE_NEEDED and not ISSUE_LINK.search(body):
        added = [f for f in files if FRAGMENT.match(f) and ADDED.search(read(f))
                 and not ISSUE_LINK.search(read(f))]
        if added:
            out.append(Result(
                "pr-feature-issue", "error",
                f"a new feature ({', '.join(added[:3])}, under `### Added`) links no issue. Why: "
                "a new feature needs an issue where its design was agreed first. Fix: open one "
                "(or use the one the maintainer agreed it in) and link it as a full address, "
                "`https://github.com/anefzaoui/misterdownloadmanager/issues/<N>`, in the entry "
                "or in the description. Only the full /issues/ address counts: `#N` can't be "
                "told from a pull request's number here."))
    private = [(n, kinds) for n, line in enumerate(body.splitlines(), 1)
               if (kinds := private_paths(line))]
    if private:
        where = ", ".join(f"line {n} ({', '.join(k)})" for n, k in private[:5])
        out.append(Result(
            "pr-private-path", strict,
            f"the description holds a local private path: {where}. Why: a pull request is "
            "public, and a path from one computer says how it is set up. Fix: edit the "
            "description to write the path for anyone (%USERPROFILE%, <folder>, a made-up "
            "example user); GitHub keeps the old text in the edit history, so ask a maintainer "
            "if it held anything that must go."))
    if AGENT_FOOTER.search(body):
        closing = [m.group(0) for m in CLOSING.finditer(body)]
        if closing:
            shown = ", ".join(f"`{c}`" for c in closing[:5])
            out.append(Result(
                "pr-refs", strict,
                f"an agent's description uses GitHub's closing words: {shown}. Why: they close "
                "the issue at the merge, before the maintainer has checked the fix with its "
                "reporter. Fix: write `Refs #N` instead; the maintainer closes the issue after "
                "merging, with a note."))
    if fork and any(r.level == "warning" for r in out):
        out.append(Result("pr-body", "notice",
                          "from a fork: these are warnings; a maintainer completes the "
                          "description before merging, or you can edit it now."))
    return out


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--event", default=os.environ.get("GITHUB_EVENT_PATH"),
                    help="the pull_request event's JSON (GITHUB_EVENT_PATH)")
    ap.add_argument("--root", default=".", help="the merge commit's checkout (reads changes/*.md)")
    ap.add_argument("--files-from", required=True, help="the changed files, one per line")
    args = ap.parse_args(argv)
    if not args.event:
        ap.error("--event is required outside GitHub Actions")
    with open(args.event, encoding="utf-8") as f:
        event = json.load(f)
    with open(args.files_from, encoding="utf-8") as f:
        files = [ln.strip() for ln in f if ln.strip()]
    results = check(event, files, lambda path: read_fragment(args.root, path))
    annotate = os.environ.get("GITHUB_ACTIONS") == "true"
    for r in results:
        print(f"{r.level}: [{r.rule}] {r.message}")
        if annotate:
            print(f"::{r.level} title=PR description: {r.rule}::{r.message}")
    errors = sum(r.level == "error" for r in results)
    print(f"PR description: {len(files)} file(s), {len(user_facing(files))} users see, "
          f"{len(visible(files))} on screen; "
          f"{errors} error(s), {sum(r.level == 'warning' for r in results)} warning(s)")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
