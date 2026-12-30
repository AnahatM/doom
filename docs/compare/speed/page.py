from html import escape
import sys
def build(rows):
    items = []
    for n in range(rows):
        name = escape(f"Person {n} <b>")
        items.append(f'<li title="{name}">{name}: {n}</li>')
    return "<ul>" + "".join(items) + "</ul>"
for _ in range(199): build(1000)
print(build(1000))
