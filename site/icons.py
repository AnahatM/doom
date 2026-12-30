"""The line icons of the web site, on a grid of 24, with square ends like the letters of the name."""

SHAPES = {
    "code": "M8 6l-6 6 6 6M16 6l6 6-6 6M13.500 4l-3 16",
    "compiler": "M5 21h14M6 17h12v-4h-4V8.500a3.500 3.500 0 1 0-4 0V13H6z",
    "judge": "M12 3v18M6 21h12M4 7h16M4.500 7l-3 7h6zM19.500 7l-3 7h6z",
    "machine": "M6 6h12v12H6zM10 10h4v4h-4zM9 2v4M15 2v4M9 18v4M15 18v4M2 9h4M2 15h4M18 9h4M18 15h4",
    "world": "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM3 12h18M12 3c4 4 4 14 0 18M12 3c-4 4-4 14 0 18",
    "terminal": "M3 4h18v16H3zM7 9l3 3-3 3M12.500 15H17",
    "key": "M7.500 11a4.500 4.500 0 1 0 0 9 4.500 4.500 0 0 0 0-9zM10.700 12.300L20 3M15.500 7.500l3 3M18 5l2.500 2.500",
    "person": "M12 3a4.500 4.500 0 1 0 0 9 4.500 4.500 0 0 0 0-9zM3.500 21c0-8 17-8 17 0",
    "lock": "M5 11h14v10H5zM8 11V7a4 4 0 0 1 8 0v4M12 15v2.500",
    "shield": "M12 2l8 3v6c0 5.500-3.500 9-8 11-4.500-2-8-5.500-8-11V5zM8.500 11.500l2.500 2.500 4.500-5",
    "tag": "M3 3h8.500L21 12.500 12.500 21 3 11.500zM7.500 6.500a1 1 0 1 0 0 2 1 1 0 0 0 0-2z",
    "seal": "M12 3a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM8 16l-1.500 6L12 19.500 17.500 22 16 16M9 10l2.200 2.200L15 8",
    "switch": "M7 7h10a5 5 0 0 1 0 10H7A5 5 0 0 1 7 7zM17 9.500a2.500 2.500 0 1 0 0 5 2.500 2.500 0 0 0 0-5z",
    "page": "M3 4h18v16H3zM3 8.500h18M6 6.300h.01M8.500 6.300h.01M7 12.500h10M7 16h6",
    "file": "M6 2h8l5 5v15H6zM14 2v5h5M9.500 13h6M9.500 17h6",
    "server": "M3 4h18v7H3zM3 13h18v7H3zM6.500 7.500h.01M6.500 16.500h.01M10 7.500h7M10 16.500h7",
    "stop": "M8 2.500h8l5.500 5.500v8L16 21.500H8L2.500 16V8zM8.500 8.500l7 7M15.500 8.500l-7 7",
}

def icon(name, extra=""):
    return f'<svg class="icon{extra}" viewBox="0 0 24 24" aria-hidden="true"><path d="{SHAPES[name]}"/></svg>'
