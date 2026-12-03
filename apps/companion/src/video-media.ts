import {MAX_CHAT_IMAGES,type ChatImage} from './ChatAttachment';
import type {ChatMedia} from './native';

const maxBytes = 128 * 1024 * 1024;

function mediaEvent(video: HTMLVideoElement, name: string, start: () => void) {
  return new Promise<void>((resolve, reject) => {
    function cleanup() {
      window.clearTimeout(timeout);
      video.removeEventListener(name, success);
      video.removeEventListener('error', failure);
    }
    function success() { cleanup(); resolve(); }
    function failure() { cleanup(); reject(new Error('视频无法在本机解码，请尝试 H.264 编码的 MP4。')); }
    const timeout = window.setTimeout(failure, 8000);
    video.addEventListener(name, success, { once: true });
    video.addEventListener('error', failure, { once: true });
    try { start(); } catch { failure(); }
  });
}

function frameJpeg(canvas: HTMLCanvasElement, quality: number) {
  return new Promise<Blob>((resolve, reject) => canvas.toBlob(
    blob => blob?.type === 'image/jpeg' ? resolve(blob) : reject(new Error('无法提取视频画面。')),
    'image/jpeg', quality));
}

async function encode(blob: Blob): Promise<string> {
  const bytes = new Uint8Array(await blob.arrayBuffer());
  const chunks: string[] = [];
  for (let start = 0; start < bytes.length; start += 8192) {
    chunks.push(String.fromCharCode(...bytes.subarray(start, start + 8192)));
  }
  return btoa(chunks.join(''));
}

export async function extractVideoFrames(file: File): Promise<{media:ChatMedia; images:ChatImage[]}> {
  if (!file.size || file.size > maxBytes) throw new Error('请选择 128 MiB 以内的视频。');
  const url = URL.createObjectURL(file);
  const video = document.createElement('video');
  video.muted = true;
  video.playsInline = true;
  video.preload = 'metadata';
  try {
    await mediaEvent(video, 'loadedmetadata', () => { video.src = url; });
    const duration = Math.floor(video.duration * 1000);
    if (!Number.isFinite(duration) || duration < 100 || duration > 300_000 || !video.videoWidth || !video.videoHeight) {
      throw new Error('请选择 0.1 秒至 5 分钟的视频。');
    }
    const scale = Math.min(1, 896 / Math.max(video.videoWidth, video.videoHeight));
    const canvas = document.createElement('canvas');
    canvas.width = Math.max(1, Math.floor(video.videoWidth * scale));
    canvas.height = Math.max(1, Math.floor(video.videoHeight * scale));
    const context = canvas.getContext('2d');
    if (!context) throw new Error('无法读取视频画面。');
    const times = Array.from({length:MAX_CHAT_IMAGES}, (_, index) =>
      Math.floor((index + .5) * duration / MAX_CHAT_IMAGES));
    const images: ChatImage[] = [];
    for (const time of times) {
      await mediaEvent(video, 'seeked', () => { video.currentTime = time / 1000; });
      context.drawImage(video, 0, 0, canvas.width, canvas.height);
      let blob = await frameJpeg(canvas, .79);
      if (blob.size > 240 * 1024) blob = await frameJpeg(canvas, .48);
      if (blob.size > 240 * 1024) throw new Error('抽帧画面过大，请选择清晰度较低的视频后重试。');
      images.push({name:`视频画面 ${(time / 1000).toFixed(2)} 秒`,jpeg:await encode(blob)});
    }
    return {media:{kind:'video',duration_ms:duration,times_ms:times},images};
  } finally {
    video.removeAttribute('src');
    video.load();
    URL.revokeObjectURL(url);
  }
}
