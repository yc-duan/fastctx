// Run from gui with node scripts/icon.mjs. The checked-in artwork is
// rendered by the same pinned Tauri CLI used for packaging.
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { artwork } from "./app-mark.mjs";

const gui = fileURLToPath(new URL("../", import.meta.url));
const icons = join(gui, "src-tauri/icons");
const cli = join(gui, "node_modules/@tauri-apps/cli/tauri.js");
const temp = mkdtempSync(join(tmpdir(), "fastctx-icons-"));
const images = new Map();

function png(pixels, shape = "desktop", size = pixels) {
  const key = [pixels, shape, size].join("-");
  if (!images.has(key)) {
    const file = join(temp, "mark.svg");
    writeFileSync(file, artwork(pixels, shape, size));
    execFileSync(process.execPath, [cli, "icon", file, "-o", temp, "-p", String(pixels)], { cwd: gui });
    images.set(key, readFileSync(join(temp, `${pixels}x${pixels}.png`)));
  }
  return images.get(key);
}

// Each slot gets a separate drawing, rather than a downscaled master.
function ico() {
  const sizes = [16, 20, 24, 28, 32, 40, 48, 64, 96, 128, 256];
  const directory = Buffer.alloc(6 + 16 * sizes.length);
  directory.writeUInt16LE(1, 2);
  directory.writeUInt16LE(sizes.length, 4);
  let offset = directory.length;
  const entries = sizes.map((size, index) => {
    const image = png(size);
    const at = 6 + 16 * index;
    directory[at] = directory[at + 1] = size === 256 ? 0 : size;
    directory.writeUInt16LE(1, at + 4);
    directory.writeUInt16LE(32, at + 6);
    directory.writeUInt32LE(image.length, at + 8);
    directory.writeUInt32LE(offset, at + 12);
    offset += image.length;
    return image;
  });
  return Buffer.concat([directory, ...entries]);
}

function icns() {
  const chunk = (type, data) => {
    const header = Buffer.alloc(8);
    header.write(type);
    header.writeUInt32BE(data.length + 8, 4);
    return Buffer.concat([header, data]);
  };
  const slots = {
    icp4: 16, icp5: 32, ic07: 128, ic08: 256, ic09: 512,
    ic11: 32, ic12: 64, ic13: 256, ic14: 512, ic10: 1024,
  };
  const entries = Object.entries(slots).map(([type, size]) => chunk(type, png(size, "mac")));
  return chunk("icns", Buffer.concat(entries));
}

function write(name, image) {
  writeFileSync(join(icons, name), image);
}

try {
  write("icon.ico", ico());
  write("icon.icns", icns());
  for (const size of [32, 64, 128]) write(`${size}x${size}.png`, png(size));
  write("128x128@2x.png", png(256, "desktop", 128));
  write("icon.png", png(512));
  for (const size of [30, 44, 71, 89, 107, 142, 150, 284, 310]) write(`Square${size}x${size}Logo.png`, png(size));
  write("StoreLogo.png", png(50));

  const scales = { mdpi: 1, hdpi: 1.5, xhdpi: 2, xxhdpi: 3, xxxhdpi: 4 };
  for (const [density, scale] of Object.entries(scales)) {
    const dir = `android/mipmap-${density}`;
    mkdirSync(join(icons, dir), { recursive: true });
    write(`${dir}/ic_launcher.png`, png(48 * scale, "desktop", 48));
    write(`${dir}/ic_launcher_round.png`, png(48 * scale, "round", 48));
    write(`${dir}/ic_launcher_foreground.png`, png(108 * scale, "adaptive", 48));
  }

  const ios = [[20, 1], [20, 2], [20, 3], [29, 1], [29, 2], [29, 3], [40, 1], [40, 2], [40, 3],
    [60, 2], [60, 3], [76, 1], [76, 2], [83.5, 2], [512, 2]];
  mkdirSync(join(icons, "ios"), { recursive: true });
  for (const [size, scale] of ios) {
    const name = `ios/AppIcon-${size === 512 ? "512" : `${size}x${size}`}@${scale}x`;
    const image = png(size * scale, "square", size);
    write(`${name}.png`, image);
    if (scale === 2 && size <= 40) write(`${name}-1.png`, image);
  }
  writeFileSync(join(gui, "../docs/readme/mark.png"), png(192, "desktop", 76));
} finally {
  rmSync(temp, { recursive: true, force: true });
}
