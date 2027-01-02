// Optical sizes are measured on the visible tile, not on a padded canvas.
// A hairline on the large tile needs more ink per unit on a taskbar.
// [tile size, mean stroke width, point diameter] in pixels.
const weights = [
  [16, 0.94, 2.45], [20, 1, 2.8], [24, 1.06, 3.12], [28, 1.13, 3.55],
  [32, 1.2, 4.05], [40, 1.28, 4.9], [48, 1.38, 5.6], [64, 1.52, 7.1],
  [96, 1.72, 9.8], [128, 1.96, 12.55], [256, 3.2, 23.5], [1024, 11, 92],
];

function weight(size) {
  if (size <= weights[0][0]) return weights[0].slice(1);
  for (let i = 1; i < weights.length; i++) {
    const [end, line, dot] = weights[i];
    if (size > end) continue;
    const [start, a, b] = weights[i - 1];
    const t = (size - start) / (end - start);
    return [a + t * (line - a), b + t * (dot - b)];
  }
  throw new RangeError("Unsupported icon size: " + size);
}

function mark(size) {
  const [line, dot] = weight(size);
  const [center, radius, point] = size <= 16 ? [46, 26.6, 74.3]
    : size <= 24 ? [46.25, 26.55, 73.25]
    : size <= 32 ? [46.35, 26.56, 73.5]
    : [46.8, 26.4, 72.3];
  const { sin, cos, PI } = Math;

  // Vary pen pressure along the loop. Only larger marks have room for
  // the separate, tapering strands at either side of the main stroke.
  function stroke(start, end, width, offset) {
    const outer = [], inner = [];
    const count = Math.ceil((end - start) * 22);
    for (let i = 0; i <= count; i++) {
      const t = start + (end - start) * i / count;
      const pressure = 0.2 * sin(t - 0.35) + 0.1 * sin(2 * t - 1.4) + 0.066 * sin(3 * t + 0.2);
      const taper = offset ? Math.sin(PI * i / count) ** 0.6 : 1;
      const half = line * 50 / size * width * taper * (1 + pressure * (size <= 32 ? 0.64 : 1));
      const drift = 0.24 * sin(3 * t - 0.14) + 0.31 * cos(5 * t + 1.1) + 0.095 * sin(8 * t + 0.52);
      const strand = 0.65 * sin(2 * t - 1.1) + 0.42 * cos(3 * t - 1.3) + 0.35 * sin(4 * t - 0.7) + 0.38;
      const r = radius + (0.56 + offset * 0.14) * drift + offset * strand;
      const at = (d) => [(center + d * cos(t)).toFixed(3), (100 - center + d * sin(t)).toFixed(3)].join(",");
      outer.push(at(r + half));
      inner.push(at(r - half));
    }
    return `<path fill="#f5f2e8" d="M${outer.concat(inner.reverse()).join("L")}Z"/>`;
  }

  let ring = stroke(-PI, PI, 1, 0);
  if (size >= 40) ring += stroke(2.04, 5.73, 0.28, 1.48) + stroke(4.8, 8.95, 0.31, -1.15);
  if (size >= 80) ring += stroke(1.04, 5.4, 0.18, -1.55) + stroke(4.6, 8.8, 0.20, 1.38);
  return ring + `<circle fill="#d97757" cx="${point}" cy="${100 - point}" r="${dot * 50 / size}"/>`;
}

export function artwork(pixels, shape = "desktop", size = pixels) {
  let box = "0 0 100 100";
  let tile = `<rect width="100" height="100" rx="${shape === "round" ? 50 : shape === "square" ? 0 : 22}"/>`;
  if (shape === "mac") {
    // The legacy ICNS includes its own continuous corners and clear margins.
    // A 1024 px slot holds an 824 px tile, centred with 100 px on each side.
    const margin = 100 * 100 / 824;
    box = `-${margin} -${margin} ${100 + 2 * margin} ${100 + 2 * margin}`;
    tile = '<path d="M32 0H68C91 0 100 9 100 32V68C100 91 91 100 68 100H32C9 100 0 91 0 68V32C0 9 9 0 32 0Z"/>';
    size *= 824 / 1024;
  } else if (shape === "adaptive") {
    // Only the central 72 dp of the 108 dp layer is the launcher viewport.
    // Android owns both the background and the mask.
    box = "-25 -25 150 150";
    tile = "";
  }
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${pixels}" height="${pixels}" viewBox="${box}" fill="#1f1f1e">${tile}${mark(size)}</svg>`;
}
