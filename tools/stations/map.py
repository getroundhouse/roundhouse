"""Sample Natural Earth's public domain 1:50m land, country and lake outlines for the station map.

Run from the repository root with the three GeoJSON files from
https://github.com/nvkelso/natural-earth-vector/tree/master/geojson
as arguments, ne_50m_land.geojson, ne_50m_admin_0_countries.geojson and ne_50m_lakes.geojson.
"""

import json
import math
import struct
import sys
from itertools import groupby
from pathlib import Path

# Each cell is 0.2 degrees high and 2/7 degrees wide. At 45 degrees the dots are
# almost equally spaced. Longitudes are centred on the Greenwich meridian.
COLUMNS = 1260
ROWS = 900


def polygons(filename):
    for feature in json.loads(Path(filename).read_text())["features"]:
        shape = feature["geometry"]
        rings = shape["coordinates"]
        code = feature["properties"].get("ISO_A2_EH", "??")
        for polygon in rings if shape["type"] == "MultiPolygon" else [rings]:
            yield polygon, code if len(code) == 2 else "??"


def column(lon):
    return max(0, min(COLUMNS, math.ceil(lon * 3.5) + COLUMNS // 2))


def spans(polygon):
    # Pair intersections across all rings so that holes stay empty.
    cuts = {}
    for ring in polygon:
        for (x, y), (east, north) in zip(ring, ring[1:]):
            low, high = sorted((y, north))
            for row in range(math.ceil(low * 5 - 0.5), math.ceil(high * 5 - 0.5)):
                latitude = (row + 0.5) / 5
                lon = x + (east - x) * (latitude - y) / (north - y)
                cuts.setdefault(row, []).append(column(lon))
    for row, edges in cuts.items():
        edges.sort()
        for left, right in zip(edges[::2], edges[1::2], strict=True):
            yield row + ROWS // 2, left, right


def main(land, countries, lakes):
    grid = [[None] * COLUMNS for _ in range(ROWS)]
    for polygon, code in polygons(land):
        for row, left, right in spans(polygon):
            grid[row][left:right] = [code] * (right - left)
    for polygon, code in polygons(countries):
        for row, left, right in spans(polygon):
            for i in range(left, right):
                if grid[row][i]:
                    grid[row][i] = code
    # The land outlines fill in inland water. Cut out lakes big enough to read as a
    # shape at this resolution, leaving smaller ones alone to avoid stray missing dots.
    for polygon, _ in polygons(lakes):
        water = list(spans(polygon))
        if sum(right - left for _, left, right in water) >= 9:
            for row, left, right in water:
                grid[row][left:right] = [None] * (right - left)
    # Only keep runs of land, ordered south to north, then west to east.
    with Path("crates/client-ui/src/stations/world.bin").open("wb") as out:
        for row, cells in enumerate(grid, start=-ROWS // 2):
            left = -COLUMNS // 2
            for code, run in groupby(cells):
                right = left + len(list(run))
                if code:
                    out.write(struct.pack("<hhh2s", row, left, right, code.encode("ascii")))
                left = right


if __name__ == "__main__":
    main(*sys.argv[1:])
