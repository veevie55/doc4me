#!/usr/bin/env python3
"""Render the repository's Thai web policies as standalone, crawlable HTML pages."""

from html import escape
from pathlib import Path
import re


ROOT = Path(__file__).resolve().parent.parent
OUTPUT = ROOT / "dist" / "web"

PAGES = (
    (
        ROOT / "privacy policy.md",
        OUTPUT / "privacy-policy.html",
        "นโยบายความเป็นส่วนตัวของ Doc4Me Web",
        "รายละเอียดข้อมูลที่ Doc4Me Web ประมวลผล การจัดเก็บในเบราว์เซอร์ และการเชื่อมต่อกับผู้ให้บริการภายนอก",
        "terms-of-service.html",
    ),
    (
        ROOT / "terms of service.md",
        OUTPUT / "terms-of-service.html",
        "ข้อกำหนดการให้บริการ Doc4Me Web",
        "ข้อกำหนดการใช้เว็บแอป Doc4Me บน GitHub Pages ซึ่งอยู่ในระยะ Alpha",
        "privacy-policy.html",
    ),
)

LINK = re.compile(r"\[([^\]]+)\]\((https?://[^ )]+)\)")
CODE = re.compile(r"`([^`]+)`")
BOLD = re.compile(r"\*\*(.+?)\*\*")


def inline(markdown: str) -> str:
    links: list[str] = []

    def stash_link(match: re.Match[str]) -> str:
        label, url = match.groups()
        links.append(
            f'<a href="{escape(url, quote=True)}" rel="noopener noreferrer">{escape(label)}</a>'
        )
        return f"WEBPOLICYLINK{len(links) - 1}TOKEN"

    text = LINK.sub(stash_link, markdown)
    text = escape(text)
    text = CODE.sub(lambda m: f"<code>{m.group(1)}</code>", text)
    text = BOLD.sub(lambda m: f"<strong>{m.group(1)}</strong>", text)
    for index, anchor in enumerate(links):
        text = text.replace(f"WEBPOLICYLINK{index}TOKEN", anchor)
    return text


def render_markdown(markdown: str) -> str:
    blocks: list[str] = []
    paragraph: list[tuple[str, bool]] = []
    in_list = False

    def close_paragraph() -> None:
        if paragraph:
            lines = [inline(line) + ("<br>" if hard_break else "") for line, hard_break in paragraph]
            blocks.append(f"<p>{' '.join(lines)}</p>")
            paragraph.clear()

    def close_list() -> None:
        nonlocal in_list
        if in_list:
            blocks.append("</ul>")
            in_list = False

    for raw_line in markdown.splitlines():
        line = raw_line.rstrip()
        if not line.strip():
            close_paragraph()
            close_list()
        elif line.startswith("# "):
            close_paragraph()
            close_list()
            blocks.append(f"<h1>{inline(line[2:])}</h1>")
        elif line.startswith("## "):
            close_paragraph()
            close_list()
            blocks.append(f"<h2>{inline(line[3:])}</h2>")
        elif line.startswith("### "):
            close_paragraph()
            close_list()
            blocks.append(f"<h3>{inline(line[4:])}</h3>")
        elif line.startswith("- "):
            close_paragraph()
            if not in_list:
                blocks.append("<ul>")
                in_list = True
            blocks.append(f"<li>{inline(line[2:])}</li>")
        else:
            close_list()
            hard_break = raw_line.endswith("  ")
            paragraph.append((line, hard_break))

    close_paragraph()
    close_list()
    return "\n".join(blocks)


def document(title: str, description: str, content: str, other_policy: str) -> str:
    return f'''<!doctype html>
<html lang="th">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <meta name="description" content="{escape(description, quote=True)}">
  <title>{escape(title)}</title>
  <style>
    :root {{ color-scheme: light; font: 16px/1.75 system-ui, -apple-system, "Segoe UI", sans-serif; }}
    * {{ box-sizing: border-box; }}
    body {{ margin: 0; background: #f3f5f9; color: #20232b; }}
    main {{ width: min(920px, 100%); margin: 0 auto; padding: 20px 18px 48px; }}
    nav {{ display: flex; align-items: center; justify-content: space-between; gap: 16px; margin-bottom: 18px; }}
    nav a {{ color: #2849a8; font-size: 14px; font-weight: 600; }}
    article {{ padding: clamp(22px, 5vw, 48px); border: 1px solid #e0e3eb; border-radius: 18px; background: #fff; box-shadow: 0 10px 30px #202b4410; }}
    h1 {{ margin: 0 0 1.3em; color: #171a22; font-size: clamp(1.8rem, 5vw, 2.5rem); line-height: 1.25; }}
    h2 {{ margin: 1.8em 0 .55em; color: #242a38; font-size: 1.2rem; line-height: 1.4; }}
    h3 {{ margin: 1.35em 0 .45em; color: #303747; font-size: 1.05rem; line-height: 1.4; }}
    p, ul {{ margin: .8em 0; }}
    ul {{ padding-left: 1.5em; }}
    li + li {{ margin-top: .45em; }}
    a {{ color: #2548ad; text-underline-offset: 3px; overflow-wrap: anywhere; }}
    code {{ padding: .08em .35em; border-radius: 4px; background: #f1f3f7; font-size: .92em; }}
    footer {{ display: flex; justify-content: space-between; gap: 12px; margin-top: 18px; color: #596174; font-size: 13px; }}
    @media (max-width: 520px) {{ footer {{ flex-direction: column; }} }}
  </style>
</head>
<body>
  <main>
    <nav aria-label="Doc4Me links">
      <a href="./">Doc4Me Web</a>
      <a href="./{other_policy}">{'ข้อกำหนดการให้บริการ' if other_policy == 'terms-of-service.html' else 'นโยบายความเป็นส่วนตัว'}</a>
    </nav>
    <article>
{content}
    </article>
    <footer><span>Doc4Me Web · Alpha</span><a href="https://github.com/veevie55/doc4me">Repository and contact</a></footer>
  </main>
</body>
</html>
'''


def main() -> None:
    OUTPUT.mkdir(parents=True, exist_ok=True)
    for source, target, title, description, other_policy in PAGES:
        content = render_markdown(source.read_text(encoding="utf-8"))
        target.write_text(document(title, description, content, other_policy), encoding="utf-8")


if __name__ == "__main__":
    main()
