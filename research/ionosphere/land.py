# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

# Makes the globe's land: which points of a Fibonacci lattice on the sphere
# fall on land, as a bitmask, printed as base64 for index.html's LAND.
#
#   python3 -I land.py land-110m.json [POINTS]
#
# land-110m.json is Natural Earth's 1:110m land (public domain), as the
# world-atlas package ships it as TopoJSON. The page rebuilds the same
# lattice from POINTS alone (32000 when left out): point i sits at
# z = 1 - (2i + 1) / POINTS and longitude i times the golden angle.
import argparse, base64, json, math

GOLDEN = math.pi * (3 - math.sqrt(5))


def rings(topo):
    """Every ring of the land, as (lon, lat) lists, decoded from the
    topology's quantised, delta-coded arcs."""
    sx, sy = topo["transform"]["scale"]
    tx, ty = topo["transform"]["translate"]
    arcs = []
    for arc in topo["arcs"]:
        x = y = 0
        pts = []
        for dx, dy in arc:
            x += dx
            y += dy
            pts.append((x * sx + tx, y * sy + ty))
        arcs.append(pts)

    def ring(indices):
        out = []
        for i in indices:
            pts = arcs[i] if i >= 0 else arcs[~i][::-1]
            out.extend(pts if not out else pts[1:])
        return out

    for geom in topo["objects"]["land"]["geometries"]:
        polys = geom["arcs"] if geom["type"] == "MultiPolygon" else [geom["arcs"]]
        for poly in polys:
            for r in poly:
                yield ring(r)


def inside(lon, lat, all_rings):
    """Even-odd over every ring: holes (lakes, seas inside land) count out."""
    n = 0
    for r, (x0, y0, x1, y1) in all_rings:
        if not (y0 <= lat <= y1 and lon <= x1):
            continue
        for (ax, ay), (bx, by) in zip(r, r[1:] + r[:1]):
            if (ay > lat) != (by > lat) and lon < (bx - ax) * (lat - ay) / (by - ay) + ax:
                n += 1
    return n % 2 == 1


def main():
    ap = argparse.ArgumentParser(description="The globe's land, as a lattice bitmask.")
    ap.add_argument("topojson")
    ap.add_argument("points", nargs="?", type=int, default=32000)
    args = ap.parse_args()
    with open(args.topojson) as f:
        topo = json.load(f)
    all_rings = []
    for r in rings(topo):
        xs, ys = [p[0] for p in r], [p[1] for p in r]
        all_rings.append((r, (min(xs), min(ys), max(xs), max(ys))))
    bits = bytearray((args.points + 7) // 8)
    land = 0
    for i in range(args.points):
        lat = math.degrees(math.asin(1 - (2 * i + 1) / args.points))
        lon = math.degrees((i * GOLDEN) % (2 * math.pi))
        lon = lon - 360 if lon >= 180 else lon
        if inside(lon, lat, all_rings):
            bits[i >> 3] |= 1 << (i & 7)
            land += 1
    print(f"// {land} of {args.points} lattice points on land", flush=True)
    print(base64.b64encode(bytes(bits)).decode())


if __name__ == "__main__":
    main()
