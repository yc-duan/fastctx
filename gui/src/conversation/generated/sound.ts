import { attachmentMedia, fetchAttachment, saveAs } from "../../world/files";
import { HeldReads, LetGo, shareOf } from "../../world/reads";
import type { Attachment } from "../../world/attachments";
import { glyph } from "../glyphs";
import { escape } from "../prose";
import type { Sound, Wave } from "./result";
import "./style.css";

const playing = new WeakMap<Document, HTMLAudioElement>();
type Say = (zh: string, en: string) => string;

function clock(seconds: number): string {
  if (!Number.isFinite(seconds)) return "—";
  if (seconds < 10) return seconds.toFixed(1) + " s";
  return Math.floor(seconds / 60) + ":" + String(Math.floor(seconds % 60)).padStart(2, "0");
}

function envelope(wave?: Wave): string {
  if (!wave || !Array.isArray(wave.peaks) || !wave.peaks.length) return '<span class="made-flat"></span>';
  const peaks = wave.peaks.slice(0, 128);
  const marks = peaks.map((p,i) => {
    const h = 1 + 15 * (Number.isFinite(p) ? Math.max(0, Math.min(p,255)) / 255 : 0);
    return `M${i * 4 + 2} ${(18-h).toFixed(1)}v${(2*h).toFixed(1)}`;
  }).join("");
  return `<svg aria-hidden="true" viewBox="0 0 ${peaks.length * 4} 36" preserveAspectRatio="none"><path d="${marks}"/></svg>`;
}

export function soundCard(result: Sound, english: boolean, sizes: (n: number) => string): string {
  const say: Say = (zh,en) => english ? en : zh;
  const rows = result.files.map((file, i) => {
    const sound = file.media_type === "audio/wav";
    const wave = result.waves[file.id];
    const identify = sound ? "WAV" : say("续写文件 DAT", "Extension file DAT");
    const save = `<button type="button" class="made-save" data-save="${i}" title="${say("另存为", "Save as")}　${escape(file.name)}" aria-label="${say("另存为", "Save as")} ${escape(file.name)}">${glyph("save", 17)}<span>${identify}</span></button>`;
    const name = `<a href="#" data-file="${escape(file.path)}" data-file-machine="${escape(file.owner.machine)}" data-attachment="${escape(JSON.stringify(file))}">${escape(file.name)}</a>`;
    const again = sound ? "" : `<button type="button" class="made-again" data-reuse="sound" title="${say("把续写文件放入输入框", "Add the signed extension file to the draft")}">${say("续写", "Extend")}</button>`;
    const info = `<div class="made-name">${name}${again}<small>${escape(sizes(file.size))}</small>${save}</div>`;
    if (!sound) return `<div class="made-state">${info}</div>`;
    const shape = envelope(wave);
    return `<div class="made-clip" data-clip="${i}"><div class="made-line">
      <button type="button" class="made-play" aria-label="${say("播放","Play")}">${glyph("resume",21)}</button>
      <div class="made-seek">${shape}<div class="made-played">${shape}</div>
      <input type="range" min="0" max="1000" value="0" step="1" aria-label="${say("音频进度","Seek audio")}" disabled></div>
      <time>${clock((wave?.ms ?? NaN) / 1000)}</time>
    </div>${info}</div>`;
  });
  const warning = result.missing.length
    ? `<p>${say("未能保存", "Could not save")}: ${escape(result.missing.join(", "))}. ${say("可以让 Codex 用原任务编号取回，不必重新生成。", "Ask Codex to retrieve the original task, without generating it again.")}</p>` : "";
  return `<section class="made-sound" aria-label="Sound">${rows.join("")}${warning}<div class="made-status" role="status"></div></section>`;
}

export function listen(root: HTMLElement, result: Sound, english: boolean): () => void {
  const say: Say = (zh,en) => english ? en : zh;
  const reads = new HeldReads();
  const status = root.querySelector<HTMLElement>(".made-status")!;
  let closed = false;
  const progress = (name: string) => (p: import("../../world/reads").ReadProgress) => {
    const share = shareOf(p);
    status.textContent = p.interrupted ? say("连接中断，等待恢复…", "Interrupted. Waiting to reconnect…")
      : share === null ? "" : name + "　" + share + "%";
  };
  for (const btn of root.querySelectorAll<HTMLButtonElement>("[data-save]")) {
    const file = result.files[Number(btn.dataset.save)]!;
    btn.onclick = async () => {
      if (btn.disabled) return;
      btn.disabled = true;
      status.textContent = "";
      try {
        const local = await reads.hold((held) => fetchAttachment(file, held), progress(file.name));
        if (closed) return;
        const answer = await saveAs(local.path, file.name);
        status.textContent = answer.kind === "failed" ? answer.reason : answer.kind === "saved" ? say("已保存", "Saved") : "";
      } catch (error) {
        if (!(error instanceof LetGo)) status.textContent = say("未能保存：", "Could not save: ") + String(error);
      } finally {
        btn.disabled = false;
      }
    };
  }
  const release = [...root.querySelectorAll<HTMLElement>("[data-clip]")].map((clip) => {
    const file = result.files[Number(clip.dataset.clip)]!;
    return bind(clip, file, say, status, reads, progress(file.name));
  });
  return () => {
    closed = true;
    reads.release();
    release.forEach((stop) => stop());
  };
}

function bind(clip: HTMLElement, file: Attachment, say: Say, status: HTMLElement, reads: HeldReads,
  progress: (p: import("../../world/reads").ReadProgress) => void): () => void {
  const play = clip.querySelector<HTMLButtonElement>(".made-play")!;
  const seek = clip.querySelector<HTMLInputElement>("input")!;
  const time = clip.querySelector("time")!;
  let audio: HTMLAudioElement | null = null;
  let url = "";
  let gone = false;
  const draw = () => {
    const running = !!audio && !audio.paused;
    play.innerHTML = glyph(running ? "pause" : "resume", 21);
    play.setAttribute("aria-label", running ? say("暂停","Pause") : say("播放","Play"));
  };
  const tick = () => {
    if (!audio?.duration || !Number.isFinite(audio.duration)) return;
    const at = audio.ended ? 0 : audio.currentTime;
    seek.disabled = false;
    seek.value = String(Math.round(at * 1000 / audio.duration));
    seek.setAttribute("aria-valuetext", clock(at) + " / " + clock(audio.duration));
    clip.style.setProperty("--played", String(at * 100 / audio.duration) + "%");
    time.textContent = clock(at || audio.duration);
  };
  seek.oninput = () => {
    if (audio && Number.isFinite(audio.duration)) {
      audio.currentTime = Number(seek.value) / 1000 * audio.duration;
      tick();
    }
  };
  const clear = () => {
    if (audio) {
      audio.onplay = audio.onpause = audio.onended = audio.ontimeupdate = audio.onloadedmetadata = null;
      audio.pause();
      if (playing.get(document) === audio) playing.delete(document);
      audio.removeAttribute("src");
      audio.load();
      audio = null;
    }
    if (url) URL.revokeObjectURL(url);
    url = "";
    seek.disabled = true;
  };
  play.onclick = async () => {
    if (audio && !audio.paused) { audio.pause(); return; }
    play.disabled = true;
    status.textContent = "";
    try {
      if (!audio) {
        play.setAttribute("aria-busy", "true");
        const blob = await reads.hold((held) => attachmentMedia(file, held), progress);
        if (gone) return;
        status.textContent = "";
        url = URL.createObjectURL(blob);
        audio = new Audio(url);
        audio.ontimeupdate = audio.onloadedmetadata = tick;
        audio.onplay = audio.onpause = audio.onended = () => { draw(); tick(); };
      }
      const current = playing.get(document);
      if (current && current !== audio) current.pause();
      playing.set(document, audio);
      await audio.play();
    } catch (error) {
      if (gone || error instanceof LetGo) return;
      if (!(error instanceof DOMException && error.name === "NotAllowedError")) clear();
      status.textContent = audio ? say("请再按一次播放。", "Press play again.") : say("无法播放，请重新加载或另存为。", "Playback failed. Try again or save a copy.");
      draw();
    } finally {
      play.removeAttribute("aria-busy");
      play.disabled = false;
    }
  };
  return () => { gone = true; clear(); };
}
