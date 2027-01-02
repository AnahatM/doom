"""The charts of the pages outside of the docs, drawn from a few parts: what a contract promises, what models learned, and what can be
left out. The diagrams are glass (scenes.py).

A part with a number from 1 to 9 at its end comes in at that moment when the picture is seen for the first time (mosaic.js). Without the
script, and for somebody who does not want motion, the finished picture stands there.
"""
import html, math

late = lambda at: f" d{at}" if at else ""
def g(inside, kind="", at=0, how="come"): return f'<g class="{f"is-{kind} " if kind else ""}{how + late(at) if at else ""}">{inside}</g>'
def box(x, y, w, h, look="", r=0): return f'<rect class="p-box {look}" x="{x}" y="{y}" width="{w}" height="{h}" rx="{r}"/>'
def text(x, y, says, look="", anchor=""): return f'<text class="{look}" x="{x}" y="{y}"{f" text-anchor={anchor}" if anchor else ""}>{html.escape(says)}</text>'
def code(x, y, says, look="", anchor=""): return text(x, y, says, f"p-code {look}", anchor)
def way(d, look="", at=0): return f'<path class="p-way {look}{" draws" + late(at) if at else ""}" pathLength="1" d="{d}"/>'
def dot(x, y, r=4, look=""): return f'<circle class="p-dot {look}" cx="{x}" cy="{y}" r="{r}"/>'
def wide(says): return len(says) * 8.5 + 20
def lines(x, y, lengths, gap=12): return "".join(f'<path class="p-line" d="M{x} {y + i * gap}h{l}"/>' for i, l in enumerate(lengths))
def drawn(w, h, *parts, size=""): return f'<svg class="pic{size}" viewBox="0 0 {w} {h}" width="{w * 1.15:.0f}" height="{h * 1.15:.0f}" aria-hidden="true">{"".join(parts)}</svg>'

def slim(w, h, *parts):
    """The cut of a wide picture for a phone. What is not needed there is left out, so that its words stay as large as elsewhere."""
    return drawn(w, h, *parts, size=" slim")

def bounds(kept):
    """What size() gives for the numbers that somebody may ask for, and where that leaves the promise."""
    def graph(draw, wide, left):
        at = lambda asked, given: (left + (asked + 50) * (wide - left * 1.6) / 200, 176 - given * 1.3)
        low, one, high, end, zero = at(-20, -20), at(1, 1), at(100, 100), at(150, 100), at(0, 0)
        joined = lambda *some: "M" + "L".join(f"{x:.0f} {y:.0f}" for x, y in some)
        return draw(wide, 230, f'<rect class="p-band" x="{left}" y="{high[1]:.0f}" width="{end[0] - left:.0f}" height="{one[1] - high[1]:.0f}"/>', text(left + 8, 38, "promised: 1 to 100", "soft"), lines(left, zero[1], (round(end[0] - left),)), text(round(end[0]), 198, "asked", "soft", "end"),
            way(joined(at(-50, 1), one, high, end), "is-sealed p-heavy") if kept else way(joined(one, high, end), "is-sealed p-heavy") + way(joined(low, one), "is-refused p-heavy") + g(dot(*map(round, zero), 6) + code(round(zero[0]) + 14, round(zero[1]) + 24, "asked = 0"), "refused"))
    return graph(drawn, 640, 60) + graph(slim, 340, 20)

def gap():
    """Two shares, at the first models and now. The source names both ends and nothing between them, so the line is dashed."""
    def graph(draw, wide, left, right, names):
        at = lambda share: 300 - share * 2.7
        a, b = left, wide - right
        grid = "".join(lines(a, at(s), (b - a,)) + text(a - 16, at(s) + 5, f"{s}%", "soft", "end") for s in (0, 25, 50, 75, 100))
        return draw(wide, 340, grid, f'<path class="p-band" d="M{a} {at(55):.0f}H{b}V{at(45):.0f}H{a}z"/>', f'<path class="p-way p-heavy p-dash is-sealed" d="M{a} {at(50):.0f}L{b} {at(95):.0f}"/>', f'<path class="p-way p-heavy p-dash is-refused" d="M{a} {at(50):.0f}H{b}"/>',
            g(dot(a, at(50), 7) + dot(b, at(95), 7) + text(*((b + 16, at(95) + 5) if names else (b, at(95) - 14)), "Correct syntax: over 95%" if names else "Correct syntax", "p-strong", "" if names else "end"), "sealed"), g(dot(b, at(50), 7) + text(*((b + 16, at(50) + 5) if names else (b, at(50) + 34)), "No known flaw: 45 to 55%" if names else "No known flaw", "p-strong", "" if names else "end"), "refused"),
            text(a, 328, "First models", "soft"), text(b, 328, "Now", "soft", "end"))
    return graph(drawn, 860, 60, 220, True) + graph(slim, 340, 48, 14, False)

def walls():
    """Four things that stand beside the language, each with a way around it, and the one that has none."""
    beside = ("A prompt", "A framework", "A scanner", "A reviewer")
    def path(draw, wide, step, last, tall):
        made = ""
        for i, name in enumerate(beside):
            x = 30 + i * step
            made += box(x, 70, 16, 90) + text(x + 8, 190 + (22 if tall and i % 2 else 0), name, "", "middle") + way(f"M{x - 24} 115C{x - 14} 30 {x + 30} 30 {x + 40} 115", "is-refused", i + 1)
        x = 30 + 4 * step
        return draw(wide, 230, made, way(f"M{x - 24} 115H{x + 4}", "is-refused", 5), g(f'<path class="p-box lit" d="M{x + 4} 10h{last}v190h{-last}z"/>' + text(x + 4 + last / 2, 112, "The language" if last > 90 else "Doom", "p-strong", "middle"), "sealed", 5))
    return path(drawn, 860, 160, 130, False) + path(slim, 340, 62, 52, True)
