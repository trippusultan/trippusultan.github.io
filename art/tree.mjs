// Draws the still part of the cosmic tree: a slim trunk, plain boughs and seven
// thin orbit trays. The contributions on the trays are placed by src/lib.rs.
//
//   node art/tree.mjs            writes src/frame.svg and src/trays.rs
//   node art/tree.mjs --audit    also proves clearance and painter's order
//
// Drawing kit in art/kit (MIT, see art/kit/LICENSE).
import { writeFileSync } from "node:fs";
import * as k from "./kit/iso-kit.mjs";
import * as G from "./kit/lathe.mjs";
import * as A from "./kit/audit.mjs";
import { tubePieces, tubeSvg } from "./kit/tube.mjs";

const WIDTH = 820;
const HEIGHT = 670;
const CAMERA = { azimuth: 45, elevation: 30 };
// Scaled so one unit across the screen is one unit of the view box.
const [UNIT] = k.iso([Math.SQRT1_2, -Math.SQRT1_2, 0], { origin: [0, 0], scale: 1, ...CAMERA });
const P = { origin: [410, 592], scale: 1 / UNIT, ...CAMERA };
const R = A.recorder(P, {});

// u runs across the screen, v toward the viewer, z up.
const S2 = Math.SQRT1_2;
const world = (u, v, z) => [(u + v) * S2, (v - u) * S2, z];
const screen = (u, v, z) => k.iso(world(u, v, z), P);

const TRAY_H = 5;
// The first six take the six busiest repositories in order; the last, at the
// crown, takes everything else.
const TRAYS = [
  { u: -262, z: 452, r: 128 },
  { u: 262, z: 428, r: 120 },
  { u: -272, z: 246, r: 112 },
  { u: 272, z: 234, r: 106 },
  { u: -232, z: 66, r: 84 },
  { u: 228, z: 60, r: 84 },
  { u: 0, z: 560, r: 118 },
];
/** Orbit radii on a tray, as shares of its radius. */
const ORBITS = [0.28, 0.49, 0.7, 0.91];
const BASE = { r: 56, z: -8, h: 8 };

const at = (u, v, z) => screen(u, v, z);
const solid = (paths, style) => k.solidSvg(paths, style);
const line = (d, style) => k.lineSvg(d, style);
const dots = (points, style) => k.dotsSvg(points, style);

/** An upright round part, drawn and recorded. */
function drum(name, u, v, r, z, h, { tone = "mid", bevel = 0.8, inner = "", piece = "stand", key, wrap, ...meta } = {}) {
  const [x, y] = world(u, v, 0);
  const body = solid(k.cylinder(x, y, r, z, h, P, r > 40 ? 72 : 32, bevel), { tone }) + inner;
  const svg = wrap ? `<g class="${wrap}">${body}</g>` : body;
  R.put({ name, piece, at: world(u, v, z + h / 2), key, svg, shapes: [R.solid(A.cylinder(x, y, r, z, h, { name, owner: piece, ...meta }))] });
}

// ---------- base: one plain disc with a single ring ----------
{
  const inner = line(k.ring(0, 0, BASE.r - 12, BASE.z + BASE.h, P, 96), { tone: "faint" });
  drum("stand.base", 0, 0, BASE.r, BASE.z, BASE.h, { tone: "mid", bevel: 1.5, inner });
}

// ---------- trunk: one slim column with a plain collar where each bough leaves ----------
const crown = TRAYS[6];
// Each bough leaves the trunk well below its tray.
const FORKS = TRAYS.slice(0, 6).map((t, i) => ({ tray: i, z: [292, 292, 162, 162, 36, 36][i] }));
const radiusAt = (z) => 9 - (z / crown.z) * 3.5;
const halfAt = (z) => radiusAt(z) + 3;
drum("stand.root", 0, 0, 16, 0, 10, { tone: "mid" });

/** A square collar with flat faces to the left and right for the boughs. */
function collar(name, z) {
  const h = halfAt(z);
  const ring = [[-h, -h], [h, -h], [h, h], [-h, h]].map(([u, v]) => world(u, v, 0).slice(0, 2));
  const svg = solid(k.extrude(ring, z - 7, 14, P, { convex: true, bevel: 1.2 }), { tone: "hi" });
  R.put({ name, piece: "stand", at: world(0, 0, z), svg, shapes: [R.solid(A.extruded(ring, z - 7, 14, { name, owner: "stand" }))] });
}

let from = 10;
[...new Set(FORKS.map((f) => f.z))].sort((a, b) => a - b).forEach((z, i) => {
  drum(`stand.shaft${i}`, 0, 0, radiusAt(z), from, z - 7 - from, { tone: "mid", bevel: 0 });
  collar(`stand.collar${i}`, z);
  from = z + 7;
});
drum("stand.upper", 0, 0, radiusAt(crown.z - 22), from, crown.z - 22 - from, { tone: "mid", bevel: 0 });

// ---------- boughs ----------
FORKS.forEach(({ tray, z }, i) => {
  const t = TRAYS[tray];
  const side = Math.sign(t.u);
  const r = 4.4 - Math.floor(i / 2) * 0.4;
  const start = halfAt(z);
  const end = t.z - 22;
  const route = G.fillet(
    [world(side * start, 0, z), world(side * (start + 30), 0, z), world(side * Math.abs(t.u) * 0.6, 0, z + (end - z) * 0.3), world(t.u, 0, end - 26), world(t.u, 0, end)],
    26, 7, { P, tube: r },
  );
  const name = `bough${tray}`;
  R.route(name, route, r, { piece: "stand" });
  for (const piece of tubePieces(route, r, P, { maxLength: 90 })) {
    R.put({ name: `${name}.${R.items.length}`, piece: "stand", at: piece.mid, svg: tubeSvg(piece, { tone: "mid" }), shapes: [A.tube(piece.points, piece.radii, { name })], route: name, chunk: piece.chunk });
  }
});

// ---------- trays: thin discs, dark on top, with their orbits ----------
TRAYS.forEach((t, i) => {
  const name = `stand.tray${i}`;
  drum(`${name}.boss`, t.u, 0, 9, t.z - 22, 8, { tone: "hi" });
  drum(`${name}.spigot`, t.u, 0, 5.5, t.z - 14, 14 - TRAY_H, { tone: "mid", bevel: 0 });
  const [x, y] = world(t.u, 0, 0);
  const z = t.z;
  const inner =
    line(ORBITS.map((share) => k.ring(x, y, t.r * share, z, P, 48)).join(""), { tone: "lo", className: "orbit" }) +
    dots([at(t.u, 0, z)], { size: 1.6, tone: "hi" });
  drum(name, t.u, 0, t.r, z - TRAY_H, TRAY_H, { tone: i === 6 ? "hi" : "mid", bevel: 1, inner, wrap: "tray" });
});

// ---------- paint ----------
A.settle(R, P);
const items = [...R.items].sort((a, b) => a.key - b.key);
A.auditOrExit(R, P, {});

// The sky behind the machine: fixed, seeded stars.
let seed = 7;
const random = () => (seed = (seed * 48271) % 2147483647) / 2147483647;
const stars = Array.from({ length: 64 }, (_, i) => {
  const x = 10 + random() * (WIDTH - 20);
  const y = 10 + random() * (HEIGHT - 20);
  const r = (0.7 + random() * 1.2).toFixed(1);
  const dim = (0.35 + random() * 0.55).toFixed(2);
  if (i % 21) return `<circle cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" r="${r}" opacity="${dim}"/>`;
  const arm = 4 + random() * 6;
  return `<path opacity="${dim}" d="M${x.toFixed(1)} ${(y - arm).toFixed(1)}Q${x.toFixed(1)} ${y.toFixed(1)} ${(x + arm).toFixed(1)} ${y.toFixed(1)}Q${x.toFixed(1)} ${y.toFixed(1)} ${x.toFixed(1)} ${(y + arm).toFixed(1)}Q${x.toFixed(1)} ${y.toFixed(1)} ${(x - arm).toFixed(1)} ${y.toFixed(1)}Q${x.toFixed(1)} ${y.toFixed(1)} ${x.toFixed(1)} ${(y - arm).toFixed(1)}Z"/>`;
});

const parts = [`<g class="stars" aria-hidden="true">${stars.join("")}</g>`];
for (const item of items) parts.push(item.svg);
writeFileSync(new URL("../src/frame.svg", import.meta.url), parts.join("").replace(/\s+vector-effect="[^"]*"/g, "") + "\n");

const trays = TRAYS.map((t) => {
  const [x, y] = screen(t.u, 0, t.z);
  return `    Tray { x: ${x.toFixed(1)}, y: ${y.toFixed(1)}, r: ${t.r.toFixed(1)} },`;
});
writeFileSync(
  new URL("../src/trays.rs", import.meta.url),
  `// Written by art/tree.mjs.
use crate::Tray;

/// The drawing's view box.
pub const VIEW: (f64, f64) = (${WIDTH}.0, ${HEIGHT}.0);
/// Orbit radii as shares of a tray's radius.
pub const ORBITS: [f64; 4] = [${ORBITS.join(", ")}];
/// Screen centre and radius of each tray: six ranked repositories, then the crown.
pub const TRAYS: [Tray; 7] = [
${trays.join("\n")}
];
`,
);
console.log(`src/frame.svg: ${items.length} drawn items, ${parts.join("").length} bytes`);
