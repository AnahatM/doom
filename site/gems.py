"""The icons of pages: small cut stones in the facets of the logo.

Only the outlines are drawn by hand, on a grid of 32. The facets follow from them: every edge gets a bevel, and how bright it is
depends on where it faces, with the light from the upper left as in the logo. The tones are classes, so that day and night can differ
(frame.css). Plain lines (icons.py) are for controls: search, theme, arrows.
"""
import math

# A stone: its outline, its glass ("lit" is lime, "deep" is dark green), and how wide the bevel is.
def box(x, y, w, h): return f"{x} {y} {x + w} {y} {x + w} {y + h} {x} {y + h}"
def six(x, y, r): return " ".join(f"{x + r * math.cos(math.radians(a)):.1f} {y + r * math.sin(math.radians(a)):.1f}" for a in range(-90, 270, 60))
def gem(x, y, r): return f"{x} {y - r} {x + r} {y} {x} {y + r} {x - r} {y}"

STONES = {
    "star": [("16 1 20.500 11.500 31 16 20.500 20.500 16 31 11.500 20.500 1 16 11.500 11.500", "lit", 3)],
    "chip": [(box(9, 2, 4, 28), "deep", 1), (box(19, 2, 4, 28), "deep", 1), (box(2, 9, 28, 4), "deep", 1), (box(2, 19, 28, 4), "deep", 1), ("9 6 23 6 26 9 26 23 23 26 9 26 6 23 6 9", "lit", 3.500)],
    "shield": [("15.200 2 15.200 30 4 18 4 6", "lit", 2.600), ("16.800 2 28 6 28 18 16.800 30", "deep", 2.600)],
    "glass": [("5 2 27 2 16.500 15.300 15.500 15.300", "deep", 2.200), ("15.500 16.700 16.500 16.700 27 30 5 30", "lit", 2.600)],
    "book": [("2 6 15 10 15 28 2 23", "lit", 2.400), ("17 10 30 6 30 23 17 28", "deep", 2.400)],
    "bars": [(box(3, 15, 7, 15), "deep", 1.800), (box(12.500, 2, 7, 28), "lit", 2), (box(22, 20, 7, 10), "deep", 1.800)],
    "bolt": [("19 1 5 18 14 18 12 31 27 12.500 17.500 12.500", "lit", 2.200)],
    "ask": [("3 3 29 3 29 21 18 21 10 30 10 21 3 21", "lit", 2.400), (gem(16, 12, 5), "deep", 1.500)],
    "down": [("12 2 20 2 20 12 27 12 16 23.500 5 12 12 12", "lit", 2.400), (box(3, 25, 26, 5), "deep", 1.500)],
    "flag": [(box(4, 2, 4, 28), "deep", 1.200), ("10 3 30 9.500 10 18", "lit", 2.600)],
    "page": [("5 2 18 2 18 11 27 11 27 30 5 30", "lit", 2.600), ("20 2 27 9 20 9", "deep", 1.300)],
    "web": [(box(2, 5, 28, 6), "lit", 1.700), (box(2, 12.500, 28, 15.500), "deep", 2.400)],
    "lock": [("8 14 8 7.500 12.500 2 19.500 2 24 7.500 24 14 20 14 20 9 17.500 6 14.500 6 12 9 12 14", "deep", 1.300), ("4 15 28 15 28 26 23.500 30 8.500 30 4 26", "lit", 2.800)],
    "link": [(box(9, 13.500, 14, 5), "deep", 1.400), (six(8.500, 16, 7.500), "lit", 2.400), (six(23.500, 16, 7.500), "deep", 2.400)],
    "flask": [("12 2 20 2 20 11 23.300 17 8.700 17 12 11", "deep", 1.800), ("8 18.500 24 18.500 29 27 26 30 6 30 3 27", "lit", 2.400)],
    "stack": [("4 4 28 4 30 7 28 10 4 10 2 7", "lit", 1.800), ("4 12.500 28 12.500 30 15.500 28 18.500 4 18.500 2 15.500", "deep", 1.800), ("4 21 28 21 30 24 28 27 4 27 2 24", "lit", 1.800)],
    "code": [("13 4 13 12 8.500 16 13 20 13 28 1 16", "lit", 2), ("19 4 31 16 19 28 19 20 23.500 16 19 12", "deep", 2)],
    "stop": [("10 2 22 2 30 10 30 22 22 30 10 30 2 22 2 10", "lit", 3.200), (box(8.500, 13, 15, 6), "deep", 1.500)],
    "scales": [(box(14, 2, 4, 25), "deep", 1.300), (box(2, 6, 28, 4), "lit", 1.300), ("2 12 12 12 7 21", "lit", 1.800), ("20 12 30 12 25 21", "lit", 1.800), (box(8, 27, 16, 3.500), "deep", 1.200)],
    "terminal": [(box(2, 4, 28, 24), "deep", 2.400), ("7 10 11 10 17 16 11 22 7 22 12.500 16", "lit", 1.200), (box(18, 18.500, 7, 3.500), "lit", 1)],
    "key": [(box(15, 13.500, 16, 5), "deep", 1.300), (box(22, 17.500, 3.500, 6), "deep", 0.900), (box(27.500, 17.500, 3.500, 8), "deep", 0.900), (six(9.500, 16, 8.500), "lit", 2.600), (gem(9.500, 16, 3.200), "deep", 1)],
    "stamp": [(box(3, 25, 26, 5), "deep", 1.500), ("8 17 24 17 27 23.500 5 23.500", "lit", 1.700), ("13 9 19 9 20 17 12 17", "deep", 1.400), (six(16, 7, 6), "lit", 2)],
    "pen": [("21 2 30 11 13 28 4 19", "lit", 2.600), ("3 21 11 29 2 30", "deep", 1.500)],
    "cube": [("16 1.500 29.500 8.500 16 15.500 2.500 8.500", "lit", 2), ("2 10.500 15 17.300 15 31 2 24", "deep", 2.200), ("30 10.500 30 24 17 31 17 17.300", "deep", 2.200)],
    "server": [(box(2, 3, 28, 11), "deep", 2), (box(2, 17, 28, 11), "deep", 2), (gem(8.500, 8.500, 3), "lit", 1), (gem(8.500, 22.500, 3), "lit", 1), (box(15, 7, 10, 3), "lit", 0.900)],
    "medal": [("9 17 15 20 12 31 5 27", "deep", 1.500), ("23 17 17 20 20 31 27 27", "deep", 1.500), (six(16, 12, 11), "lit", 3.200)],
    "road": [("11.500 2 20.500 2 30 30 2 30", "deep", 2.200), ("15 5 17 5 17.400 10 14.600 10", "lit", 0.700), ("14.300 13 17.700 13 18.300 19 13.700 19", "lit", 0.900), ("13.300 22 18.700 22 19.400 28 12.600 28", "lit", 1.100)],
    "people": [("18 14 27 14 30 19 30 28 19 28 19 20", "deep", 1.800), (gem(23, 7.500, 5), "deep", 1.700), ("3 17 17 17 20 21 20 30 1 30 1 21", "lit", 2.200), (gem(10.500, 9, 6.500), "lit", 2.100)],
    "film": [("5 4 27 4 30 7 30 25 27 28 5 28 2 25 2 7", "deep", 2.400), ("12 9 24 16 12 23", "lit", 2.400)],
    "graph": [("8 8 25 11.500 24 14.500 7.500 11", "deep", 0.900), ("7 9 10.500 8 17.500 22 14 24", "deep", 0.900), ("25 12 27 14 18.500 24 15.500 22.500", "deep", 0.900), (gem(7.500, 8, 6.500), "lit", 2), (gem(25, 12, 5.500), "lit", 1.700), (gem(15.500, 24.500, 6), "lit", 1.900)],
    "horn": [("8 20 14 20 16 30 10 30", "deep", 1.400), ("2 11 10 11 10 21 2 21", "deep", 1.800), ("11.500 11 25 3 25 29 11.500 21", "lit", 2.600), ("27 12 30.500 14 30.500 18 27 20", "deep", 0.900)],
    "tiles": [(box(2, 2, 13, 13), "lit", 2.400), (box(17, 2, 13, 13), "deep", 2.400), (box(2, 17, 13, 13), "deep", 2.400), (box(17, 17, 13, 13), "lit", 2.400)],
    "agent": [(box(14.500, 1, 3, 7), "deep", 0.900), ("6 7 26 7 30 12 30 24 26 29 6 29 2 24 2 12", "lit", 2.800), (box(8, 14, 5, 7), "deep", 1.200), (box(19, 14, 5, 7), "deep", 1.200)],
    "check": [(six(16, 16, 15), "deep", 2.800), ("8 15.500 11 12.500 14.500 16 21.500 9 24.500 12 14.500 22", "lit", 1.100)],
    "x": [("23 3 30 3 9 29 2 29", "deep", 1.500), ("2 3 11 3 30 29 21 29", "lit", 1.900)],
    "camera": [("8 2 24 2 30 8 30 24 24 30 8 30 2 24 2 8", "deep", 2.600), (six(16, 16, 8), "lit", 2.300), (gem(24, 8, 2), "lit", 0.700)],
    "play": [("6 5 26 5 31 10 31 22 26 27 6 27 1 22 1 10", "lit", 2.600), ("13 11 22 16 13 21", "deep", 1.400)],
    "fork": [("7 8 10 8 10 15 22 15 22 8 25 8 25 18 17.500 18 17.500 24 14.500 24 14.500 18 7 18", "deep", 0.800), (gem(8.500, 7, 5.500), "lit", 1.700), (gem(23.500, 7, 5.500), "lit", 1.700), (gem(16, 25.500, 5.500), "lit", 1.700)],
}

def inset(points, by):
    """The outline moved inwards: each edge by the same way, and the corners where the moved edges meet."""
    n, made = len(points), []
    turn = sum(points[i][0] * points[(i + 1) % n][1] - points[(i + 1) % n][0] * points[i][1] for i in range(n))
    way = 1 if turn > 0 else -1
    def moved(i):
        (ax, ay), (bx, by_) = points[i], points[(i + 1) % n]
        long = math.hypot(bx - ax, by_ - ay)
        nx, ny = -(by_ - ay) / long * way * by, (bx - ax) / long * way * by
        return ax + nx, ay + ny, bx - ax, by_ - ay
    for i in range(n):
        x1, y1, dx1, dy1 = moved(i - 1)
        x2, y2, dx2, dy2 = moved(i)
        cross = dx1 * dy2 - dy1 * dx2
        t = ((x2 - x1) * dy2 - (y2 - y1) * dx2) / cross if abs(cross) > 1e-6 else 1
        made.append((x1 + dx1 * t, y1 + dy1 * t))
    return made, way

def facets(outline, glass, by):
    """[class, points] of one stone: a bevel for each edge, and the face inside of them in two tones."""
    numbers = [float(n) for n in outline.split()]
    points = list(zip(numbers[::2], numbers[1::2]))
    inner, way = inset(points, by)
    made, n = [], len(points)
    for i in range(n):
        a, b, c, d = points[i], points[(i + 1) % n], inner[(i + 1) % n], inner[i]
        long = math.hypot(b[0] - a[0], b[1] - a[1])
        # Where the edge faces, and how much of that is towards the light.
        facing = ((b[1] - a[1]) / long * way, -(b[0] - a[0]) / long * way)
        light = -(facing[0] * 0.55 + facing[1] * 0.83)
        tone = 1 if light > 0.6 else 2 if light > 0.1 else 3 if light > -0.5 else 4
        made.append((f"{glass}-{tone}", [a, b, c, d]))
    made.append((f"{glass}-face", inner))
    # The lower half of the face lies in the shade, as if the glass had a fold.
    low, across = [], sum(x + y * 1.4 for x, y in inner) / n + 0.6
    for i in range(n):
        (ax, ay), (bx, by_) = inner[i], inner[(i + 1) % n]
        a, b = ax + ay * 1.4 - across, bx + by_ * 1.4 - across
        if a >= 0: low.append((ax, ay))
        if a * b < 0: low.append((ax + (bx - ax) * a / (a - b), ay + (by_ - ay) * a / (a - b)))
    if len(low) > 2: made.append((f"{glass}-low", low))
    return made

def stone(name, extra=""):
    """One icon as SVG. Its tones come from the classes in frame.css."""
    number = lambda v: f"{v:.1f}".rstrip("0").rstrip(".")
    path = lambda points: "M" + "L".join(f"{number(x)} {number(y)}" for x, y in points) + "z"
    tones = {}
    made = ""
    for outline, glass, by in STONES[name]:
        tones.clear()
        for tone, points in facets(outline, glass, by): tones.setdefault(tone, []).append(path(points))
        made += "".join(f'<path class="{tone}" d="{"".join(paths)}"/>' for tone, paths in tones.items())
    return f'<svg class="gem{extra}" viewBox="0 0 32 32" aria-hidden="true">{made}</svg>'
