// linuxdeploy otherwise copies every GStreamer module installed on the
// builder. Stage only the Ubuntu plugins used by WebKit's audio player.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { basename, join } from "node:path";

const packages = ["libgstreamer1.0-0", "gstreamer1.0-plugins-base", "gstreamer1.0-plugins-good"];
const plugins = [
  "coreelements", "app", "gio", "typefindfunctions", "playback",
  "audioconvert", "audiomixer", "audiorate", "audioresample", "volume", "autodetect", "pulseaudio",
  "wavparse", "audioparsers", "id3demux", "mpg123", "ogg", "opus", "vorbis", "matroska", "isomp4",
];

export function mediaInputs(directory) {
  const libraries = join(directory, "plugins");
  const helpers = join(directory, "helpers");
  mkdirSync(libraries);
  mkdirSync(helpers);
  const scanner = "gst-plugin-scanner";
  const needed = new Set([scanner, ...plugins.map(name => `libgst${name}.so`)]);
  const files = execFileSync("dpkg-query", ["--listfiles", ...packages], { encoding: "utf8" });
  for (const file of files.split("\n")) {
    const name = basename(file);
    if (!needed.delete(name)) continue;
    copyFileSync(file, join(name === scanner ? helpers : libraries, name));
  }
  if (needed.size) throw new Error(`Missing GStreamer components from ${packages.join(", ")}: ${[...needed].join(", ")}`);
  return {
    GSTREAMER_VERSION: "1.0",
    GSTREAMER_PLUGINS_DIR: libraries,
    GSTREAMER_HELPERS_DIR: helpers,
    GSTREAMER_INCLUDE_BAD_PLUGINS: "",
  };
}
